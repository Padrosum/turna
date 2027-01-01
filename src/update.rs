use crate::Turna;
use ring::{digest, signature};
use semver::Version;
use slint::ComponentHandle;
use std::time::Duration;
#[cfg(target_os = "linux")]
use std::{io::Write, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BASE: &str = "https://github.com/Padrosum/turna/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PUBLIC: &[u8; 32] = include_bytes!("update.pub");

struct Release {
    version: Version,
    linux: String,
    android: String,
}
fn parse(bytes: &[u8], key: &[u8]) -> Result<Release> {
    let (sig, data) = bytes.split_at_checked(64).ok_or("Eksik imza")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(data, sig)
        .map_err(|_| "Geçersiz sürüm imzası")?;
    let parts = std::str::from_utf8(data)?
        .split_whitespace()
        .collect::<Vec<_>>();
    let ["turna-v1", v, linux, android] = parts.as_slice() else {
        return Err("Sürüm bilgisi geçersiz".into());
    };
    let version = Version::parse(v)?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err("Kararlı sürüm gerekli".into());
    }
    Ok(Release {
        version,
        linux: linux.to_string(),
        android: android.to_string(),
    })
}
fn fetch(suffix: &str, limit: u64) -> Result<Vec<u8>> {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(120)))
        .build();
    let mut response = ureq::Agent::new_with_config(config)
        .get(format!("{BASE}/{suffix}"))
        .header("User-Agent", "Turna-Updater")
        .call()?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()?)
}
fn latest() -> Result<Release> {
    parse(&fetch("latest/download/turna.update", 4096)?, PUBLIC)
}
fn verify(data: &[u8], hash: &str) -> Result<()> {
    let got = digest::digest(&digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if got != hash {
        return Err("Dosya özeti uyuşmuyor".into());
    }
    Ok(())
}
impl Release {
    fn download(&self, android: bool) -> Result<Vec<u8>> {
        let (name, hash) = if android {
            ("Turna-arm64.apk", &self.android)
        } else {
            ("turna", &self.linux)
        };
        let data = fetch(
            &format!("download/v{}/{name}", self.version),
            96 * 1024 * 1024,
        )?;
        verify(&data, hash)?;
        Ok(data)
    }
}
#[cfg(target_os = "linux")]
fn replace(path: &Path, data: &[u8], hash: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    verify(data, hash)?;
    let dir = path.parent().ok_or("Dizin yok")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn cli() -> Result<()> {
    let release = latest()?;
    println!("Turna {CURRENT} · GitHub {}", release.version);
    if std::env::args().any(|x| x == "--verify-release") {
        for android in [false, true] {
            println!("Doğrulandı: {} bayt", release.download(android)?.len());
        }
    }
    Ok(())
}

#[cfg(target_os = "android")]
pub type Platform = crate::system::Context;
#[cfg(target_os = "linux")]
pub type Platform = ();

fn check(platform: &Platform) -> Result<(String, Option<String>, bool)> {
    let r = latest()?;
    if r.version <= Version::parse(CURRENT)? {
        return Ok((format!("v{CURRENT} · Güncel"), None, false));
    }
    #[cfg(target_os = "linux")]
    {
        let _ = platform;
        if !cfg!(target_arch = "x86_64") {
            return Err("Yalnızca Linux x86_64 destekleniyor".into());
        }
        let exe = std::env::current_exe()?;
        if exe.file_name().and_then(|n| n.to_str()) != Some("turna") {
            return Err("Çalıştırılabilir dosya adı turna olmalı".into());
        }
        let data = r.download(false)?;
        if std::env::current_exe()? != exe {
            return Err("Uygulama değişti".into());
        }
        replace(&exe, &data, &r.linux)?;
        Ok((format!("v{} kuruldu · Yeniden aç", r.version), None, true))
    }
    #[cfg(target_os = "android")]
    {
        let uri = crate::installer::stage(platform, &r.version.to_string(), || r.download(true))?;
        Ok((format!("v{} sürümünü kur", r.version), Some(uri), false))
    }
}

pub fn setup(w: &Turna, platform: Platform) -> slint::Timer {
    let weak = w.as_weak();
    w.set_release_text(format!("v{CURRENT} · Güncelleme ara").into());
    w.on_upgrade(move || {
        let w = weak.unwrap();
        if w.get_checking() || w.get_installed() {
            return;
        }
        #[cfg(target_os = "android")]
        if !w.get_apk().is_empty() {
            if crate::installer::open(&platform, &w.get_apk(), crate::installer::MIME).is_err() {
                w.set_release_text("Kurulum açılmadı · Tekrar dene".into());
            }
            return;
        }
        w.set_checking(true);
        w.set_release_text("Güncelleme aranıyor…".into());
        let weak = w.as_weak();
        let platform = platform.clone();
        std::thread::spawn(move || {
            let result = check(&platform).map_err(|e| e.to_string());
            let _ = weak.upgrade_in_event_loop(move |w| {
                w.set_checking(false);
                match result {
                    Ok((label, uri, installed)) => {
                        w.set_release_text(label.into());
                        w.set_installed(installed);
                        if let Some(uri) = uri {
                            w.set_apk(uri.into())
                        }
                    }
                    Err(err) => {
                        eprintln!("Turna: {err}");
                        w.set_release_text(format!("v{CURRENT} · Tekrar dene").into());
                    }
                }
            });
        });
    });
    let timer = slint::Timer::default();
    if !cfg!(feature = "preview") {
        w.invoke_upgrade();
        let weak = w.as_weak();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(6 * 3600),
            move || {
                if let Some(w) = weak.upgrade()
                    && w.get_apk().is_empty()
                {
                    w.invoke_upgrade();
                }
            },
        );
    }
    timer
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;
    #[test]
    fn signed_metadata() {
        let rng = ring::rand::SystemRandom::new();
        let key = signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let key = signature::Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let msg = b"turna-v1 0.10.0 hash1 hash2\n";
        let mut signed = [key.sign(msg).as_ref(), msg].concat();
        let public = key.public_key().as_ref();
        assert!(parse(&signed, public).unwrap().version > Version::parse("0.9.0").unwrap());
        assert!(parse(&signed, PUBLIC).is_err());
        signed[70] ^= 1;
        assert!(parse(&signed, public).is_err());
        assert!(parse(&signed[..30], public).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn atomic_install() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("turna");
        std::fs::write(&p, b"old").unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(replace(&p, b"broken", hash).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"old");
        replace(&p, b"abc", hash).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"abc");
    }
}
