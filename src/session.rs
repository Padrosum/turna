use crate::update::Platform;
use std::error::Error;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Login {
    pub user: String,
    pub server: String,
    pub password: String,
    /// Şifreleme kasasının anahtarı. Yalnız anahtarlıkta durur.
    #[serde(default)]
    pub key: String,
}
impl Login {
    pub fn secret(&self) -> Option<[u8; 32]> {
        crate::omemo::unhex(&self.key).ok()?.try_into().ok()
    }
    /// Eski kayıtlarda anahtar yoktur. Yenisi üretildiyse `true` döner.
    pub fn ensure_key(&mut self) -> bool {
        let missing = self.secret().is_none();
        if missing {
            self.key = crate::omemo::hex(&rand::random::<[u8; 32]>());
        }
        missing
    }
}
/// Şifreli kasanın ve görünüm ayarlarının klasörü.
pub fn dir(platform: &Platform) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "android")]
    return crate::system::files_dir(platform).ok();
    #[cfg(not(target_os = "android"))]
    {
        let _ = platform;
        #[cfg(windows)]
        let base = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| Some(std::env::home_dir()?.join(".local/share")))?;
        Some(base.join(if cfg!(any(test, feature = "tls-test")) {
            "turna-test"
        } else {
            "turna"
        }))
    }
}
/// Bu cihazda daha önce giriş yapılmış mı. Giriş bir kasa bırakır, çıkış onu siler.
#[cfg(any(target_os = "linux", test))]
fn used(dir: &std::path::Path) -> bool {
    let mut files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files.any(|f| f.path().extension().is_some_and(|e| e == "omemo"))
}
pub fn load(platform: &Platform) -> Result<Option<Login>> {
    storage::read(platform)?
        .map(|data| Ok(serde_json::from_slice(&data)?))
        .transpose()
}
pub fn save(platform: &Platform, login: &Login) -> Result<()> {
    storage::write(platform, &serde_json::to_vec(login)?)
}
pub use storage::forget;

#[cfg(target_os = "linux")]
mod storage {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};
    fn tool(action: &str) -> Command {
        let mut cmd = Command::new("/usr/bin/timeout");
        cmd.args(["8", "/usr/bin/secret-tool", action]);
        if action == "store" {
            cmd.arg("--label=Turna XMPP");
        }
        cmd.args([
            "application",
            "dev.padros.turna",
            "purpose",
            if cfg!(any(test, feature = "tls-test")) {
                "session-test"
            } else {
                "session-v1"
            },
        ]);
        cmd
    }
    pub fn read(_: &Platform) -> Result<Option<Vec<u8>>> {
        let out = tool("lookup").output()?;
        if out.status.success() {
            return Ok(Some(out.stdout));
        }
        if out.status.code() == Some(1) && out.stderr.is_empty() {
            return Ok(None);
        }
        Err("Anahtarlığa erişilemedi".into())
    }
    pub fn write(_: &Platform, data: &[u8]) -> Result<()> {
        let mut child = tool("store").stdin(Stdio::piped()).spawn()?;
        let written = child.stdin.take().unwrap().write_all(data);
        let status = child.wait()?;
        written?;
        if !status.success() {
            return Err("Kayıt başarısız".into());
        }
        Ok(())
    }
    pub fn forget(platform: &Platform) -> Result<()> {
        if tool("clear").status()?.success() || read(platform)?.is_none() {
            return Ok(());
        }
        Err("Kayıt silinemedi".into())
    }
}

#[cfg(target_os = "android")]
#[path = "android_store.rs"]
mod storage;
#[cfg(windows)]
#[path = "windows_store.rs"]
mod storage;

#[cfg(all(test, not(target_os = "android")))]
#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "Yerel Secret Service oturumu gerektirir"
)]
fn keyring_cycle() {
    let login = Login {
        user: "test@example.org".into(),
        server: "localhost:5222".into(),
        password: "örnek & <test> \\ \n".into(),
        key: String::new(),
    };
    save(&(), &login).unwrap();
    let stored = load(&()).unwrap().unwrap();
    forget(&()).unwrap();
    assert!(load(&()).unwrap().is_none());
    assert!(
        stored.user == login.user
            && stored.password == login.password
            && stored.server == login.server
    );
}

#[cfg(test)]
#[test]
fn first_run_has_no_vault() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!used(&dir.path().join("yok")));
    std::fs::write(dir.path().join("look.json"), "{}").unwrap();
    assert!(!used(dir.path()));
    std::fs::write(dir.path().join("0a1b.omemo"), "").unwrap();
    assert!(used(dir.path()));
}

pub enum Request {
    Save(Login),
    Forget,
    Shutdown,
}
pub enum Event {
    Loaded(Option<Login>),
    Saved,
    Forgotten,
    Failed(&'static str),
}
pub fn worker(
    platform: Platform,
) -> (
    std::sync::mpsc::Sender<Request>,
    std::sync::mpsc::Receiver<Event>,
    std::thread::JoinHandle<()>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let (events, results) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        if cfg!(feature = "preview") {
            return;
        }
        let send = |event| {
            let _ = events.send(event);
            crate::shared::wake();
        };
        send(match load(&platform) {
            Ok(login) => Event::Loaded(login),
            // Anahtarlık yok ama hesap da hiç açılmamış: ilk açılışta uyarma.
            // Giriş kaydedilemezse uyarı o zaman çıkar.
            #[cfg(target_os = "linux")]
            Err(_) if !dir(&platform).is_some_and(|d| used(&d)) => Event::Loaded(None),
            Err(_) => Event::Failed("Kayıtlı hesap okunamadı. Tekrar giriş yapabilirsin."),
        });
        while let Ok(action) = rx.recv() {
            let event = match action {
                Request::Shutdown => break,
                Request::Save(login) => match save(&platform, &login) {
                    Ok(()) => Event::Saved,
                    Err(_) => {
                        Event::Failed("Hesap kaydedilemedi. Cihazın anahtarlığını kontrol et.")
                    }
                },
                Request::Forget => match forget(&platform) {
                    Ok(()) => Event::Forgotten,
                    Err(_) => {
                        Event::Failed("Kayıt silinemedi. Anahtarlığı kontrol edip tekrar dene.")
                    }
                },
            };
            send(event);
        }
    });
    (tx, results, worker)
}
