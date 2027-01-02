//! Sesli aramanın sinyalleşmesi. Çaldırma XEP-0353, görüşme Jingle (XEP-0166, 0167, 0176, 0320).
//! Karşı taraf adresimizi ancak biz aradıktan veya yanıtladıktan sonra öğrenir.
use super::{
    about::element,
    jingle::{self, DTLS, ICE, JINGLE, RTP, Side},
    *,
};
#[cfg(test)]
use crate::call::fake as system;
use crate::call::{self, Do, Mixer, Said, Tone};
use crate::lens::{Coded, Lens};
#[cfg(not(test))]
use crate::system;
use crate::words::say;
use std::{sync::Arc, time::Instant as Clock};
use webrtc::ice_transport::ice_server::RTCIceServer;

const ASK: &str = "urn:xmpp:jingle-message:0";
const RELAYS: &str = "urn:xmpp:extdisco:2";
const MISS: &str = "Cevapsız sesli arama";
/// Yanıt bekleme süresi.
const PATIENCE: Duration = Duration::from_secs(50);

#[derive(Clone, Copy, PartialEq)]
pub enum Stage {
    Calling,
    /// Karşı tarafın telefonu çalıyor.
    Ringing,
    /// Bizi arıyorlar.
    Incoming,
    Linking,
    Live,
    /// Ses kesildi, bağlantı yeniden kuruluyor.
    Weak,
}
/// Ekranda gösterilecek arama.
pub struct Ring {
    pub chat: String,
    pub title: String,
    pub stage: Stage,
    pub since: Option<Clock>,
    pub muted: bool,
    /// Görüntülü aramanın görüntüsü.
    pub lens: Option<Arc<Lens>>,
}
pub(super) struct Call {
    sid: String,
    peer: BareJid,
    /// Görüşülen cihaz. Diğer cihazlardan gelen istekler sayılmaz.
    full: Option<Jid>,
    /// Biz aradık.
    out: bool,
    stage: Stage,
    mixer: Arc<Mixer>,
    packets: Option<mpsc::Receiver<bytes::Bytes>>,
    /// Görüntülü aramada kamera ve ekran, gönderilecek kareler.
    lens: Option<Arc<Lens>>,
    frames: Option<mpsc::Receiver<Coded>>,
    /// Adres bulma ve aktarma sunucuları. Kendi sunucumuz yanıtlayana kadar boştur.
    servers: Option<Vec<RTCIceServer>>,
    media: Option<mpsc::UnboundedSender<Do>>,
    work: Vec<Do>,
    side: Option<Side>,
    /// Karşı tarafın içeriğe verdiği ad.
    name: String,
    film: Option<String>,
    began: Time,
    since: Option<Clock>,
    /// Karşı tarafın kabul edilen adres sayısı.
    found: usize,
    /// Karşı tarafın tarifi alındı.
    agreed: bool,
}
/// Aramanın kalıcı yazısı, görüntülüyse adıyla.
fn named(text: &str, video: bool) -> String {
    if video {
        let text = text.replace("Sesli", "Görüntülü");
        text.replace("sesli", "görüntülü")
    } else {
        text.into()
    }
}
#[derive(Default)]
pub(super) struct Calls {
    now: Option<Call>,
    /// Çevrimdışıyken gelen aramalar. Başka cihazda yanıtlanmış olabilir.
    missed: HashMap<String, Arrival>,
    /// Bu oturumda sonuçlanan aramalar, arşivden yeniden gelmesin.
    done: HashSet<String>,
}
/// Oturum hangi yolla biterse bitsin mikrofon açık kalmaz.
impl Drop for Calls {
    fn drop(&mut self) {
        system::ring_off();
        system::call_off();
        if let Some(lens) = self.now.take().and_then(|c| c.lens) {
            lens.close();
            system::film_off();
        }
    }
}
pub(super) fn features() -> [&'static str; 8] {
    [
        JINGLE,
        RTP,
        "urn:xmpp:jingle:apps:rtp:audio",
        "urn:xmpp:jingle:apps:rtp:video",
        ICE,
        DTLS,
        ASK,
        "urn:ietf:rfc:5761",
    ]
}
fn note(name: &str, sid: &str) -> Element {
    element(name, ASK, &[("id", sid)])
}
/// Sunucunun önerdiği STUN ve TURN adresleri (XEP-0215). Yalnız UDP kullanılır.
fn relays(payload: Option<Element>) -> Vec<RTCIceServer> {
    let services = payload.iter().flat_map(Element::children);
    let services = services.filter_map(|s| {
        let kind = s.attr("type").filter(|k| ["stun", "turn"].contains(k))?;
        if s.attr("transport").is_some_and(|t| t != "udp") {
            return None;
        }
        let host = s.attr("host")?;
        let plain = |c: char| c.is_ascii_alphanumeric() || ".-:".contains(c);
        if host.is_empty() || !host.chars().all(plain) {
            return None;
        }
        let host = match host.contains(':') {
            true => format!("[{host}]"),
            false => host.into(),
        };
        let port = s.attr("port").unwrap_or("3478").parse::<u16>().ok()?;
        let (username, credential) = (s.attr("username"), s.attr("password"));
        if kind == "turn" && (username.is_none() || credential.is_none()) {
            return None;
        }
        Some(RTCIceServer {
            urls: vec![match kind {
                "turn" => format!("turn:{host}:{port}?transport=udp"),
                _ => format!("stun:{host}:{port}"),
            }],
            username: username.unwrap_or_default().into(),
            credential: credential.unwrap_or_default().into(),
        })
    });
    services.take(6).collect()
}

impl Session {
    fn current(&mut self, sid: &str) -> Option<&mut Call> {
        self.calls.now.as_mut().filter(|c| c.sid == sid)
    }
    fn show_call(&self) {
        let ring = self.calls.now.as_ref().map(|c| Ring {
            chat: c.peer.to_string(),
            title: self.title(&c.peer.to_string()),
            stage: c.stage,
            since: c.since,
            muted: c.mixer.muted(),
            lens: c.lens.clone(),
        });
        self.emit.emit(Update::Call(ring));
    }
    fn check_later(&self, sid: &str, wait: Duration, why: Check) {
        let (inner, sid) = (self.inner.clone(), sid.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = inner.send(Inner::CallCheck(sid, why));
        });
    }
    /// Çaldırma iletisi. Arşivde durur, diğer cihazlar aramanın sonucunu görür.
    async fn signal(&mut self, to: Jid, payload: Element) {
        let mut msg = Message::chat(Some(to));
        let sid = payload.attr("id").unwrap_or_default();
        msg.id = Some(Id(format!("jm-{}-{sid}", payload.name())));
        msg.payloads.push(payload);
        msg.payloads.push(Element::bare("store", HINTS));
        self.send(msg).await;
    }
    async fn open_call(&mut self, sid: String, peer: BareJid, out: bool, video: bool) {
        let (lens, frames) = video.then(Lens::new).unzip();
        let (mixer, packets) = Mixer::new(if out {
            Tone::Silent
        } else if cfg!(target_os = "android") {
            // Telefonda zil, bildirimin kendi sesidir.
            Tone::Silent
        } else {
            Tone::Ringing
        });
        self.calls.now = Some(Call {
            sid: sid.clone(),
            peer,
            full: None,
            out,
            stage: if out { Stage::Calling } else { Stage::Incoming },
            mixer,
            packets: Some(packets),
            lens,
            frames,
            servers: None,
            media: None,
            work: vec![],
            side: None,
            name: "0".into(),
            film: None,
            began: chrono::Local::now(),
            since: None,
            found: 0,
            agreed: false,
        });
        self.check_later(&sid, PATIENCE, Check::Answer);
        self.check_later(&sid, Duration::from_secs(5), Check::Servers);
        if let Ok(domain) = Jid::new(self.me.domain().as_str()) {
            let query = IqRequest::Get(Element::bare("services", RELAYS));
            self.ask(Some(domain), query, Ask::Relays(sid)).await;
        }
    }
    pub(super) async fn dial(&mut self, to: BareJid, video: bool) {
        if self.calls.now.is_some() {
            return self.emit.failed("Önce süren aramayı bitir.");
        }
        let sid = random();
        self.open_call(sid.clone(), to.clone(), true, video).await;
        let mixer = self.calls.now.as_ref().unwrap().mixer.clone();
        system::call_on(&mixer);
        self.camera(video);
        self.show_call();
        let mut propose = note("propose", &sid);
        propose.append_child(element("description", RTP, &[("media", "audio")]));
        if video {
            propose.append_child(element("description", RTP, &[("media", "video")]));
        }
        self.signal(to.into(), propose).await;
    }
    /// Gelen aramayı yanıtlar.
    pub(super) async fn pick_up(&mut self) {
        let me = self.me.clone();
        let Some(call) = self.calls.now.as_mut() else {
            return;
        };
        if call.stage != Stage::Incoming {
            return;
        }
        call.stage = Stage::Linking;
        call.mixer.tone(Tone::Silent);
        let (sid, mixer) = (call.sid.clone(), call.mixer.clone());
        let full = call.full.clone();
        system::ring_off();
        system::call_on(&mixer);
        self.check_later(&sid, Duration::from_secs(35), Check::Link);
        self.show_call();
        // Diğer cihazlarımız susar, arayan görüşmeyi bu cihazla kurar.
        self.signal(me.into(), note("accept", &sid)).await;
        if let Some(full) = full {
            self.signal(full, note("proceed", &sid)).await;
        }
    }
    /// Kapat veya reddet.
    pub(super) async fn hang_up(&mut self) {
        let Some(call) = &self.calls.now else { return };
        let (sid, peer) = (call.sid.clone(), call.peer.clone());
        match call.stage {
            Stage::Incoming => {
                let me = self.me.clone();
                self.finish("Reddedilen sesli arama", None);
                self.signal(me.into(), note("reject", &sid)).await;
                self.signal(peer.into(), note("reject", &sid)).await;
            }
            Stage::Calling | Stage::Ringing => {
                self.finish("Yanıtlanmayan sesli arama", None);
                self.signal(peer.into(), note("retract", &sid)).await;
            }
            _ => self.terminate("success", None).await,
        }
    }
    /// Kamerayı açar veya kapatır. Yalnız görüntülü aramada, yanıtlayınca çalışır.
    pub(super) fn camera(&mut self, on: bool) {
        let call = self.calls.now.as_ref();
        let Some(call) = call.filter(|c| c.stage != Stage::Incoming) else {
            return;
        };
        let Some(lens) = &call.lens else { return };
        if lens.on() == on {
            return;
        }
        lens.turn_on(on);
        if on {
            system::film(lens, lens.front());
        } else {
            system::film_off();
        }
        self.show_call();
    }
    /// Ön ve arka kamera arasında geçer.
    pub(super) fn flip(&mut self) {
        let lens = self.calls.now.as_ref().and_then(|c| c.lens.as_ref());
        if let Some(lens) = lens.filter(|l| l.on()) {
            lens.flip();
            system::film(lens, lens.front());
        }
    }
    fn close_lens(call: &mut Call) {
        call.frames = None;
        if let Some(lens) = call.lens.take() {
            lens.close();
            system::film_off();
        }
    }
    pub(super) fn mute(&mut self, on: bool) {
        if let Some(call) = &self.calls.now {
            call.mixer.mute(on);
            self.show_call();
        }
    }
    /// Kurulan görüşmeyi karşı tarafa da bildirerek bitirir.
    async fn terminate(&mut self, reason: &str, why: Option<&str>) {
        let Some(call) = &self.calls.now else { return };
        let (full, sid) = (call.full.clone(), call.sid.clone());
        self.finish("", why);
        if let Some(full) = full {
            let mut jingle = self.jingle("session-terminate", &sid);
            let mut because = Element::bare("reason", JINGLE);
            because.append_child(Element::bare(reason, JINGLE));
            jingle.append_child(because);
            self.ask(Some(full), IqRequest::Set(jingle), Ask::Ignore)
                .await;
        }
    }
    /// Aramayı kapatır ve sohbete yazar. `text` boşsa sonuç görüşmeden anlaşılır.
    fn finish(&mut self, text: &str, why: Option<&str>) {
        let Some(mut call) = self.calls.now.take() else {
            return;
        };
        let video = call.lens.is_some();
        Self::close_lens(&mut call);
        system::ring_off();
        system::call_off();
        let text = match (call.since, text) {
            (Some(since), _) => {
                let ms = since.elapsed().as_millis() as i64;
                format!("Sesli arama · {}", crate::voice::clock(ms))
            }
            (None, "") => "Sesli arama kurulamadı".into(),
            (None, text) => text.into(),
        };
        let fresh = text == MISS;
        let text = named(&text, video);
        self.calls.done.insert(call.sid.clone());
        let arrival = self.call_line(&call.peer, &call.sid, call.out, text, call.began, fresh);
        self.deliver(arrival);
        self.emit.emit(Update::Call(None));
        if let Some(why) = why {
            self.emit.failed(why);
        }
    }
    fn call_line(
        &self,
        peer: &BareJid,
        sid: &str,
        own: bool,
        text: String,
        at: Time,
        fresh: bool,
    ) -> Arrival {
        Arrival {
            chat: peer.to_string(),
            who: Some(if own { &self.me } else { peer }.to_string()),
            secret: String::new(),
            sender: String::new(),
            text,
            file: false,
            own,
            // Sunucu bilgisidir, şifresiz mesaj gibi işaretlenmez.
            secure: true,
            locked: false,
            archive: String::new(),
            id: sid.into(),
            at,
            old: false,
            fresh,
            replace: None,
            reply: None,
            markable: false,
            call: true,
        }
    }
    /// Çevrimdışıyken gelen ve hiçbir cihazda yanıtlanmayan aramalar.
    pub(super) fn tell_missed(&mut self) {
        let mut missed = std::mem::take(&mut self.calls.missed)
            .into_values()
            .collect::<Vec<_>>();
        missed.sort_by_key(|a| a.at);
        for arrival in missed {
            self.deliver(arrival);
        }
    }
    /// Çaldırma iletisini işler. İleti aramayla ilgili değilse `false`.
    pub(super) async fn rung(
        &mut self,
        msg: &Message,
        from: &Jid,
        chat: &BareJid,
        own: bool,
        stored: Option<&Stored>,
        delay: Option<Time>,
    ) -> bool {
        let Some(payload) = msg.payloads.iter().find(|p| p.ns() == ASK) else {
            return false;
        };
        let sid = match payload.attr("id") {
            Some(sid) if (1..=128).contains(&sid.len()) => sid.to_owned(),
            _ => return true,
        };
        let media = |kind: &str| {
            let mut all = payload.children();
            all.any(|d| d.is("description", RTP) && d.attr("media") == Some(kind))
        };
        let miss = || named(MISS, media("video"));
        let name = payload.name();
        let late = delay.is_some_and(|at| (chrono::Local::now() - at).num_seconds() > 40);
        if stored.is_some() || late {
            let fresh = stored.is_none_or(|s| s.fresh);
            if name == "propose" && !own && fresh && !self.calls.done.contains(&sid) {
                if self.calls.now.as_ref().is_some_and(|c| c.sid == sid) {
                    return true;
                }
                let at = stored.and_then(|s| s.at).or(delay);
                let at = at.unwrap_or_else(chrono::Local::now);
                let mut line = self.call_line(chat, &sid, false, miss(), at, true);
                line.old = true;
                line.archive = stored.map(|s| s.archive.clone()).unwrap_or_default();
                self.calls.missed.insert(sid, line);
                if stored.is_none() && self.ready {
                    self.tell_missed();
                }
            } else if own && ["accept", "proceed", "reject"].contains(&name) {
                self.calls.missed.remove(&sid);
            }
            return true;
        }
        let known = self.current(&sid).is_some();
        match name {
            "propose" if own || known || self.calls.done.contains(&sid) => {}
            "propose" => {
                let id = chat.to_string();
                if self.metas.get(&id).is_some_and(|m| m.blocked) {
                    return true;
                }
                // Yabancının araması çalmaz, cevapsız arama olarak yazılır.
                if !self.knows(&id) {
                    self.calls.done.insert(sid.clone());
                    let now = chrono::Local::now();
                    let line = self.call_line(chat, &sid, false, miss(), now, true);
                    self.deliver(line);
                    return true;
                }
                if !media("audio") {
                    self.signal(chat.clone().into(), note("reject", &sid)).await;
                    self.emit.failed(say!(
                        "{} sesi olmayan bir arama başlattı, Turna bunu açamıyor.",
                        self.title(&id)
                    ));
                    return true;
                }
                let mut take = false;
                if let Some(call) = &self.calls.now {
                    let crossed = call.peer == *chat
                        && call.out
                        && matches!(call.stage, Stage::Calling | Stage::Ringing);
                    if crossed && call.sid < sid {
                        // İki taraf aynı anda aradı, küçük numaralı arama sürer. Ret, öbürünün
                        // arşivden cevapsız arama gibi okunmasını önler.
                        let mut refuse = note("reject", &sid);
                        let mut reason = Element::bare("reason", JINGLE);
                        reason.append_child(Element::bare("expired", JINGLE));
                        refuse.append_child(reason);
                        refuse.append_child(Element::bare("tie-break", ASK));
                        self.calls.done.insert(sid);
                        self.signal(chat.clone().into(), refuse).await;
                        return true;
                    }
                    if !crossed {
                        let mut busy = note("reject", &sid);
                        let mut reason = Element::bare("reason", JINGLE);
                        reason.append_child(Element::bare("busy", JINGLE));
                        busy.append_child(reason);
                        self.signal(chat.clone().into(), busy).await;
                        let now = chrono::Local::now();
                        let line = self.call_line(chat, &sid, false, miss(), now, true);
                        self.calls.done.insert(sid);
                        self.deliver(line);
                        return true;
                    }
                    let mut old = self.calls.now.take().unwrap();
                    Self::close_lens(&mut old);
                    self.calls.done.insert(old.sid);
                    system::call_off();
                    take = true;
                }
                let video = media("video");
                self.open_call(sid.clone(), chat.clone(), false, video)
                    .await;
                self.calls.now.as_mut().unwrap().full = Some(from.clone());
                if take {
                    self.pick_up().await;
                    return true;
                }
                system::ring(&id, &self.title(&id), video);
                if !cfg!(target_os = "android") {
                    system::call_on(&self.calls.now.as_ref().unwrap().mixer);
                }
                self.show_call();
                self.signal(from.clone(), note("ringing", &sid)).await;
            }
            _ if !known => {}
            _ if own => {
                // Başka bir cihazımızda yanıtlandı veya reddedildi.
                let call = self.calls.now.as_ref().unwrap();
                if call.stage == Stage::Incoming && ["accept", "proceed", "reject"].contains(&name)
                {
                    self.calls.now = None;
                    self.calls.done.insert(sid);
                    system::ring_off();
                    system::call_off();
                    self.emit.emit(Update::Call(None));
                }
            }
            _ if self.calls.now.as_ref().unwrap().peer != *chat => {}
            "ringing" => {
                let call = self.calls.now.as_mut().unwrap();
                if call.stage == Stage::Calling {
                    call.stage = Stage::Ringing;
                    call.mixer.tone(Tone::Waiting);
                    self.show_call();
                }
            }
            "proceed" => {
                let call = self.calls.now.as_mut().unwrap();
                if call.out && matches!(call.stage, Stage::Calling | Stage::Ringing) {
                    call.full = Some(from.clone());
                    call.stage = Stage::Linking;
                    call.mixer.tone(Tone::Silent);
                    call.work.push(Do::Offer);
                    self.check_later(&sid, Duration::from_secs(35), Check::Link);
                    self.drive();
                    self.show_call();
                }
            }
            "reject" if self.calls.now.as_ref().unwrap().out => {
                let busy = payload
                    .children()
                    .any(|r| r.name() == "reason" && r.children().any(|b| b.name() == "busy"));
                let who = self.title(&chat.to_string());
                let why = if busy {
                    say!("{} meşgul.", who)
                } else {
                    say!("{} aramayı reddetti.", who)
                };
                self.finish("Reddedilen sesli arama", Some(&why));
            }
            "retract" | "finish" => match self.calls.now.as_ref().unwrap().stage {
                Stage::Incoming => self.finish(MISS, None),
                Stage::Linking => self.finish("", None),
                // Kurulmuş görüşme kendi oturum iletisiyle biter.
                _ => {}
            },
            _ => {}
        }
        true
    }
    /// Karşı sunucu çaldırma iletisini geri çevirdi.
    pub(super) fn unreachable(&mut self, chat: &BareJid, id: &str) -> bool {
        let Some(sid) = id.strip_prefix("jm-propose-") else {
            return id.starts_with("jm-");
        };
        if self.current(sid).is_some_and(|c| c.peer == *chat && c.out) {
            let why = say!("{} aranamadı.", self.title(&chat.to_string()));
            self.finish("Yanıtlanmayan sesli arama", Some(&why));
        }
        true
    }
    pub(super) fn relays(&mut self, sid: String, payload: Option<Element>) {
        if let Some(call) = self.current(&sid)
            && call.servers.is_none()
        {
            call::trace(|| {
                let seen = payload.iter().flat_map(Element::children).map(|s| {
                    let has = |name| s.attr(name).is_some();
                    format!(
                        "{} {} ad:{} parola:{}",
                        s.attr("type").unwrap_or("?"),
                        s.attr("transport").unwrap_or("-"),
                        has("username"),
                        has("password")
                    )
                });
                let seen = seen.collect::<Vec<_>>();
                format!("sunucu yanıtı: {}, {seen:?}", payload.is_some())
            });
            let servers = relays(payload);
            call::trace(|| format!("kullanılan aktarıcı: {}", servers.len()));
            call.servers = Some(servers);
            self.drive();
        }
    }
    /// Sunucular belli olunca bağlantıyı başlatır, bekleyen işleri verir.
    fn drive(&mut self) {
        let inner = self.inner.clone();
        let Some(call) = self.calls.now.as_mut() else {
            return;
        };
        if call.media.is_none()
            && !call.work.is_empty()
            && let Some(servers) = call.servers.clone()
            && let Some(packets) = call.packets.take()
        {
            let sid = call.sid.clone();
            call.media = Some(call::start(
                servers,
                call.mixer.clone(),
                packets,
                call.lens.clone().zip(call.frames.take()),
                move |said| {
                    let _ = inner.send(Inner::Media(sid.clone(), said));
                },
            ));
        }
        if let Some(media) = &call.media {
            for job in call.work.drain(..) {
                let _ = media.send(job);
            }
        }
    }
    fn jingle(&self, action: &str, sid: &str) -> Element {
        let me = self.client.bound_jid().map(|j| j.to_string());
        let me = me.unwrap_or_default();
        let mut all = vec![("action", action), ("sid", sid)];
        match action {
            "session-initiate" => all.push(("initiator", &me)),
            "session-accept" => all.push(("responder", &me)),
            _ => {}
        }
        element("jingle", JINGLE, &all)
    }
    pub(super) async fn media(&mut self, sid: String, said: Said) {
        let Some(call) = self.current(&sid) else {
            return;
        };
        let Some(full) = call.full.clone() else {
            return;
        };
        match said {
            Said::Local(sdp) => {
                let Some(mut side) = Side::from_sdp(&sdp) else {
                    return self.broken("failed-application").await;
                };
                side.name = call.name.clone();
                if let (Some(video), Some(name)) = (&mut side.video, &call.film) {
                    video.name = name.clone();
                }
                let action = if call.out {
                    "session-initiate"
                } else {
                    "session-accept"
                };
                call.side = Some(side.clone());
                let mut jingle = self.jingle(action, &sid);
                for child in side.to_xml() {
                    jingle.append_child(child);
                }
                self.ask(Some(full), IqRequest::Set(jingle), Ask::Jingle(sid))
                    .await;
            }
            Said::Candidate(line) => {
                call::trace(|| format!("bizim adres: {}", call::kind(&line)));
                let Some(content) = call.side.as_ref().and_then(|s| s.found(&line)) else {
                    return;
                };
                let mut jingle = self.jingle("transport-info", &sid);
                jingle.append_child(content);
                self.ask(Some(full), IqRequest::Set(jingle), Ask::Ignore)
                    .await;
            }
            Said::Up => {
                call.stage = Stage::Live;
                if call.since.is_none() {
                    call.since = Some(Clock::now());
                    call.mixer.live();
                    system::call_mic();
                }
                self.show_call();
            }
            Said::Weak => {
                call.stage = Stage::Weak;
                self.show_call();
            }
            Said::Down => self.broken("connectivity-error").await,
        }
    }
    async fn broken(&mut self, reason: &str) {
        let up = self.calls.now.as_ref().is_some_and(|c| c.since.is_some());
        let why = if up {
            "Arama kesildi."
        } else {
            "Arama bağlantısı kurulamadı. Farklı ağlardaysanız sunucunun arama aktarıcısı (TURN) gerekebilir."
        };
        call::trace(|| format!("bitti: {reason}, kurulmuştu: {up}"));
        self.terminate(reason, Some(why)).await;
    }
    pub(super) async fn jingle_answer(&mut self, sid: String, failed: bool) {
        if failed && self.current(&sid).is_some_and(|c| c.since.is_none()) {
            self.broken("general-error").await;
        }
    }
    pub(super) async fn call_check(&mut self, sid: String, why: Check) {
        let Some(call) = self.current(&sid) else {
            return;
        };
        match (why, call.stage) {
            (Check::Servers, _) => self.relays(sid, None),
            (Check::Answer, Stage::Calling | Stage::Ringing) => {
                let peer = call.peer.clone();
                let why = say!("{} yanıt vermedi.", self.title(&peer.to_string()));
                self.finish("Yanıtlanmayan sesli arama", Some(&why));
                self.signal(peer.into(), note("retract", &sid)).await;
            }
            (Check::Answer, Stage::Incoming) => self.finish(MISS, None),
            (Check::Link, Stage::Linking) => self.broken("connectivity-error").await,
            _ => {}
        }
    }
    /// Karşı cihazın Jingle isteği. Yalnız yanıtladığımız veya aradığımız cihazdan kabul edilir.
    pub(super) async fn jingled(&mut self, from: Option<Jid>, id: String, jingle: Element) {
        let sid = jingle.attr("sid").unwrap_or_default().to_owned();
        let action = jingle.attr("action").unwrap_or_default();
        let ours = self
            .current(&sid)
            .is_some_and(|c| c.full.is_some() && c.full == from);
        if !ours {
            let mut error = StanzaError::new(
                ErrorType::Cancel,
                DefinedCondition::ItemNotFound,
                "en",
                "Unknown session",
            );
            let unknown = Element::bare("unknown-session", "urn:xmpp:jingle:errors:1");
            error.other = Some(unknown);
            let refuse = Iq::Error {
                from: None,
                to: from,
                id,
                error,
                payload: None,
            };
            self.send(refuse).await;
            return;
        }
        let fine = Iq::Result {
            from: None,
            to: from.clone(),
            id,
            payload: None,
        };
        self.send(fine).await;
        let mut plain = false;
        let call = self.calls.now.as_mut().unwrap();
        match action {
            "session-initiate" | "session-accept" => {
                let offer = action == "session-initiate";
                let due = call.stage == Stage::Linking && offer != call.out && !call.agreed;
                if !due {
                    return;
                }
                let Some(side) = Side::from_xml(&jingle) else {
                    return self.broken("failed-application").await;
                };
                if offer {
                    call.name = side.name.clone();
                    call.film = side.video.as_ref().map(|v| v.name.clone());
                }
                // İkinci bir teklif kabul edilmez.
                call.agreed = true;
                call.work.push(Do::Remote(side.to_sdp(), offer));
                // Karşı taraf görüntüyü almadı veya açamayacağımız türde gönderiyor.
                if side.video.is_none() && call.lens.is_some() {
                    Self::close_lens(call);
                    plain = true;
                }
            }
            "transport-info" => {}
            "session-terminate" => {
                call::trace(|| {
                    let reason = jingle.children().find(|r| r.name() == "reason");
                    let reason = reason.and_then(|r| r.children().next());
                    format!("karşı taraf bitirdi: {}", reason.map_or("?", |r| r.name()))
                });
                let up = call.since.is_some();
                let declined = jingle.children().any(|r| {
                    r.name() == "reason"
                        && r.children()
                            .any(|c| ["decline", "busy"].contains(&c.name()))
                });
                let why = match (up, declined) {
                    (true, _) => None,
                    (_, true) => Some("Karşı taraf aramayı reddetti."),
                    _ => Some("Karşı tarafla arama bağlantısı kurulamadı."),
                };
                return self.finish("", why);
            }
            // Görüntü ekleme isteği. Görüşme yalnız sesle sürer.
            "content-add" => {
                let mut refuse = self.jingle("content-reject", &sid);
                for content in jingle.children().filter(|c| c.is("content", JINGLE)) {
                    let names = ["creator", "name"];
                    let names = names.map(|n| (n, content.attr(n).unwrap_or_default()));
                    refuse.append_child(element("content", JINGLE, &names));
                }
                self.ask(from, IqRequest::Set(refuse), Ask::Ignore).await;
                return;
            }
            _ => return,
        }
        for line in jingle::candidates(&jingle) {
            if call.found > 40 {
                break;
            }
            call.found += 1;
            call::trace(|| format!("karşı adres: {}", call::kind(&line)));
            call.work.push(Do::Candidate(line));
        }
        if plain {
            self.emit
                .failed("Karşı taraf görüntülü aramayı desteklemiyor, sesle sürüyor.");
            self.show_call();
        }
        self.drive();
    }
}
#[derive(Clone, Copy)]
pub(super) enum Check {
    Servers,
    Answer,
    Link,
}

#[test]
fn reads_relays() {
    let xml = "<services xmlns='urn:xmpp:extdisco:2'>\
        <service type='stun' host='ornek.org' port='3478' transport='udp'/>\
        <service type='turn' host='2001:db8::1' port='3478' transport='udp' username='a' password='b'/>\
        <service type='turn' host='ornek.org' port='3478' transport='tcp' username='a' password='b'/>\
        <service type='turn' host='ornek.org' port='3478' transport='udp'/>\
        <service type='stun' host='ornek.org?x' port='3478'/></services>";
    let all = relays(Some(xml.parse().unwrap()));
    let urls = all.iter().map(|s| s.urls[0].as_str()).collect::<Vec<_>>();
    assert_eq!(
        urls,
        [
            "stun:ornek.org:3478",
            "turn:[2001:db8::1]:3478?transport=udp"
        ]
    );
}
