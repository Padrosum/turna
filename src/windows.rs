//! Windows bildirimi, görsel seçimi, ses ve tek kopya çalışma.
use crate::words::tr;
use crate::{
    call::{Mixer, Rate},
    lens::{Frame, HIGH, Lens, PACE, Plane, WIDE},
    net::Sound,
    shared::{Signal, read, save_in, signal},
    voice::Audio,
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, BitmapSize, SoftwareBitmap},
    Media::{
        Capture::{
            Frames::{MediaFrameReaderStartStatus, MediaFrameSourceKind},
            MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
            StreamingCaptureMode,
        },
        Core::MediaSource,
        MediaProperties::{AudioEncodingQuality, MediaEncodingProfile, MediaEncodingSubtypes},
        Playback::MediaPlayer,
        Transcoding::MediaTranscoder,
    },
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager},
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::{
            Com::CoTaskMemFree,
            Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
        UI::{
            Shell::{
                FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
                SetCurrentProcessExplicitAppUserModelID, ShellExecuteW,
            },
            WindowsAndMessaging::{AllowSetForegroundWindow, SW_SHOWNORMAL},
        },
    },
    core::{HSTRING, Interface, Result, w},
};

const ID: &str = "dev.padros.turna";

/// Ekranda duran bildirimler. Tıklama haberi için nesnenin yaşaması gerekir.
static TOASTS: Mutex<VecDeque<(String, ToastNotification)>> = Mutex::new(VecDeque::new());

/// Cihazın dili, ör. "tr-TR".
pub fn language() -> String {
    sys_locale::get_locale().unwrap_or_default()
}
pub fn notify(chat: &str, title: &str, body: &str, _group: bool) {
    if cfg!(any(test, feature = "preview")) {
        return;
    }
    let (chat, title, body) = (chat.to_owned(), title.to_owned(), body.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = toast(chat, &title, &body) {
            eprintln!("Turna: bildirim gösterilemedi: {e}");
        }
    });
}
fn toast(chat: String, title: &str, body: &str) -> Result<()> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(toast_xml(title, body)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    let open = chat.clone();
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        signal(Signal::Open(open.clone()));
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?.Show(&toast)?;
    let mut all = TOASTS.lock().unwrap();
    all.push_back((chat, toast));
    if all.len() > 50 {
        all.pop_front();
    }
    Ok(())
}
/// Gelen metin etiket olarak okunmasın, XML'in kabul etmediği harfler de atılır.
fn plain(text: &str) -> String {
    let text = text.chars().take(1000);
    let text = text.filter(|c| !c.is_control() || *c == '\n');
    text.filter(|c| !matches!(c, '\u{fffe}' | '\u{ffff}'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn toast_xml(title: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        plain(title),
        plain(body)
    )
}
/// Gelen arama. Windows bu türü yanıtlanana kadar ekranda tutar ve zil çalar.
fn ring_xml(title: &str, video: bool) -> String {
    format!(
        "<toast scenario=\"incomingCall\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><actions><action content=\"{}\" arguments=\"answer\"/><action content=\"{}\" arguments=\"reject\"/></actions><audio src=\"ms-winsoundevent:Notification.Looping.Call\" loop=\"true\"/></toast>",
        plain(title),
        if video {
            tr("Görüntülü arıyor")
        } else {
            tr("Seni arıyor")
        },
        plain(tr("Aramayı yanıtla")),
        plain(tr("Reddet"))
    )
}
/// Süren zilin numarası ve bildirimi. Numara, geç görünen eski bildirimi ayırır.
static RING: Mutex<(u32, Option<ToastNotification>)> = Mutex::new((0, None));
#[cfg_attr(test, allow(dead_code))]
pub fn ring(chat: &str, title: &str, video: bool) {
    ring_off();
    if cfg!(feature = "preview") {
        return;
    }
    let run = RING.lock().unwrap().0;
    let (chat, title) = (chat.to_owned(), title.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = ring_toast(run, chat, &title, video) {
            eprintln!("Turna: arama bildirimi gösterilemedi: {e}");
        }
    });
}
fn ring_toast(run: u32, chat: String, title: &str, video: bool) -> Result<()> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(ring_xml(title, video)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<windows::core::IInspectable>| {
            let args = args.ok()?.cast::<ToastActivatedEventArgs>()?.Arguments()?;
            match args.to_string().as_str() {
                "answer" => signal(Signal::PickUp(chat.clone())),
                "reject" => crate::shared::hang_up(),
                _ => signal(Signal::Open(chat.clone())),
            }
            Ok(())
        },
    ))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?;
    let mut ring = RING.lock().unwrap();
    // Bildirim hazırlanırken arama bitmiş olabilir.
    if ring.0 == run {
        notifier.Show(&toast)?;
        ring.1 = Some(toast);
    }
    Ok(())
}
#[cfg_attr(test, allow(dead_code))]
pub fn ring_off() {
    let mut ring = RING.lock().unwrap();
    ring.0 += 1;
    let Some(toast) = ring.1.take() else { return };
    std::thread::spawn(move || {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID));
        if let Ok(notifier) = notifier {
            let _ = notifier.Hide(&toast);
        }
    });
}
/// Windows masaüstü uygulamasına ayrıca izin sormaz, kapalıysa mikrofon açılmaz.
pub fn allow_mic(_: &crate::update::Platform, _camera: bool) {
    signal(Signal::Mic(true));
}
/// Süren aramanın sesi ve açık ses aygıtlarını kapatan kanallar.
struct Line {
    mixer: Arc<Mixer>,
    open: Vec<mpsc::Sender<bool>>,
}
impl Drop for Line {
    fn drop(&mut self) {
        for device in &self.open {
            let _ = device.send(false);
        }
    }
}
static LINE: Mutex<Option<Line>> = Mutex::new(None);
type Opened = std::result::Result<cpal::Stream, cpal::Error>;
/// Aygıtı kendi iş parçacığında açık tutar. Kulaklık takılıp çıkarılınca yeniden açar.
fn device(
    open: impl Fn(mpsc::Sender<bool>) -> Opened + Send + 'static,
    broken: &'static str,
) -> mpsc::Sender<bool> {
    let (tx, again) = mpsc::channel();
    let events = tx.clone();
    std::thread::spawn(move || {
        for _ in 0..20 {
            let stream = match open(events.clone()) {
                Ok(stream) => stream,
                Err(e) => {
                    eprintln!("Turna: arama sesi açılamadı: {e}");
                    return signal(Signal::CallSound(broken));
                }
            };
            if !again.recv().unwrap_or(false) {
                return;
            }
            drop(stream);
            std::thread::sleep(Duration::from_millis(300));
            // Aynı kopma birden çok kez haber verilebilir, kapatma ise kaçmamalı.
            if again.try_iter().any(|again| !again) {
                return;
            }
        }
        signal(Signal::CallSound(broken));
    });
    tx
}
/// Yalnız aygıtın gittiğini bildiren hatalar yeniden açtırır.
fn lost(again: mpsc::Sender<bool>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |e| {
        if matches!(
            e.kind(),
            cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated
        ) {
            let _ = again.send(true);
        }
    }
}
fn speaker(mixer: &Arc<Mixer>, again: mpsc::Sender<bool>) -> Opened {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host().default_output_device();
    let device = device.ok_or(cpal::ErrorKind::DeviceNotAvailable)?;
    let config = device.default_output_config()?.config();
    let mut rate = Rate::new(48_000, config.sample_rate);
    let (mut pcm, mut at, mut head) = ([0i16; 480], 480, 0.);
    let (mixer, channels) = (mixer.clone(), config.channels as usize);
    let fill = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
        for frame in out.chunks_mut(channels) {
            let next = || {
                if at == pcm.len() {
                    mixer.speak(&mut pcm);
                    at = 0;
                }
                at += 1;
                Some(pcm[at - 1] as f32 / 32768.)
            };
            frame.fill(rate.next(next, &mut head).unwrap_or_default());
        }
    };
    let stream = device.build_output_stream(config, fill, lost(again), None)?;
    stream.play()?;
    Ok(stream)
}
fn microphone(mixer: &Arc<Mixer>, again: mpsc::Sender<bool>) -> Opened {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host().default_input_device();
    let device = device.ok_or(cpal::ErrorKind::DeviceNotAvailable)?;
    let config = device.default_input_config()?.config();
    let mut rate = Rate::new(config.sample_rate, 48_000);
    let (mixer, channels, mut head) = (mixer.clone(), config.channels as usize, 0.);
    let take = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        let mut frames = data.chunks_exact(channels);
        let mut next = || {
            let frame = frames.next()?;
            Some(frame.iter().sum::<f32>() / channels as f32)
        };
        let mut pcm = Vec::with_capacity(960);
        while let Some(s) = rate.next(&mut next, &mut head) {
            pcm.push((s * 32767.).clamp(-32768., 32767.) as i16);
        }
        mixer.heard(&pcm);
    };
    let stream = device.build_input_stream(config, take, lost(again), None)?;
    stream.play()?;
    Ok(stream)
}
/// Hoparlörü açar. Aynı arama için yeniden çağrılırsa bir şey yapmaz.
#[cfg_attr(test, allow(dead_code))]
pub fn call_on(mixer: &Arc<Mixer>) {
    let mut line = LINE.lock().unwrap();
    if line.as_ref().is_some_and(|l| Arc::ptr_eq(&l.mixer, mixer)) {
        return;
    }
    let ours = mixer.clone();
    let open = device(
        move |again| speaker(&ours, again),
        "Hoparlör açılamadı. Windows ses ayarlarını kontrol et.",
    );
    *line = Some(Line {
        mixer: mixer.clone(),
        open: vec![open],
    });
}
#[cfg_attr(test, allow(dead_code))]
pub fn call_mic() {
    let mut line = LINE.lock().unwrap();
    let Some(line) = &mut *line else { return };
    let ours = line.mixer.clone();
    line.open.push(device(
        move |again| microphone(&ours, again),
        "Mikrofon açılamadı. Windows ses ve gizlilik ayarlarını kontrol et.",
    ));
}
#[cfg_attr(test, allow(dead_code))]
pub fn call_off() {
    let line = LINE.lock().unwrap().take();
    drop(line);
}
/// Açık kameranın numarası. Değişince önceki kamera kapanır.
static FILM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg_attr(test, allow(dead_code))]
pub fn film(lens: &Arc<Lens>, _front: bool) {
    use std::sync::atomic::Ordering::SeqCst;
    let run = FILM.fetch_add(1, SeqCst) + 1;
    let weak = Arc::downgrade(lens);
    std::thread::spawn(move || {
        let lens = || {
            let lens = weak.upgrade()?;
            (lens.on() && FILM.load(SeqCst) == run).then_some(lens)
        };
        let result = shoot(&lens);
        if let (Err(e), Some(lens)) = (result, lens()) {
            eprintln!("Turna: kamera: {e}");
            lens.turn_on(false);
            signal(Signal::CallSound(
                "Kamera açılamadı. Windows gizlilik ayarlarını kontrol et.",
            ));
        }
    });
}
#[cfg_attr(test, allow(dead_code))]
pub fn film_off() {
    FILM.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}
/// `lens` boş dönene kadar varsayılan kameranın karelerini verir.
fn shoot(lens: &dyn Fn() -> Option<Arc<Lens>>) -> Result<()> {
    let capture = MediaCapture::new()?;
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    capture.InitializeWithSettingsAsync(&settings)?.join()?;
    let mut source = None;
    for pair in capture.FrameSources()? {
        let it = pair.Value()?;
        // Kızılötesi ve derinlik kameraları atlanır.
        if source.is_none() && it.Info()?.SourceKind()? == MediaFrameSourceKind::Color {
            source = Some(it);
        }
    }
    let source = source.ok_or_else(windows::core::Error::empty)?;
    let size = BitmapSize {
        Width: WIDE as u32,
        Height: HIGH as u32,
    };
    let kind = MediaEncodingSubtypes::Nv12()?;
    let reader = capture
        .CreateFrameReaderWithSubtypeAndSizeAsync(&source, &kind, size)?
        .join()?;
    if reader.StartAsync()?.join()? != MediaFrameReaderStartStatus::Success {
        return Err(windows::core::Error::empty());
    }
    let (mut idle, pace) = (0, 1000 / PACE as u64);
    let mut result = Ok(());
    while let Some(lens) = lens() {
        // Yeni kare yoksa boş döner.
        let bitmap = reader
            .TryAcquireLatestFrame()
            .and_then(|f| f.VideoMediaFrame()?.SoftwareBitmap());
        match bitmap {
            Ok(bitmap) => {
                idle = 0;
                if let Some(frame) = frame(&bitmap)? {
                    lens.filmed(&frame);
                }
            }
            Err(e) if idle as u64 * pace > 6000 => {
                result = Err(e);
                break;
            }
            Err(_) => idle += 1,
        }
        drop(lens);
        std::thread::sleep(Duration::from_millis(pace));
    }
    reader.StopAsync()?.join()?;
    capture.Close()?;
    result
}
fn frame(bitmap: &SoftwareBitmap) -> Result<Option<Frame>> {
    let bitmap = if bitmap.BitmapPixelFormat()? == BitmapPixelFormat::Nv12 {
        bitmap.clone()
    } else {
        SoftwareBitmap::Convert(bitmap, BitmapPixelFormat::Nv12)?
    };
    let buffer = bitmap.LockBuffer(BitmapBufferAccessMode::Read)?;
    let (light, color) = (
        buffer.GetPlaneDescription(0)?,
        buffer.GetPlaneDescription(1)?,
    );
    let place = buffer.CreateReference()?;
    let (mut from, mut size) = (std::ptr::null_mut(), 0);
    let access = place.cast::<windows::Win32::System::WinRT::IMemoryBufferByteAccess>()?;
    unsafe { access.GetBuffer(&mut from, &mut size)? };
    if from.is_null() {
        return Ok(None);
    }
    // Kilit açık kaldıkça bellek yerinde durur.
    let data = unsafe { std::slice::from_raw_parts(from, size as usize) };
    let plane = |from: usize, row: i32, step| Some(Plane(data.get(from..)?, row as usize, step));
    let (y, uv) = (light.StartIndex as usize, color.StartIndex as usize);
    let out = (|| {
        let all = [
            plane(y, light.Stride, 1)?,
            plane(uv, color.Stride, 2)?,
            plane(uv + 1, color.Stride, 2)?,
        ];
        Frame::from_planes(light.Width as usize, light.Height as usize, all, 0)
    })();
    place.Close()?;
    buffer.Close()?;
    Ok(out)
}
/// Okunan sohbetin bildirimleri ekrandan kalkar.
pub fn clear(chat: &str) {
    let mut gone = vec![];
    TOASTS.lock().unwrap().retain(|(c, toast)| {
        if c == chat {
            gone.push(toast.clone());
        }
        c != chat
    });
    if gone.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID));
        if let Ok(notifier) = notifier {
            for toast in gone {
                let _ = notifier.Hide(&toast);
            }
        }
    });
}
pub fn closed() {}

fn shell(target: &str) -> bool {
    let target = HSTRING::from(target);
    let done = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
    done.0 as usize > 32
}
/// Yalnız web adresi açılır. Başka her şey Windows'ta program çalıştırabilir.
pub fn browse(_: &crate::update::Platform, url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && shell(url)
}
pub fn open_file(_: &crate::update::Platform, place: &str, _mime: &str) -> bool {
    shell(place)
}
/// İndirilenler klasörüne yazar. Aynı adlı dosyanın üzerine yazmaz.
pub fn save(_: &crate::update::Platform, name: &str, data: &[u8]) -> Option<String> {
    let dir = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let dir = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as _));
        PathBuf::from(dir?)
    };
    let place = save_in(&dir, &allowed(name), data)?;
    // Windows, internetten gelen dosyayı açarken uyarabilsin.
    let _ = std::fs::write(
        format!("{place}:Zone.Identifier"),
        "[ZoneTransfer]\r\nZoneId=3\r\n",
    );
    Some(place)
}
/// Windows'un dosya adı kabul etmediği harf ve adları değiştirir.
fn allowed(name: &str) -> String {
    let name = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    let name = name.trim_end_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_uppercase();
    let port = ["COM", "LPT"].iter().any(|p| {
        let rest = stem.strip_prefix(p);
        rest.is_some_and(|r| r.chars().count() == 1 && !r.chars().all(char::is_alphabetic))
    });
    if name.is_empty() || port || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) {
        format!("_{name}")
    } else {
        name.into()
    }
}
pub fn pick(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let picked = rfd::FileDialog::new()
            .set_title(tr("Fotoğraf seç"))
            .add_filter(tr("Görseller"), &["jpg", "jpeg", "png", "webp", "gif"])
            .pick_file();
        if let Some(path) = picked {
            signal(Signal::Photo(
                read(&path).ok_or("Fotoğraf okunamadı. En çok 64 MB'lık bir görsel seç."),
            ));
        }
    });
}
pub fn pick_file(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let title = tr("Dosya veya video seç");
        if let Some(path) = rfd::FileDialog::new().set_title(title).pick_file() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            let file = std::fs::File::open(&path).ok();
            let result = crate::read_file(name.unwrap_or_default(), file);
            signal(Signal::File(result));
        }
    });
}

/// Turna zaten açıksa onu öne getirir ve `true` döner.
pub fn already_running() -> bool {
    identify();
    let quit = std::env::args().any(|a| a == "--quit");
    unsafe {
        let Ok(open) = CreateEventW(None, false, false, w!("Local\\dev.padros.turna.open")) else {
            return false;
        };
        let first = GetLastError() != ERROR_ALREADY_EXISTS;
        let Ok(end) = CreateEventW(None, false, false, w!("Local\\dev.padros.turna.quit")) else {
            return false;
        };
        if !first {
            // Açık olan kopya penceresini öne getirebilsin.
            let _ = AllowSetForegroundWindow(u32::MAX);
            let _ = SetEvent(if quit { end } else { open });
            return true;
        }
        if quit {
            return true;
        }
        let events = [open.0 as usize, end.0 as usize];
        std::thread::spawn(move || {
            let events = events.map(|e| HANDLE(e as _));
            loop {
                let woken = WaitForMultipleObjects(&events, false, INFINITE).0;
                if woken == WAIT_OBJECT_0.0 {
                    signal(Signal::Open(String::new()));
                } else {
                    if woken == WAIT_OBJECT_0.0 + 1 {
                        signal(Signal::Quit);
                    }
                    return;
                }
            }
        });
    }
    false
}
/// Bildirimlerin Turna adıyla görünmesi için uygulama kimliği. Kurulmadan çalıştırılsa da geçerlidir.
fn identify() {
    let id = HSTRING::from(ID);
    let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{ID}"));
    let name = "Turna\0".encode_utf16().collect::<Vec<_>>();
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&id);
        let size = (name.len() * 2) as u32;
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            w!("DisplayName"),
            REG_SZ.0,
            Some(name.as_ptr() as _),
            size,
        );
    }
}

fn audio(audio: Audio) {
    signal(Signal::Audio(audio));
}
/// Süren kaydı bitirir. Değer, kaydın saklanıp saklanmayacağıdır.
static RECORDER: Mutex<Option<mpsc::Sender<bool>>> = Mutex::new(None);
static PLAYER: Mutex<Option<(u32, MediaPlayer)>> = Mutex::new(None);
const LONGEST: Duration = Duration::from_secs(610);

pub fn record(_: &crate::update::Platform) {
    let (stop, stopped) = mpsc::channel();
    *RECORDER.lock().unwrap() = Some(stop);
    std::thread::spawn(move || match take(stopped) {
        Ok(Some(data)) => audio(Audio::Taken(data)),
        Ok(None) => {}
        Err(e) => {
            eprintln!("Turna: ses kaydedilemedi: {e}");
            audio(Audio::Failed(
                "Mikrofon açılamadı. Windows ses ve gizlilik ayarlarını kontrol et.",
            ));
        }
    });
}
/// Ses diske yazılmadan bellekte AAC olarak kaydedilir.
fn take(stopped: mpsc::Receiver<bool>) -> Result<Option<Vec<u8>>> {
    let capture = MediaCapture::new()?;
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Audio)?;
    capture.InitializeWithSettingsAsync(&settings)?.join()?;
    let stream = InMemoryRandomAccessStream::new()?;
    let profile = MediaEncodingProfile::CreateM4a(AudioEncodingQuality::Low)?;
    capture
        .StartRecordToStreamAsync(&profile, &stream)?
        .join()?;
    let keep = match stopped.try_recv() {
        Ok(keep) => keep,
        Err(_) => {
            audio(Audio::Started);
            stopped
                .recv_timeout(LONGEST)
                .map_or_else(|e| e == mpsc::RecvTimeoutError::Timeout, |keep| keep)
        }
    };
    capture.StopRecordAsync()?.join()?;
    capture.Close()?;
    if !keep {
        return Ok(None);
    }
    bytes(&repack(&stream, &profile)?).map(Some)
}
/// Canlı kaydın başlığında süre sıfır yazar. Yeniden paketlenince her uygulama
/// süresini görür.
fn repack(
    stream: &InMemoryRandomAccessStream,
    profile: &MediaEncodingProfile,
) -> Result<InMemoryRandomAccessStream> {
    stream.Seek(0)?;
    let whole = InMemoryRandomAccessStream::new()?;
    let ready = MediaTranscoder::new()?
        .PrepareStreamTranscodeAsync(stream, &whole, profile)?
        .join()?;
    ready.TranscodeAsync()?.join()?;
    Ok(whole)
}
fn bytes(stream: &InMemoryRandomAccessStream) -> Result<Vec<u8>> {
    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut data = vec![0; size as usize];
    reader.ReadBytes(&mut data)?;
    Ok(data)
}
pub fn record_stop(_: &crate::update::Platform, keep: bool) {
    if let Some(stop) = RECORDER.lock().unwrap().take() {
        let _ = stop.send(keep);
    }
}
/// Dosyanın kendi başlığından bilinen ses türü.
fn kind(data: &[u8]) -> Option<&'static str> {
    Some(match data {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "audio/mp4",
        [b'O', b'g', b'g', b'S', ..] => "audio/ogg",
        [b'R', b'I', b'F', b'F', ..] => "audio/wav",
        [b'#', b'!', b'A', b'M', b'R', ..] => "audio/amr",
        [b'I', b'D', b'3', ..] => "audio/mpeg",
        [0xff, b, ..] if b & 0xf6 == 0xf0 => "audio/aac",
        [0xff, b, ..] if b & 0xe0 == 0xe0 => "audio/mpeg",
        _ => return None,
    })
}
enum Heard {
    Opened,
    Ended,
    Failed,
}
pub fn play(app: &crate::update::Platform, run: u32, data: Sound, from: i64) {
    play_stop(app);
    let Some(kind) = kind(&data) else {
        let text = "Bu ses dosyası desteklenmiyor.";
        return audio(Audio::Ended(run, Err(text)));
    };
    let (tx, heard) = mpsc::channel();
    let player = match start(&data, kind, tx) {
        Ok(player) => player,
        Err(e) => {
            eprintln!("Turna: ses açılamadı: {e}");
            return audio(Audio::Ended(run, Err("Ses açılamadı.")));
        }
    };
    *PLAYER.lock().unwrap() = Some((run, player.clone()));
    std::thread::spawn(move || {
        let ours = || matches!(&*PLAYER.lock().unwrap(), Some((r, _)) if *r == run);
        loop {
            let event = heard.recv_timeout(Duration::from_millis(50));
            // Durduruldu veya yerini başka bir ses aldı.
            if !ours() {
                return;
            }
            let result = match event {
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Ok(Heard::Opened) => {
                    let session = player.PlaybackSession();
                    let length = session.as_ref().ok().and_then(|s| s.NaturalDuration().ok());
                    let length = length.map_or(0, |d| d.Duration / 10_000);
                    let length = crate::voice::length(&data).unwrap_or(length);
                    if let (Ok(session), true) = (session, from > 0) {
                        let _ = session.SetPosition(TimeSpan {
                            Duration: from * 10_000,
                        });
                    }
                    let _ = player.Play();
                    audio(Audio::Playing(run, length));
                    continue;
                }
                Ok(Heard::Ended) => Ok(()),
                Ok(Heard::Failed) | Err(_) => Err("Ses çalınamadı."),
            };
            play_stop(&());
            return audio(Audio::Ended(run, result));
        }
    });
}
fn start(data: &[u8], kind: &str, tx: mpsc::Sender<Heard>) -> Result<MediaPlayer> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(data)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let player = MediaPlayer::new()?;
    // Sesli mesaj, klavyedeki müzik tuşlarını üstlenmez.
    player.CommandManager()?.SetIsEnabled(false)?;
    let ended = tx.clone();
    let failed = tx.clone();
    player.MediaOpened(&TypedEventHandler::new(move |_, _| {
        let _ = tx.send(Heard::Opened);
        Ok(())
    }))?;
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        let _ = ended.send(Heard::Ended);
        Ok(())
    }))?;
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        let _ = failed.send(Heard::Failed);
        Ok(())
    }))?;
    let source = MediaSource::CreateFromStream(&stream, &HSTRING::from(kind))?;
    player.SetSource(&source)?;
    Ok(player)
}
pub fn play_stop(_: &crate::update::Platform) {
    let player = PLAYER.lock().unwrap().take();
    if let Some((_, player)) = player {
        let _ = player.Pause();
        let _ = player.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::signals;
    use std::time::Instant;
    fn next() -> Audio {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            for signal in signals() {
                if let Signal::Audio(audio) = signal {
                    return audio;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("ses katmanı yanıt vermedi");
    }
    #[test]
    fn safe_names() {
        assert_eq!(allowed("gezi.pdf"), "gezi.pdf");
        assert_eq!(allowed("a:b?.txt. "), "a_b_.txt");
        assert_eq!(allowed("con.txt"), "_con.txt");
        assert_eq!(allowed("COM1"), "_COM1");
        assert_eq!(allowed("coma.txt"), "coma.txt");
        assert_eq!(allowed(""), "_");
    }
    #[test]
    fn only_web_links() {
        assert!(!browse(&(), "file:///C:/Windows/System32/calc.exe"));
        assert!(!browse(&(), "calc.exe"));
    }
    /// Kameranın vereceği türden bir bellek, kamera açılmadan okunur.
    #[test]
    fn reads_camera_memory() {
        use windows::{Graphics::Imaging::BitmapAlphaMode, Storage::Streams::DataWriter};
        let (wide, high) = (64, 48);
        let writer = DataWriter::new().unwrap();
        let mut data = vec![100u8; wide * high];
        data[0] = 200;
        data.extend([40, 220].repeat(wide * high / 4));
        writer.WriteBytes(&data).unwrap();
        let buffer = writer.DetachBuffer().unwrap();
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buffer,
            BitmapPixelFormat::Nv12,
            wide as i32,
            high as i32,
            BitmapAlphaMode::Ignore,
        )
        .unwrap();
        let frame = frame(&bitmap).unwrap().unwrap();
        assert_eq!((frame.wide, frame.high), (wide, high));
        let (light, color) = frame.data.split_at(wide * high);
        assert_eq!((light[0], light[1]), (200, 100));
        assert_eq!((color[0], color[color.len() - 1]), (40, 220));
    }
    #[test]
    fn toasts_escape() {
        let xml = XmlDocument::new().unwrap();
        let text = toast_xml("Ada <b>", "a & b \u{1} \"ü\" </text>");
        xml.LoadXml(&HSTRING::from(text)).unwrap();
        let shown = xml.DocumentElement().unwrap().InnerText().unwrap();
        assert!(shown.to_string().contains("a & b  \"ü\" </text>"));
        xml.LoadXml(&HSTRING::from(ring_xml("Ada <b> & \"c\"", true)))
            .unwrap();
        let actions = xml.GetElementsByTagName(&HSTRING::from("action")).unwrap();
        assert_eq!(actions.Length().unwrap(), 2);
    }
    #[test]
    #[ignore = "Ses aygıtı gerektirir"]
    fn records_and_plays() {
        record(&());
        assert!(matches!(next(), Audio::Started));
        std::thread::sleep(Duration::from_secs(3));
        record_stop(&(), true);
        let Audio::Taken(data) = next() else { panic!() };
        let length = crate::voice::length(&data).unwrap();
        println!("süre: {length} ms, {} bayt", data.len());
        assert!((2000..4500).contains(&length));
        let data = Sound::new(data);
        play(&(), 1, data.clone(), 0);
        assert!(matches!(next(), Audio::Playing(1, l) if l == length));
        let start = Instant::now();
        assert!(matches!(next(), Audio::Ended(1, Ok(()))));
        println!("çalma: {:?}", start.elapsed());
        play(&(), 2, data.clone(), 2000);
        assert!(matches!(next(), Audio::Playing(2, _)));
        let start = Instant::now();
        assert!(matches!(next(), Audio::Ended(2, Ok(()))));
        assert!(start.elapsed() < Duration::from_millis(2800));
        play(&(), 3, data, 0);
        assert!(matches!(next(), Audio::Playing(3, _)));
        play_stop(&());
        record(&());
        assert!(matches!(next(), Audio::Started));
        record_stop(&(), false);
        std::thread::sleep(Duration::from_millis(900));
        assert!(signals().is_empty());
        play(&(), 4, Sound::new(b"bozuk".to_vec()), 0);
        assert!(matches!(next(), Audio::Ended(4, Err(_))));
    }
}
