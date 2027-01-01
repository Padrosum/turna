//! Linux bildirimi, görsel seçimi, ses ve tek kopya çalışma.
use crate::{
    net::Sound,
    shared::{Signal, signal},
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
        .args(["--category=im.received", "--action=default=Aç"])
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
fn save_in(dir: &std::path::Path, name: &str, data: &[u8]) -> Option<String> {
    std::fs::create_dir_all(dir).ok()?;
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) => (stem, format!(".{end}")),
        None => (name, String::new()),
    };
    for n in 0..1000 {
        let path = match n {
            0 => dir.join(name),
            n => dir.join(format!("{stem} ({n}){end}")),
        };
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(data) {
                    eprintln!("Turna: dosya yazılamadı: {e}");
                    let _ = std::fs::remove_file(&path);
                    return None;
                }
                return path.into_os_string().into_string().ok();
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                eprintln!("Turna: dosya yazılamadı: {e}");
                return None;
            }
        }
    }
    None
}
pub fn pick(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let filter = "Görseller | *.jpg *.jpeg *.png *.webp *.gif *.JPG *.JPEG *.PNG";
        let filter = format!("--file-filter={filter}");
        let kinds = "image/jpeg image/png image/webp";
        let result = match choose("Fotoğraf seç", &[&filter], &[kinds]) {
            Ok(Some(path)) => {
                read(&path).ok_or("Fotoğraf okunamadı. En çok 64 MB'lık bir görsel seç.")
            }
            Ok(None) => return,
            Err(message) => Err(message),
        };
        signal(Signal::Photo(result));
    });
}
pub fn pick_file(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let result = match choose("Dosya veya video seç", &[], &[]) {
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
fn read(path: &str) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(64 << 20).read_to_end(&mut data).ok()?;
    (data.len() < 64 << 20).then_some(data)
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
    fn keeps_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let save = |data: &[u8]| save_in(dir.path(), "gezi.pdf", data).unwrap();
        let first = save(b"bir");
        let second = save(b"iki");
        assert!(second.ends_with("gezi (1).pdf"), "{second}");
        assert_eq!(std::fs::read(first).unwrap(), b"bir");
        assert_eq!(std::fs::read(second).unwrap(), b"iki");
    }
    #[test]
    fn refuses_playlists() {
        assert_eq!(format(b"\0\0\0\x20ftypM4A "), Some("mov"));
        assert_eq!(format(b"OggS\0"), Some("ogg"));
        assert_eq!(format(b"#EXTM3U\nfile:///etc/passwd"), None);
        assert_eq!(format(b"ffconcat version 1.0"), None);
        assert_eq!(format(b""), None);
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
