//! Linux bildirimi, görsel seçimi ve tek kopya çalışma.
use crate::shared::{Signal, signal};
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    process::{Command, Stdio},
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
pub fn pick(_: &crate::update::Platform) {
    std::thread::spawn(|| {
        let filter = "Görseller | *.jpg *.jpeg *.png *.webp *.gif *.JPG *.JPEG *.PNG";
        let zenity = Command::new("zenity")
            .args(["--file-selection", "--title=Fotoğraf seç"])
            .arg(format!("--file-filter={filter}"))
            .stderr(Stdio::null())
            .output();
        let out = zenity.or_else(|_| {
            Command::new("kdialog")
                .args(["--getopenfilename", ".", "image/jpeg image/png image/webp"])
                .stderr(Stdio::null())
                .output()
        });
        let Ok(out) = out else {
            return signal(Signal::Photo(Err(
                "Fotoğraf seçmek için zenity veya kdialog kur.",
            )));
        };
        let path = String::from_utf8_lossy(&out.stdout);
        let path = path.trim_end_matches('\n');
        if !out.status.success() || path.is_empty() {
            return;
        }
        signal(Signal::Photo(
            read(path).ok_or("Fotoğraf okunamadı. En çok 64 MB'lık bir görsel seç."),
        ));
    });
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
