//! Sesli aramanın sesi (Opus, sıralama, yankı giderme) ve taşıması (ICE, DTLS-SRTP).
use crate::lens::{Coded, Lens};
use bytes::Bytes;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;
use unsafe_libopus as opus;
use webrtc::{
    api::{APIBuilder, interceptor_registry, media_engine, setting_engine::SettingEngine},
    ice::network_type::NetworkType,
    ice_transport::{ice_candidate::RTCIceCandidateInit, ice_server::RTCIceServer},
    interceptor::registry::Registry,
    media::{Sample, io::sample_builder::SampleBuilder},
    peer_connection::{
        RTCPeerConnection, configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState as Link,
        sdp::session_description::RTCSessionDescription,
    },
    rtcp::{
        payload_feedbacks::{
            full_intra_request::FullIntraRequest, picture_loss_indication::PictureLossIndication,
        },
        receiver_report::ReceiverReport,
    },
    rtp::codecs::h264::H264Packet,
    rtp_transceiver::RTCPFeedback,
    rtp_transceiver::rtp_codec::{
        RTCRtpCodecCapability, RTCRtpCodecParameters,
        RTPCodecType::{Audio, Video},
    },
    rtp_transceiver::rtp_sender::RTCRtpSender,
    track::{
        track_local::track_local_static_sample::TrackLocalStaticSample, track_remote::TrackRemote,
    },
};

pub const RATE: usize = 48_000;
/// 10 ms. Yankı giderici yalnız bu boyla çalışır.
const STEP: usize = RATE / 100;
/// Bir pakette 20 ms ses gider.
const FRAME: usize = STEP * 2;
/// Opus paketinin taşıyabileceği en uzun ses, 120 ms.
const LONGEST: usize = RATE * 120 / 1000;

struct Encoder(*mut opus::OpusEncoder);
struct Decoder(*mut opus::OpusDecoder);
// Göstericiler yalnız sahibinin kilidi altında kullanılır.
unsafe impl Send for Encoder {}
unsafe impl Send for Decoder {}
impl Encoder {
    fn new() -> Self {
        let mut error = 0;
        unsafe {
            let it =
                opus::opus_encoder_create(RATE as i32, 1, opus::OPUS_APPLICATION_VOIP, &mut error);
            assert!(!it.is_null(), "Opus: {error}");
            opus::opus_encoder_ctl!(it, opus::OPUS_SET_BITRATE_REQUEST, 32_000);
            opus::opus_encoder_ctl!(it, opus::OPUS_SET_COMPLEXITY_REQUEST, 5);
            opus::opus_encoder_ctl!(it, opus::OPUS_SET_INBAND_FEC_REQUEST, 1);
            opus::opus_encoder_ctl!(it, opus::OPUS_SET_PACKET_LOSS_PERC_REQUEST, 10);
            Self(it)
        }
    }
    fn encode(&mut self, pcm: &[i16]) -> Option<Bytes> {
        let mut out = [0; 1275];
        let size = unsafe {
            opus::opus_encode(
                self.0,
                pcm.as_ptr(),
                pcm.len() as i32,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        (size > 0).then(|| Bytes::copy_from_slice(&out[..size as usize]))
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { opus::opus_encoder_destroy(self.0) }
    }
}
impl Decoder {
    fn new() -> Self {
        let mut error = 0;
        let it = unsafe { opus::opus_decoder_create(RATE as i32, 1, &mut error) };
        assert!(!it.is_null(), "Opus: {error}");
        Self(it)
    }
    /// Paket yoksa eksik sesi tahmin eder. `repair`, bir önceki kayıp paketi bundan onarır.
    fn decode(&mut self, packet: Option<&[u8]>, repair: bool) -> Vec<i16> {
        let mut pcm = vec![0; LONGEST];
        let (data, size) = packet.map_or((std::ptr::null(), 0), |p| (p.as_ptr(), p.len() as i32));
        let room = if packet.is_some() && !repair {
            LONGEST
        } else {
            FRAME
        };
        // Paket karşı taraftan gelir. Çözücünün iç denetimi panikle biterse yalnız ses atlanır.
        let count = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            opus::opus_decode(
                self.0,
                data,
                size,
                pcm.as_mut_ptr(),
                room as i32,
                repair as i32,
            )
        }));
        match count {
            Ok(count) if count > 0 => pcm.truncate(count as usize),
            Ok(_) => pcm = vec![0; FRAME],
            Err(_) => {
                *self = Self::new();
                pcm = vec![0; FRAME];
            }
        }
        pcm
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { opus::opus_decoder_destroy(self.0) }
    }
}

#[derive(Debug, PartialEq)]
enum Next {
    Packet(Bytes),
    /// Paket kayıp. Varsa sonraki paket onu onarabilir.
    Lost(Option<Bytes>),
    /// Gösterilecek ses yok, birikmesi bekleniyor.
    Empty,
}
/// Ağdan düzensiz gelen paketleri sıraya koyar. Gecikme ağa göre uzar, sakinleşince kısalır.
struct Jitter {
    packets: BTreeMap<u64, Bytes>,
    next: u64,
    newest: u64,
    started: bool,
    waiting: bool,
    /// Çalmadan önce biriken paket.
    target: usize,
    /// Son bir saniyede bekleyen en az paket.
    least: usize,
    pulls: u8,
}
impl Jitter {
    const MOST: usize = 50;
    fn new() -> Self {
        Self {
            packets: BTreeMap::new(),
            next: 0,
            newest: 0,
            started: false,
            waiting: true,
            target: 3,
            least: usize::MAX,
            pulls: 0,
        }
    }
    fn push(&mut self, seq: u16, data: Bytes) {
        if data.is_empty() {
            return;
        }
        if !self.started {
            // Sıra numarası dolanabilir, başta geriye de yer bırakılır.
            self.newest = (1 << 32) + seq as u64;
            self.next = self.newest;
            self.started = true;
        }
        let step = seq.wrapping_sub(self.newest as u16) as i16;
        let at = self.newest.saturating_add_signed(step as i64);
        if step.unsigned_abs() > 1000 {
            // Karşı taraf akışı yeniden başlattı.
            self.packets.clear();
            self.started = false;
            self.waiting = true;
            return self.push(seq, data);
        }
        if at < self.next {
            if !self.waiting || !self.packets.is_empty() {
                return;
            }
            self.next = at;
        }
        self.newest = self.newest.max(at);
        self.packets.insert(at, data);
        while self.packets.len() > Self::MOST {
            self.packets.pop_first();
            self.next = *self.packets.keys().next().unwrap();
        }
    }
    fn pull(&mut self) -> Next {
        if self.waiting {
            if self.packets.len() < self.target {
                return Next::Empty;
            }
            self.waiting = false;
            self.least = usize::MAX;
            self.pulls = 0;
            self.next = *self.packets.keys().next().unwrap();
        }
        if self.packets.is_empty() {
            self.waiting = true;
            self.target = (self.target + 1).min(10);
            return Next::Empty;
        }
        self.least = self.least.min(self.packets.len());
        self.pulls += 1;
        if self.pulls == 50 {
            // Bir saniye boyunca hep fazlası vardı: gecikmeyi bir paket kısalt.
            if self.least > self.target {
                self.packets.remove(&self.next);
                self.next += 1;
            } else if self.least > 2 && self.target > 2 {
                self.target -= 1;
            }
            (self.pulls, self.least) = (0, usize::MAX);
        }
        let at = self.next;
        self.next += 1;
        match self.packets.remove(&at) {
            Some(data) => Next::Packet(data),
            None => Next::Lost(self.packets.get(&self.next).cloned()),
        }
    }
}

/// Karşı taraf yokken duyulan ses.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Silent,
    /// Aradığımız telefon çalıyor.
    Waiting,
    /// Bizi arıyorlar.
    Ringing,
    /// Karşı tarafın sesi.
    Voice,
}
impl Tone {
    fn of(n: u8) -> Self {
        [Self::Silent, Self::Waiting, Self::Ringing, Self::Voice][n as usize]
    }
    fn sample(self, at: usize) -> i16 {
        let (ms, t) = (at * 1000 / RATE, at as f32 / RATE as f32);
        let wave = |hz: f32| (t * hz * std::f32::consts::TAU).sin();
        // Kenarları yumuşatır, çıt sesi olmaz.
        let edge = |from: usize, long: usize| {
            let here = ms.saturating_sub(from);
            if ms < from || here >= long {
                return 0.;
            }
            (here.min(long - here) as f32 / 12.).min(1.)
        };
        let level = match self {
            Self::Waiting => wave(450.) * edge(0, 1500) * 0.12,
            Self::Ringing => {
                (wave(659.) * (edge(0, 220) + edge(520, 220))
                    + wave(880.) * (edge(240, 260) + edge(760, 420)))
                    * 0.28
            }
            _ => 0.,
        };
        (level * i16::MAX as f32) as i16
    }
}
struct Mic {
    encoder: Encoder,
    raw: Vec<i16>,
    clean: Vec<i16>,
}
struct Ear {
    decoder: Decoder,
    jitter: Jitter,
    /// Çözülmüş ve hoparlöre verilmeyi bekleyen ses.
    voice: VecDeque<i16>,
    ready: VecDeque<i16>,
    /// Art arda üretilen boş ses. Uzun boşluk sessizdir.
    empty: u8,
    clock: usize,
}
/// Mikrofon, hoparlör ve ağın buluştuğu yer. Ses aygıtları yalnız `heard` ve `speak` çağırır.
pub struct Mixer {
    mic: Mutex<Mic>,
    ear: Mutex<Ear>,
    tone: AtomicU8,
    /// Mikrofon karşı tarafa gidiyor.
    live: AtomicBool,
    muted: AtomicBool,
    out: mpsc::Sender<Bytes>,
    /// Telefonlarda yankıyı Android giderir.
    #[cfg(not(target_os = "android"))]
    echo: Mutex<sonora::AudioProcessing>,
}
impl Mixer {
    pub fn new(tone: Tone) -> (Arc<Self>, mpsc::Receiver<Bytes>) {
        let (out, packets) = mpsc::channel(10);
        let mixer = Self {
            mic: Mutex::new(Mic {
                encoder: Encoder::new(),
                raw: vec![],
                clean: vec![],
            }),
            ear: Mutex::new(Ear {
                decoder: Decoder::new(),
                jitter: Jitter::new(),
                voice: VecDeque::new(),
                ready: VecDeque::new(),
                empty: 0,
                clock: 0,
            }),
            tone: AtomicU8::new(tone as u8),
            live: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            out,
            #[cfg(not(target_os = "android"))]
            echo: Mutex::new({
                use sonora::{Config, StreamConfig, config};
                let line = StreamConfig::new(RATE as u32, 1);
                sonora::AudioProcessing::builder()
                    .config(Config {
                        echo_canceller: Some(config::EchoCanceller::default()),
                        noise_suppression: Some(config::NoiseSuppression::default()),
                        gain_controller2: Some(config::GainController2 {
                            adaptive_digital: Some(config::AdaptiveDigital::default()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    })
                    .capture_config(line)
                    .render_config(line)
                    .build()
            }),
        };
        (Arc::new(mixer), packets)
    }
    pub fn tone(&self, tone: Tone) {
        self.tone.store(tone as u8, Ordering::SeqCst);
        self.ear.lock().unwrap().clock = 0;
    }
    pub fn live(&self) {
        self.tone(Tone::Voice);
        self.live.store(true, Ordering::SeqCst);
    }
    pub fn mute(&self, on: bool) {
        self.muted.store(on, Ordering::SeqCst);
    }
    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::SeqCst)
    }
    fn received(&self, seq: u16, data: Bytes) {
        self.ear.lock().unwrap().jitter.push(seq, data);
    }
    /// Mikrofondan gelen ses, 48 kHz tek kanal.
    pub fn heard(&self, pcm: &[i16]) {
        let mic = &mut *self.mic.lock().unwrap();
        mic.raw.extend_from_slice(pcm);
        let whole = mic.raw.len() / STEP * STEP;
        for step in mic.raw[..whole].chunks(STEP) {
            let mut clean = [0; STEP];
            #[cfg(target_os = "android")]
            clean.copy_from_slice(step);
            #[cfg(not(target_os = "android"))]
            {
                let mut echo = self.echo.lock().unwrap();
                let _ = echo.set_stream_delay_ms(60);
                if echo.process_capture_i16(step, &mut clean).is_err() {
                    clean.copy_from_slice(step);
                }
            }
            if self.muted() {
                clean.fill(0);
            }
            mic.clean.extend_from_slice(&clean);
            if mic.clean.len() == FRAME {
                if self.live.load(Ordering::SeqCst)
                    && let Some(packet) = mic.encoder.encode(&mic.clean)
                {
                    // Ağ yetişemiyorsa eski ses birikmez, atılır.
                    let _ = self.out.try_send(packet);
                }
                mic.clean.clear();
            }
        }
        mic.raw.drain(..whole);
    }
    /// Hoparlörün istediği sesi doldurur.
    pub fn speak(&self, pcm: &mut [i16]) {
        let ear = &mut *self.ear.lock().unwrap();
        while ear.ready.len() < pcm.len() {
            let mut step = [0; STEP];
            match Tone::of(self.tone.load(Ordering::SeqCst)) {
                Tone::Voice => {
                    while ear.voice.len() < STEP {
                        let voice = ear.next();
                        ear.voice.extend(voice);
                    }
                    step.iter_mut()
                        .zip(ear.voice.drain(..STEP))
                        .for_each(|(to, from)| *to = from);
                }
                tone => {
                    let cycle = RATE * if tone == Tone::Waiting { 5 } else { 3 };
                    for s in &mut step {
                        *s = tone.sample(ear.clock % cycle);
                        ear.clock += 1;
                    }
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                let far = step;
                let _ = self
                    .echo
                    .lock()
                    .unwrap()
                    .process_render_i16(&far, &mut step);
            }
            ear.ready.extend(step);
        }
        let all = ear.ready.drain(..pcm.len());
        pcm.iter_mut().zip(all).for_each(|(to, from)| *to = from);
    }
}
impl Ear {
    fn next(&mut self) -> Vec<i16> {
        match self.jitter.pull() {
            Next::Packet(data) => {
                self.empty = 0;
                self.decoder.decode(Some(&data), false)
            }
            Next::Lost(Some(after)) => self.decoder.decode(Some(&after), true),
            Next::Lost(None) => self.decoder.decode(None, false),
            Next::Empty if self.jitter.started && self.empty < 5 => {
                self.empty += 1;
                self.decoder.decode(None, false)
            }
            Next::Empty => vec![0; FRAME],
        }
    }
}

/// Ses kartının biçimini 48 kHz tek kanala ve geriye çevirir.
#[cfg(any(windows, test))]
pub struct Rate {
    step: f64,
    at: f64,
    last: f32,
}
#[cfg(any(windows, test))]
impl Rate {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            step: from as f64 / to as f64,
            at: 1.,
            last: 0.,
        }
    }
    /// `next` istenen hızda örnek verir, dönen değer yeni hızdaki sonraki örnektir.
    pub fn next(&mut self, mut next: impl FnMut() -> Option<f32>, head: &mut f32) -> Option<f32> {
        while self.at >= 1. {
            self.last = *head;
            *head = next()?;
            self.at -= 1.;
        }
        let out = self.last + (*head - self.last) * self.at as f32;
        self.at += self.step;
        Some(out)
    }
}

/// `TURNA_CALL_LOG` varsa aramanın adımlarını yazar. Adres, ad ve parola yazılmaz.
pub fn trace(what: impl FnOnce() -> String) {
    if std::env::var_os("TURNA_CALL_LOG").is_some() {
        let now = chrono::Local::now().format("%H:%M:%S%.3f");
        eprintln!("arama {now} {}", what());
    }
}
/// Adres satırının yalnız türü: aile, kapsam ve `host`, `srflx` ya da `relay`.
pub fn kind(line: &str) -> String {
    let words = line.split(' ').collect::<Vec<_>>();
    let ip = words
        .get(4)
        .and_then(|ip| ip.parse::<std::net::IpAddr>().ok());
    let scope = match ip {
        Some(std::net::IpAddr::V4(ip)) if ip.is_private() => "IPv4 yerel",
        Some(std::net::IpAddr::V4(ip)) if ip.octets()[0] == 100 && ip.octets()[1] & 192 == 64 => {
            "IPv4 operatör ağı"
        }
        Some(std::net::IpAddr::V4(_)) => "IPv4 genel",
        Some(std::net::IpAddr::V6(ip)) if ip.segments()[0] & 0xe000 == 0x2000 => "IPv6 genel",
        Some(std::net::IpAddr::V6(_)) => "IPv6 yerel",
        None => "?",
    };
    format!("{} {scope}", words.get(7).unwrap_or(&"?"))
}

/// Bağlantıya verilen iş.
pub enum Do {
    Offer,
    /// Karşı tarafın teklifi (`true`) veya yanıtı.
    Remote(String, bool),
    Candidate(String),
}
/// Bağlantıdan gelen haber.
pub enum Said {
    /// Kendi teklifimiz veya yanıtımız.
    Local(String),
    Candidate(String),
    Up,
    Weak,
    Down,
}
/// Aramanın ağ işi kendi iş parçacığında yürür. Mesaj eşitlemesi sesi kesmez.
fn runtime() -> &'static tokio::runtime::Runtime {
    static IT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    IT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("arama")
            .enable_all()
            .build()
            .unwrap()
    })
}
/// Görüntülü aramanın görüntüsü ve gönderilecek kareleri.
pub type Picture = (Arc<Lens>, mpsc::Receiver<Coded>);
/// Bağlantıyı başlatır. Dönen kanal bırakılınca bağlantı kapanır.
pub fn start(
    servers: Vec<RTCIceServer>,
    mixer: Arc<Mixer>,
    packets: mpsc::Receiver<Bytes>,
    video: Option<Picture>,
    said: impl Fn(Said) + Send + Sync + 'static,
) -> mpsc::UnboundedSender<Do> {
    let (tx, rx) = mpsc::unbounded_channel();
    let said = Arc::new(said);
    runtime().spawn(async move {
        if let Err(e) = carry(servers, mixer, packets, video, rx, said.clone()).await {
            eprintln!("Turna: arama bağlantısı: {e}");
            said(Said::Down);
        }
    });
    tx
}
fn codec() -> RTCRtpCodecCapability {
    RTCRtpCodecCapability {
        mime_type: media_engine::MIME_TYPE_OPUS.into(),
        clock_rate: RATE as u32,
        channels: 2,
        sdp_fmtp_line: "minptime=10;useinbandfec=1".into(),
        rtcp_feedback: vec![],
    }
}
fn video_codec() -> RTCRtpCodecCapability {
    RTCRtpCodecCapability {
        mime_type: media_engine::MIME_TYPE_H264.into(),
        clock_rate: 90_000,
        channels: 0,
        sdp_fmtp_line: "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
            .into(),
        rtcp_feedback: [("nack", ""), ("nack", "pli"), ("ccm", "fir")]
            .map(|(typ, parameter)| RTCPFeedback {
                typ: typ.into(),
                parameter: parameter.into(),
            })
            .into(),
    }
}
async fn connection(
    servers: Vec<RTCIceServer>,
    video: bool,
) -> webrtc::error::Result<RTCPeerConnection> {
    let mut media = media_engine::MediaEngine::default();
    let opus = RTCRtpCodecParameters {
        capability: codec(),
        payload_type: 111,
        ..Default::default()
    };
    media.register_codec(opus, Audio)?;
    let mut reports = interceptor_registry::configure_rtcp_reports(Registry::new());
    if video {
        let h264 = RTCRtpCodecParameters {
            capability: video_codec(),
            payload_type: 102,
            ..Default::default()
        };
        media.register_codec(h264, Video)?;
        reports = interceptor_registry::configure_nack(reports, &mut media);
    }
    let mut settings = SettingEngine::default();
    settings.set_network_types(vec![NetworkType::Udp4, NetworkType::Udp6]);
    settings.set_ice_timeouts(
        Some(Duration::from_secs(6)),
        Some(Duration::from_secs(25)),
        Some(Duration::from_secs(2)),
    );
    // Sanal ağların adresi karşı tarafın işine yaramaz.
    settings.set_interface_filter(Box::new(|name| {
        !["docker", "br-", "veth", "virbr"]
            .iter()
            .any(|p| name.starts_with(p))
    }));
    APIBuilder::new()
        .with_media_engine(media)
        .with_interceptor_registry(reports)
        .with_setting_engine(settings)
        .build()
        .new_peer_connection(RTCConfiguration {
            ice_servers: servers,
            // Sınamada doğrudan yol kapatılıp yalnız aktarıcı denenir.
            #[cfg(test)]
            ice_transport_policy: if std::env::var_os("TURNA_TEST_TURN").is_some() {
                webrtc::peer_connection::policy::ice_transport_policy::RTCIceTransportPolicy::Relay
            } else {
                Default::default()
            },
            ..Default::default()
        })
        .await
}
async fn carry(
    servers: Vec<RTCIceServer>,
    mixer: Arc<Mixer>,
    mut packets: mpsc::Receiver<Bytes>,
    video: Option<Picture>,
    mut work: mpsc::UnboundedReceiver<Do>,
    said: Arc<impl Fn(Said) + Send + Sync + 'static>,
) -> webrtc::error::Result<()> {
    let pc = Arc::new(connection(servers, video.is_some()).await?);
    let (lens, mut frames) = video.unzip();
    let result = async {
        let track = Arc::new(TrackLocalStaticSample::new(
            codec(),
            "ses".into(),
            "turna".into(),
        ));
        let sender = pc.add_track(track.clone()).await?;
        // Okunmayan RTCP raporları birikmesin.
        tokio::spawn(async move { while sender.read_rtcp().await.is_ok() {} });
        let mut film = None;
        if let Some(lens) = &lens {
            let track = Arc::new(TrackLocalStaticSample::new(
                video_codec(),
                "goruntu".into(),
                "turna".into(),
            ));
            let sender = pc.add_track(track.clone()).await?;
            tokio::spawn(obey(sender, lens.clone()));
            film = Some(track);
        }
        let tell = said.clone();
        pc.on_ice_candidate(Box::new(move |found| {
            if let Some(line) = found.and_then(|c| c.to_json().ok()) {
                tell(Said::Candidate(line.candidate));
            }
            Box::pin(async {})
        }));
        let (tell, eye) = (said.clone(), lens.clone());
        pc.on_ice_connection_state_change(Box::new(|state| {
            trace(|| format!("ICE {state}"));
            Box::pin(async {})
        }));
        pc.on_peer_connection_state_change(Box::new(move |state| {
            trace(|| format!("bağlantı {state}"));
            match state {
                Link::Connected => {
                    if let Some(eye) = &eye {
                        eye.refresh();
                    }
                    tell(Said::Up)
                }
                Link::Disconnected => tell(Said::Weak),
                Link::Failed | Link::Closed => tell(Said::Down),
                _ => {}
            }
            Box::pin(async {})
        }));
        let ear = mixer.clone();
        let (weak, eye) = (Arc::downgrade(&pc), lens.clone());
        pc.on_track(Box::new(move |track, _, _| {
            if track.kind() == Video {
                if let Some(eye) = &eye {
                    tokio::spawn(see(track, eye.clone(), weak.clone()));
                }
                return Box::pin(async {});
            }
            let ear = ear.clone();
            tokio::spawn(async move {
                while let Ok((packet, _)) = track.read_rtp().await {
                    // Numarası bildirilmeyen bir görüntü de ses diye gelebilir.
                    if track.codec().capability.mime_type != media_engine::MIME_TYPE_OPUS {
                        continue;
                    }
                    ear.received(packet.header.sequence_number, packet.payload);
                }
            });
            Box::pin(async {})
        }));
        let mut early = vec![];
        loop {
            tokio::select! {
                job = work.recv() => match job {
                    None => return Ok(()),
                    Some(Do::Offer) => {
                        let offer = pc.create_offer(None).await?;
                        said(Said::Local(offer.sdp.clone()));
                        pc.set_local_description(offer).await?;
                    }
                    Some(Do::Remote(sdp, offer)) => {
                        let sdp = if offer {
                            RTCSessionDescription::offer(sdp)?
                        } else {
                            RTCSessionDescription::answer(sdp)?
                        };
                        pc.set_remote_description(sdp).await?;
                        for line in early.drain(..) {
                            add(&pc, line).await;
                        }
                        if offer {
                            let answer = pc.create_answer(None).await?;
                            said(Said::Local(answer.sdp.clone()));
                            pc.set_local_description(answer).await?;
                        }
                    }
                    Some(Do::Candidate(line)) if pc.remote_description().await.is_none() => {
                        early.push(line);
                    }
                    Some(Do::Candidate(line)) => add(&pc, line).await,
                },
                Some(data) = packets.recv() => {
                    let duration = Duration::from_millis(20);
                    let sample = Sample { data, duration, ..Default::default() };
                    let _ = track.write_sample(&sample).await;
                }
                Some((data, duration)) = async {
                    match &mut frames {
                        Some(frames) => frames.recv().await,
                        None => std::future::pending().await,
                    }
                } => {
                    let sample = Sample { data, duration, ..Default::default() };
                    if let Some(film) = &film {
                        let _ = film.write_sample(&sample).await;
                    }
                }
            }
        }
    }
    .await;
    let _ = pc.close().await;
    result
}
/// Karşı tarafın görüntümüz hakkındaki isteklerine uyar: tam kare ve hız.
async fn obey(sender: Arc<RTCRtpSender>, lens: Arc<Lens>) {
    let own = sender.get_parameters().await;
    let own = own.encodings.first().map(|e| e.ssrc);
    while let Ok((packets, _)) = sender.read_rtcp().await {
        for packet in packets {
            let packet = packet.as_any();
            if packet.is::<PictureLossIndication>() || packet.is::<FullIntraRequest>() {
                lens.refresh();
            } else if let Some(report) = packet.downcast_ref::<ReceiverReport>()
                && let Some(ours) = report.reports.iter().find(|r| Some(r.ssrc) == own)
            {
                lens.loss(ours.fraction_lost as f32 / 256.);
            }
        }
    }
}
/// Gelen paketlerden kareleri kurar. Bozulunca karşıdan tam kare ister.
async fn see(track: Arc<TrackRemote>, lens: Arc<Lens>, pc: Weak<RTCPeerConnection>) {
    let late = Duration::from_millis(250);
    let mut builder =
        SampleBuilder::new(256, H264Packet::default(), 90_000).with_max_time_delay(late);
    let mut tick = tokio::time::interval(Duration::from_millis(400));
    loop {
        tokio::select! {
            packet = track.read_rtp() => {
                let Ok((packet, _)) = packet else { return };
                builder.push(packet);
                while let Some(sample) = builder.pop() {
                    lens.arrived(sample.data, sample.prev_dropped_packets > 0);
                }
            }
            _ = tick.tick() => {
                let Some(pc) = pc.upgrade() else { return };
                if lens.lacks() {
                    let ask = PictureLossIndication { sender_ssrc: 0, media_ssrc: track.ssrc() };
                    let _ = pc.write_rtcp(&[Box::new(ask)]).await;
                }
            }
        }
    }
}
/// Açılamayan tek bir adres aramayı bitirmez.
async fn add(pc: &RTCPeerConnection, line: String) {
    let candidate = RTCIceCandidateInit {
        candidate: line,
        sdp_mid: Some("0".into()),
        sdp_mline_index: Some(0),
        username_fragment: None,
    };
    if let Err(e) = pc.add_ice_candidate(candidate).await {
        eprintln!("Turna: arama adresi kullanılamadı: {e}");
    }
}

/// Sınamalarda ses kartı açılmaz: mikrofon bir ses dalgası, hoparlör bir ölçer olur.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::time::Instant;
    /// Son duyulan seslerin gücü.
    pub static LEVELS: Mutex<Vec<(usize, f64)>> = Mutex::new(vec![]);
    pub use crate::lens::fake::{film, film_off};
    pub fn call_mic() {}
    pub fn call_off() {}
    pub fn ring(_chat: &str, _title: &str, _video: bool) {}
    pub fn ring_off() {}
    pub fn call_on(mixer: &Arc<Mixer>) {
        if Arc::weak_count(mixer) > 0 {
            return;
        }
        let weak = Arc::downgrade(mixer);
        // İki uç konuşmadaki gibi sırayla ses verir. Aynı anda verseydi yankı sanılabilirdi.
        static COUNT: AtomicU8 = AtomicU8::new(0);
        let turn = COUNT.fetch_add(1, Ordering::SeqCst) as u128 % 2;
        let pitch = 110. + 47. * turn as f32;
        let began = std::time::SystemTime::UNIX_EPOCH;
        std::thread::spawn(move || {
            let (mut at, mut next) = (0, Instant::now());
            while let Some(mixer) = weak.upgrade() {
                let second = began.elapsed().unwrap().as_millis() / 700;
                mixer.heard(&if second % 2 == turn {
                    pitched(pitch, at, STEP)
                } else {
                    vec![0; STEP]
                });
                at += STEP;
                let mut out = [0; STEP];
                mixer.speak(&mut out);
                let id = Arc::as_ptr(&mixer) as usize;
                if Tone::of(mixer.tone.load(Ordering::SeqCst)) == Tone::Voice {
                    LEVELS.lock().unwrap().push((id, power(&out)));
                }
                drop(mixer);
                next += Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
    }
    /// Konuşmaya benzeyen, şiddeti değişen ses.
    pub fn wave(from: usize, count: usize) -> Vec<i16> {
        pitched(140., from, count)
    }
    fn pitched(hz: f32, from: usize, count: usize) -> Vec<i16> {
        let one = |n: usize| {
            let t = n as f32 / RATE as f32;
            let loud = 0.55 + 0.45 * (t * 19.).sin();
            let sum: f32 = (1..12)
                .map(|k| (t * hz * k as f32 * std::f32::consts::TAU).sin() / k as f32)
                .sum();
            (sum * loud * 5000.) as i16
        };
        (from..from + count).map(one).collect()
    }
    pub fn power(pcm: &[i16]) -> f64 {
        let sum: f64 = pcm.iter().map(|s| (*s as f64).powi(2)).sum();
        (sum / pcm.len().max(1) as f64).sqrt()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn packet(n: u8) -> Bytes {
        vec![n].into()
    }
    #[test]
    fn orders_packets() {
        let mut j = Jitter::new();
        // Sıra numarası dolanırken karışık gelir, biri yinelenir, biri kaybolur.
        for (seq, n) in [(65535, 1), (1, 3), (0, 2), (0, 2), (3, 5)] {
            j.push(seq, packet(n));
        }
        for n in [1, 2, 3] {
            assert_eq!(j.pull(), Next::Packet(packet(n)));
        }
        assert_eq!(j.pull(), Next::Lost(Some(packet(5))));
        j.push(2, packet(4));
        assert_eq!(j.pull(), Next::Packet(packet(5)));
        assert_eq!(j.pull(), Next::Empty);
        // Kesintiden sonra daha çok biriktirir.
        for seq in 4..7 {
            j.push(seq, packet(0));
        }
        assert_eq!(j.pull(), Next::Empty);
        j.push(7, packet(0));
        assert!(matches!(j.pull(), Next::Packet(_)));
    }
    #[test]
    fn bounds_delay() {
        let mut j = Jitter::new();
        for seq in 0..500 {
            j.push(seq, packet(1));
        }
        assert!(j.packets.len() <= Jitter::MOST);
        // Aynı hızda gelip giderken fazla gecikme erir.
        for seq in 500..5000 {
            j.push(seq, packet(1));
            j.pull();
        }
        assert!(j.packets.len() <= 6, "{}", j.packets.len());
        // Yeniden başlayan akış beklemez.
        j.push(30_000, packet(9));
        assert_eq!(j.packets.len(), 1);
    }
    #[test]
    fn survives_bad_packets() {
        let mut decoder = Decoder::new();
        let mut seed = 7u32;
        for size in 1..400 {
            let junk = (0..size).map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            });
            let junk = junk.collect::<Vec<_>>();
            assert!(!decoder.decode(Some(&junk), size % 2 == 0).is_empty());
        }
    }
    /// Ses, yankı giderici ve kodlayıcıdan geçip anlaşılır güçte çıkar.
    #[test]
    fn carries_sound() {
        let (near, mut packets) = Mixer::new(Tone::Voice);
        let (far, _) = Mixer::new(Tone::Voice);
        near.live();
        let (mut seq, mut level) = (0, 0.);
        for n in 0..300 {
            near.heard(&fake::wave(n * STEP, STEP));
            while let Ok(data) = packets.try_recv() {
                far.received(seq, data);
                seq += 1;
            }
            let mut out = [0; STEP];
            far.speak(&mut out);
            if n > 200 {
                level += fake::power(&out) / 99.;
            }
        }
        assert!(level > 300., "{level}");
        near.mute(true);
        let mut level = 0f64;
        for n in 300..400 {
            near.heard(&fake::wave(n * STEP, STEP));
            while let Ok(data) = packets.try_recv() {
                far.received(seq, data);
                seq += 1;
            }
            let mut out = [0; STEP];
            far.speak(&mut out);
            if n > 370 {
                level = level.max(fake::power(&out));
            }
        }
        assert!(level < 30., "{level}");
    }
    /// Hoparlörden çıkıp mikrofona dönen ses karşı tarafa geri gitmez.
    #[test]
    fn removes_echo() {
        let (here, mut packets) = Mixer::new(Tone::Voice);
        let (far, mut voice) = Mixer::new(Tone::Voice);
        here.live();
        far.live();
        let mut decoder = Decoder::new();
        let mut room = VecDeque::from(vec![0; STEP * 4]);
        let (mut seq, mut echo, mut back) = (0, 0., 0.);
        for n in 0..1000 {
            far.heard(&fake::wave(n * STEP, STEP));
            while let Ok(data) = voice.try_recv() {
                here.received(seq, data);
                seq += 1;
            }
            let mut out = [0; STEP];
            here.speak(&mut out);
            room.extend(out.iter().map(|s| s / 2));
            let mic = room.drain(..STEP).collect::<Vec<_>>();
            here.heard(&mic);
            while let Ok(data) = packets.try_recv() {
                let pcm = decoder.decode(Some(&data), false);
                if n > 700 {
                    back += fake::power(&pcm);
                    echo += fake::power(&mic);
                }
            }
        }
        println!("yankı {echo:.0}, kalan {back:.0}");
        assert!(back < echo / 10., "{echo} {back}");
    }
    /// Doğrudan yol yokken ses TURN üzerinden gider. `TURNA_TEST_TURN=adres:kapı`; ad ve parola
    /// `TURNA_TEST_TURN_USER` ile `TURNA_TEST_TURN_PASS`, yoksa `turna`.
    #[test]
    #[ignore]
    fn relays_sound() {
        let host = std::env::var("TURNA_TEST_TURN").unwrap();
        let login = |name| std::env::var(name).unwrap_or("turna".into());
        let servers = || {
            vec![RTCIceServer {
                urls: vec![format!("turn:{host}?transport=udp")],
                username: login("TURNA_TEST_TURN_USER"),
                credential: login("TURNA_TEST_TURN_PASS"),
            }]
        };
        let (tell, news) = std::sync::mpsc::channel();
        let end = |n: usize| {
            let (mixer, packets) = Mixer::new(Tone::Voice);
            let tell = tell.clone();
            let to = start(servers(), mixer.clone(), packets, None, move |said| {
                let _ = tell.send((n, said));
            });
            (mixer, to)
        };
        let ends = [end(0), end(1)];
        let _ = ends[0].1.send(Do::Offer);
        let began = std::time::Instant::now();
        let mut up = [false; 2];
        while up != [true; 2] {
            let left = Duration::from_secs(20).saturating_sub(began.elapsed());
            let (n, said) = news.recv_timeout(left).expect("bağlanmadı");
            let other = &ends[1 - n].1;
            match said {
                Said::Local(sdp) => drop(other.send(Do::Remote(sdp, n == 0))),
                Said::Candidate(line) => {
                    println!("{n} {line}");
                    let _ = other.send(Do::Candidate(line));
                }
                Said::Up => up[n] = true,
                Said::Weak => {}
                Said::Down => panic!("{n} koptu"),
            }
        }
        println!("bağlandı: {:?}", began.elapsed());
    }
    #[test]
    fn changes_rate() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (16_000, 48_000)] {
            let tone = |rate: u32, n: usize| (n as f32 / rate as f32 * 2765.).sin();
            let mut source = (0..from as usize).map(|n| tone(from, n));
            let (mut rate, mut head) = (Rate::new(from, to), 0.);
            let mut out = vec![];
            while let Some(s) = rate.next(|| source.next(), &mut head) {
                out.push(s);
            }
            assert!(out.len().abs_diff(to as usize) < 5, "{}", out.len());
            let wrong = (10..out.len()).map(|n| (out[n] - tone(to, n)).abs());
            assert!(wrong.fold(0., f32::max) < 0.2, "{from} {to}");
        }
    }
}
