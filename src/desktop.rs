//! Linux bildirimi, görsel seçimi, ses ve tek kopya çalışma.
use crate::words::tr;
use crate::{
    call::Mixer,
    lens::{Frame, HIGH, Lens, PACE, Plane, WIDE},
    net::Sound,
    shared::{Signal, read, save_in, signal},
    voice::Audio,
};
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Cihazın dili, ör. "tr-TR".
pub fn language() -> String {
    sys_locale::get_locale().unwrap_or_default()
}
pub fn notify(chat: &str, title: &str, body: &str, _group: bool) {
    if cfg!(any(test, feature = "preview")) {
        return;
    }
    // Bildirim gövdesi biçim etiketi kabul edebilir, gelen metin kaçırılır.
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut cmd = Command::new("timeout");
    cmd.args(["120", "notify-send", "--app-name=Turna", "--icon=turna"])
        .args(["--category=im.received"])
        .arg(format!("--action=default={}", tr("Aç")))
        .args(["--hint=string:desktop-entry:dev.padros.turna", "--"])
        .args([title, &body]);
    let chat = chat.to_owned();
    std::thread::spawn(move || match cmd.stderr(Stdio::null()).output() {
        Ok(out) if out.stdout.starts_with(b"default") => signal(Signal::Open(chat)),
        Ok(_) => {}
        Err(e) => eprintln!("Turna: bildirim gösterilemedi: {e}"),
    });
}
pub fn clear(_chat: &str) {}
pub fn closed() {}

pub fn browse(_: &crate::update::Platform, url: &str) -> bool {
    let child = std::process::Command::new("xdg-open").arg(url).spawn();
    child
        .map(|mut c| std::thread::spawn(move || c.wait()))
        .is_ok()
}
pub fn open_file(app: &crate::update::Platform, place: &str, _mime: &str) -> bool {
    browse(app, place)
}
/// İndirilenler klasörüne yazar. Aynı adlı dosyanın üzerine yazmaz.
pub fn save(_: &crate::update::Platform, name: &str, data: &[u8]) -> Option<String> {
    let dir = Command::new("xdg-user-dir").arg("DOWNLOAD").output().ok();
    let dir = dir.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let dir = dir.filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = dir.or_else(|| Some(std::env::home_dir()?.join("Downloads")))?;
    save_in(&dir, name, data)
}
pub fn pick(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let filter =
            tr("Görseller").to_owned() + " | *.jpg *.jpeg *.png *.webp *.gif *.JPG *.JPEG *.PNG";
        let filter = format!("--file-filter={filter}");
        let kinds = "image/jpeg image/png image/webp";
        let result = match choose(tr("Fotoğraf seç"), &[&filter], &[kinds]) {
            Ok(Some(path)) => {
                read(path.as_ref()).ok_or("Fotoğraf okunamadı. En çok 64 MB'lık bir görsel seç.")
            }
            Ok(None) => return,
            Err(message) => Err(message),
        };
        signal(Signal::Photo(result));
    });
}
pub fn pick_file(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let result = match choose(tr("Dosya veya video seç"), &[], &[]) {
            Ok(Some(path)) => {
                let name = std::path::Path::new(&path).file_name();
                let name = name.map(|n| n.to_string_lossy().into_owned());
                crate::read_file(name.unwrap_or_default(), std::fs::File::open(&path).ok())
            }
            Ok(None) => return,
            Err(message) => Err(message),
        };
        signal(Signal::File(result));
    });
}
/// Seçilen dosyanın yolu. Vazgeçildiyse `None`.
fn choose(title: &str, zenity: &[&str], kdialog: &[&str]) -> Result<Option<String>, &'static str> {
    let out = Command::new("zenity")
        .args(["--file-selection", &format!("--title={title}")])
        .args(zenity)
        .stderr(Stdio::null())
        .output()
        .or_else(|_| {
            Command::new("kdialog")
                .args(["--getopenfilename", "."])
                .args(kdialog)
                .stderr(Stdio::null())
                .output()
        })
        .map_err(|_| "Dosya seçmek için zenity veya kdialog kur.")?;
    let path = String::from_utf8_lossy(&out.stdout);
    let path = path.trim_end_matches('\n');
    Ok((out.status.success() && !path.is_empty()).then(|| path.to_owned()))
}
/// Turna zaten açıksa onu öne getirir ve `true` döner.
pub fn already_running() -> bool {
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return false;
    };
    let path = PathBuf::from(dir).join("turna.sock");
    let quit = std::env::args().any(|a| a == "--quit");
    if let Ok(mut stream) = UnixStream::connect(&path) {
        let _ = stream.write_all(if quit { b"q" } else { b"o" });
        return true;
    }
    if quit {
        return true;
    }
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(listener) => {
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut byte = [0];
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
                    match (&stream).read(&mut byte) {
                        Ok(1) if byte == *b"q" => signal(Signal::Quit),
                        Ok(1) => signal(Signal::Open(String::new())),
                        _ => {}
                    }
                }
            });
        }
        Err(e) => eprintln!("Turna: tek kopya denetimi kurulamadı: {e}"),
    }
    false
}

const PACAT: &str = "Arama sesi için pulseaudio-utils (Arch'ta libpulse) kur.";
/// Süren aramanın sesi ve çalışan ses araçları.
struct Line {
    mixer: Arc<Mixer>,
    tools: Arc<Mutex<Vec<Child>>>,
}
impl Drop for Line {
    fn drop(&mut self) {
        for mut tool in self.tools.lock().unwrap().drain(..) {
            let _ = tool.kill();
            let _ = tool.wait();
        }
    }
}
static LINE: Mutex<Option<Line>> = Mutex::new(None);
fn pacat(mode: &str) -> Command {
    let mut cmd = Command::new("pacat");
    cmd.args([mode, "--raw", "--format=s16le", "--rate=48000"])
        .args(["--channels=1", "--latency-msec=30", "--client-name=Turna"])
        .arg(format!("--stream-name={}", tr("Sesli arama")))
        .arg("--property=media.role=phone")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}
/// Hoparlörü açar. Aynı arama için yeniden çağrılırsa bir şey yapmaz.
pub fn call_on(mixer: &Arc<Mixer>) {
    let mut line = LINE.lock().unwrap();
    if line.as_ref().is_some_and(|l| Arc::ptr_eq(&l.mixer, mixer)) {
        return;
    }
    let Ok(mut child) = pacat("--playback").stdin(Stdio::piped()).spawn() else {
        return signal(Signal::CallSound(PACAT));
    };
    let mut pipe = child.stdin.take().unwrap();
    // Boruda biriken ses gecikme olur. Varsayılan 64 KB, yarım saniyeden uzundur.
    use std::os::fd::AsRawFd;
    unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETPIPE_SZ, 4096) };
    let source = mixer.clone();
    std::thread::spawn(move || {
        let mut pcm = [0i16; 480];
        loop {
            source.speak(&mut pcm);
            let bytes = pcm.iter().flat_map(|s| s.to_le_bytes());
            if pipe.write_all(&bytes.collect::<Vec<_>>()).is_err() {
                return;
            }
        }
    });
    *line = Some(Line {
        mixer: mixer.clone(),
        tools: Arc::new(Mutex::new(vec![child])),
    });
}
pub fn call_mic() {
    let line = LINE.lock().unwrap();
    let Some(line) = &*line else { return };
    let Ok(mut child) = pacat("--record").stdout(Stdio::piped()).spawn() else {
        return signal(Signal::CallSound(PACAT));
    };
    let mut out = child.stdout.take().unwrap();
    line.tools.lock().unwrap().push(child);
    let mixer = Arc::downgrade(&line.mixer);
    std::thread::spawn(move || {
        let mut bytes = [0; 960];
        while out.read_exact(&mut bytes).is_ok() {
            let Some(mixer) = mixer.upgrade() else { return };
            let pcm = bytes.chunks_exact(2);
            let pcm = pcm.map(|b| i16::from_le_bytes([b[0], b[1]]));
            mixer.heard(&pcm.collect::<Vec<_>>());
        }
        // Arama sürerken kapanan mikrofon sessizce geçilmez.
        if LINE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|l| mixer.upgrade().is_some_and(|m| Arc::ptr_eq(&m, &l.mixer)))
        {
            signal(Signal::CallSound(
                "Mikrofon kapandı. Ses ayarlarını kontrol et.",
            ));
        }
    });
}
pub fn call_off() {
    let line = LINE.lock().unwrap().take();
    drop(line);
}
/// Çalışan kamera aracı.
static FILM: Mutex<Option<Child>> = Mutex::new(None);
/// Kameraları sırayla dener. İlk kare veren kullanılır, kızılötesi kameralar sonda kalır.
#[cfg_attr(test, allow(dead_code))]
pub fn film(lens: &Arc<Lens>, _front: bool) {
    let found = (0..10).map(|n| format!("/dev/video{n}"));
    let found = found.filter(|p| std::path::Path::new(p).exists());
    film_from(lens, found.map(|p| ["v4l2".into(), p]).collect());
}
fn film_from(lens: &Arc<Lens>, sources: Vec<[String; 2]>) {
    film_off();
    let lens = Arc::downgrade(lens);
    std::thread::spawn(move || {
        let size = format!(
            "fps={PACE},scale={WIDE}:{HIGH}:force_original_aspect_ratio=increase,crop={WIDE}:{HIGH}"
        );
        let mut why = "Kamera açılamadı. Başka bir program kullanıyor olabilir.";
        for [kind, from] in sources {
            if !lens.upgrade().is_some_and(|l| l.on()) {
                return;
            }
            let child = Command::new("ffmpeg")
                .args(["-nostdin", "-loglevel", "error", "-fflags", "nobuffer"])
                .args(["-f", &kind, "-i", &from, "-vf", &size])
                .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let Ok(mut child) = child else {
                why = "Görüntülü arama için ffmpeg kur.";
                break;
            };
            let mut out = child.stdout.take().unwrap();
            let id = child.id();
            *FILM.lock().unwrap() = Some(child);
            let mut data = vec![0; WIDE * HIGH * 3 / 2];
            let mut seen = false;
            while out.read_exact(&mut data).is_ok() {
                let Some(lens) = lens.upgrade().filter(|l| l.on()) else {
                    break;
                };
                seen = true;
                let (y, rest) = data.split_at(WIDE * HIGH);
                let (u, v) = rest.split_at(rest.len() / 2);
                let half = WIDE / 2;
                let all = [Plane(y, WIDE, 1), Plane(u, half, 1), Plane(v, half, 1)];
                if let Some(frame) = Frame::from_planes(WIDE, HIGH, all, 0) {
                    lens.filmed(&frame);
                }
            }
            // Kapatılan veya yerine yenisi açılan kamera hata değildir.
            let mut film = FILM.lock().unwrap();
            if film.as_ref().is_none_or(|c| c.id() != id) {
                return;
            }
            end(film.take());
            if seen {
                why = "Kamera kapandı.";
                break;
            }
        }
        if let Some(lens) = lens.upgrade().filter(|l| l.on()) {
            lens.turn_on(false);
            signal(Signal::CallSound(why));
        }
    });
}
fn end(tool: Option<Child>) {
    if let Some(mut tool) = tool {
        let _ = tool.kill();
        let _ = tool.wait();
    }
}
pub fn film_off() {
    end(FILM.lock().unwrap().take());
}
/// Ekrandaki gelen arama bildiriminin numarası. Boş ise arama bitti.
#[cfg(not(test))]
static RING: Mutex<Option<String>> = Mutex::new(None);
#[cfg(not(test))]
pub fn ring(chat: &str, title: &str, video: bool) {
    *RING.lock().unwrap() = Some(String::new());
    if cfg!(feature = "preview") {
        return;
    }
    let mut cmd = Command::new("timeout");
    cmd.args(["70", "notify-send", "--app-name=Turna", "--icon=turna"])
        .args(["--category=call.incoming", "--urgency=critical"])
        .arg("--print-id")
        .arg(format!("--action=answer={}", tr("Aramayı yanıtla")))
        .arg(format!("--action=reject={}", tr("Reddet")))
        .arg(format!("--action=default={}", tr("Aç")))
        .args(["--hint=string:desktop-entry:dev.padros.turna", "--"])
        .args([
            title,
            if video {
                tr("Görüntülü arıyor")
            } else {
                tr("Seni arıyor")
            },
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let chat = chat.to_owned();
    std::thread::spawn(move || {
        let Ok(mut child) = cmd.spawn() else { return };
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        for word in std::io::BufRead::lines(out).map_while(Result::ok) {
            match word.as_str() {
                "answer" => signal(Signal::PickUp(chat.clone())),
                "reject" => crate::shared::hang_up(),
                "default" => signal(Signal::Open(chat.clone())),
                id => {
                    let mut ring = RING.lock().unwrap();
                    match &mut *ring {
                        Some(known) => *known = id.into(),
                        // Bildirim görünene kadar arama bitti.
                        None => hide(id.into()),
                    }
                }
            }
        }
        let _ = child.wait();
    });
}
#[cfg(not(test))]
fn hide(id: String) {
    std::thread::spawn(move || {
        let _ = Command::new("gdbus")
            .args(["call", "--session", "--dest=org.freedesktop.Notifications"])
            .args(["--object-path=/org/freedesktop/Notifications"])
            .args([
                "--method=org.freedesktop.Notifications.CloseNotification",
                &id,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}
#[cfg(not(test))]
pub fn ring_off() {
    if let Some(id) = RING.lock().unwrap().take().filter(|id| !id.is_empty()) {
        hide(id);
    }
}
pub fn allow_mic(_: &crate::update::Platform, _camera: bool) {
    signal(Signal::Mic(true));
}

const TOOL: &str = "Sesli mesaj için ffmpeg kur.";
/// On dakikayı aşan kayıt bellekte büyümesin: 48 kHz, tek kanal, 16 bit.
const TAKE: u64 = 610 * 48_000 * 2;
/// Süren kayıt ve "sakla" işareti.
static RECORDER: Mutex<Option<(Child, Arc<AtomicBool>)>> = Mutex::new(None);
static PLAYER: Mutex<Option<Child>> = Mutex::new(None);

fn audio(audio: Audio) {
    signal(Signal::Audio(audio));
}
fn ffmpeg() -> Command {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    cmd
}
/// Çözülmüş ses diske değil, yalnız kullanıcının açabildiği geçici belleğe yazılır.
fn temp() -> std::io::Result<tempfile::NamedTempFile> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    tempfile::Builder::new()
        .prefix("turna-")
        .suffix(".m4a")
        .tempfile_in(dir)
}
/// Ham ses boruyla gelir. Turna kapanırsa boru kopar ve mikrofon da kapanır.
pub fn record(_: &crate::update::Platform) {
    let child = ffmpeg()
        .args(["-f", "pulse", "-i", "default", "-ac", "1", "-ar", "48000"])
        .args(["-f", "s16le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return audio(Audio::Failed(TOOL));
    };
    let mut out = child.stdout.take().unwrap();
    let keep = Arc::new(AtomicBool::new(true));
    *RECORDER.lock().unwrap() = Some((child, keep.clone()));
    std::thread::spawn(move || {
        let mut pcm = vec![0; 2];
        if out.read_exact(&mut pcm).is_ok() {
            audio(Audio::Started);
            let _ = out.take(TAKE).read_to_end(&mut pcm);
        }
        if !keep.load(Ordering::SeqCst) {
            return;
        }
        record_end();
        audio(if pcm.iter().all(|b| *b == 0) && pcm.len() <= 2 {
            Audio::Failed("Mikrofon açılamadı. Ses ayarlarını kontrol et.")
        } else {
            match encode(&pcm) {
                Ok(data) => Audio::Taken(data),
                Err(e) => {
                    eprintln!("Turna: ses kodlanamadı: {e}");
                    Audio::Failed("Ses kaydedilemedi. Tekrar dene.")
                }
            }
        });
    });
}
fn record_end() {
    if let Some((mut child, _)) = RECORDER.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}
pub fn record_stop(_: &crate::update::Platform, keep: bool) {
    if let Some((_, wanted)) = &*RECORDER.lock().unwrap() {
        wanted.store(keep, Ordering::SeqCst);
    }
    record_end();
}
fn encode(pcm: &[u8]) -> std::io::Result<Vec<u8>> {
    let file = temp()?;
    let mut child = ffmpeg()
        .args(["-f", "s16le", "-ar", "48000", "-ac", "1", "-i", "pipe:0"])
        .args(["-c:a", "aac", "-b:a", "48k", "-movflags", "+faststart"])
        .args(["-f", "mp4", "-y"])
        .arg(file.path())
        .stdin(Stdio::piped())
        .spawn()?;
    let written = child.stdin.take().unwrap().write_all(pcm);
    let status = child.wait()?;
    written?;
    if !status.success() {
        return Err(std::io::Error::other("ffmpeg"));
    }
    std::fs::read(file.path())
}
/// Çözücü, dosyanın kendi başlığından seçilir. Başka dosya veya adres açtırabilen
/// çalma listesi biçimleri böylece hiç denenmez.
fn format(data: &[u8]) -> Option<&'static str> {
    Some(match data {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "mov",
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        [b'R', b'I', b'F', b'F', ..] => "wav",
        [b'#', b'!', b'A', b'M', b'R', ..] => "amr",
        [b'I', b'D', b'3', ..] => "mp3",
        [0xff, b, ..] if b & 0xf6 == 0xf0 => "aac",
        [0xff, b, ..] if b & 0xe0 == 0xe0 => "mp3",
        _ => return None,
    })
}
pub fn play(app: &crate::update::Platform, run: u32, data: Sound, from: i64) {
    play_stop(app);
    let ended = |message| audio(Audio::Ended(run, Err(message)));
    let Some(format) = format(&data) else {
        return ended("Bu ses dosyası desteklenmiyor.");
    };
    let file = temp().and_then(|mut f| f.write_all(&data).map(|_| f));
    let Ok(file) = file else {
        return ended("Ses açılamadı.");
    };
    let input = [
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        format,
    ];
    let child = Command::new("ffplay")
        .args(["-nodisp", "-autoexit", "-vn", "-sn", "-nostats"])
        .args(input)
        .args(["-ss", &format!("{}ms", from.max(0))])
        .arg(file.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn();
    let Ok(child) = child else {
        return ended(TOOL);
    };
    let id = child.id();
    *PLAYER.lock().unwrap() = Some(child);
    std::thread::spawn(move || {
        let length = crate::voice::length(&data).unwrap_or_else(|| {
            let probe = Command::new("ffprobe")
                .args(input)
                .args(["-show_entries", "format=duration", "-of", "csv=p=0"])
                .arg(file.path())
                .output();
            let text = probe.map(|o| o.stdout).unwrap_or_default();
            let seconds = String::from_utf8_lossy(&text).trim().parse::<f64>();
            seconds.map_or(0, |s| (s * 1000.0) as i64)
        });
        audio(Audio::Playing(run, length));
        loop {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let mut player = PLAYER.lock().unwrap();
            // Durduruldu veya yerini başka bir ses aldı.
            let Some(child) = player.as_mut().filter(|c| c.id() == id) else {
                return;
            };
            if let Ok(Some(status)) = child.try_wait() {
                *player = None;
                let result = status.success().then_some(()).ok_or("Ses çalınamadı.");
                return audio(Audio::Ended(run, result));
            }
        }
    });
}
pub fn play_stop(_: &crate::update::Platform) {
    if let Some(mut child) = PLAYER.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::signals;
    use std::time::{Duration, Instant};
    fn next() -> Audio {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(8) {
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
    fn refuses_playlists() {
        assert_eq!(format(b"\0\0\0\x20ftypM4A "), Some("mov"));
        assert_eq!(format(b"OggS\0"), Some("ogg"));
        assert_eq!(format(b"#EXTM3U\nfile:///etc/passwd"), None);
        assert_eq!(format(b"ffconcat version 1.0"), None);
        assert_eq!(format(b""), None);
    }
    /// Gerçek kamera yerine ffmpeg'in deneme görüntüsü.
    #[test]
    #[ignore = "ffmpeg gerektirir"]
    fn films() {
        let (lens, _frames) = Lens::new();
        lens.turn_on(true);
        let source = |s: &str| ["lavfi".to_owned(), s.to_owned()];
        // İlk kaynak açılmaz, ikincisine geçilir.
        let all = vec![source("yok"), source("testsrc=size=1280x720:rate=30")];
        film_from(&lens, all);
        let start = Instant::now();
        while lens.faces().0.is_none() && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let own = lens.faces().0.expect("kare gelmedi");
        assert_eq!((own.width(), own.height()), (320, 240));
        lens.turn_on(false);
        film_off();
        assert!(FILM.lock().unwrap().is_none());
        assert!(signals().is_empty());
        // Hiçbiri açılmazsa kullanıcı öğrenir, kamera kapanır.
        lens.turn_on(true);
        film_from(&lens, vec![source("yok")]);
        std::thread::sleep(Duration::from_secs(2));
        assert!(!lens.on() && signals().len() == 1);
    }
    /// Hoparlöre verilen zil, boş aygıtın öbür ucundan mikrofona gelir.
    #[test]
    #[ignore = "ses sunucusu gerektirir, PULSE_SOURCE ve PULSE_SINK boş bir aygıta verilir"]
    fn call_sound() {
        use crate::call::Tone;
        assert!(std::env::var_os("PULSE_SOURCE").is_some());
        let (mixer, mut packets) = Mixer::new(Tone::Silent);
        call_on(&mixer);
        mixer.live();
        mixer.tone(Tone::Ringing);
        call_mic();
        std::thread::sleep(Duration::from_secs(4));
        call_off();
        assert!(LINE.lock().unwrap().is_none());
        // Kanal 10 paket tutar, fazlası atılır: dolmuşsa ses akmıştır.
        let mut count = 0;
        while packets.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 10);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(Arc::strong_count(&mixer), 1);
        assert!(signals().is_empty());
    }
    /// Gerçek mikrofonu açmamak için `PULSE_SOURCE` ve `PULSE_SINK` boş bir aygıta verilir.
    #[test]
    #[ignore = "ffmpeg ve ses sunucusu gerektirir"]
    fn records_and_plays() {
        assert!(std::env::var_os("PULSE_SOURCE").is_some());
        let start = Instant::now();
        record(&());
        assert!(matches!(next(), Audio::Started));
        println!("başlama: {:?}", start.elapsed());
        std::thread::sleep(Duration::from_secs(3));
        record_stop(&(), true);
        let Audio::Taken(data) = next() else { panic!() };
        let length = crate::voice::length(&data).unwrap();
        println!("süre: {length} ms, {} bayt", data.len());
        assert!((2500..3600).contains(&length));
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
        assert!(start.elapsed() < Duration::from_millis(2500));
        // Durdurulan çalma ve vazgeçilen kayıt haber göndermez.
        play(&(), 3, data, 0);
        assert!(matches!(next(), Audio::Playing(3, _)));
        play_stop(&());
        record(&());
        assert!(matches!(next(), Audio::Started));
        record_stop(&(), false);
        std::thread::sleep(Duration::from_millis(600));
        assert!(signals().is_empty());
        play(&(), 4, Sound::new(b"bozuk".to_vec()), 0);
        assert!(matches!(next(), Audio::Ended(4, Err(_))));
    }
}
