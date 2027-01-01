//! server_test.py'nin açtığı gerçek Prosody sunucusuna karşı çalışır.
use super::*;
use std::sync::mpsc::Receiver;

struct User {
    out: mpsc::Sender<Cmd>,
    events: Receiver<Update>,
    _stop: tokio::sync::oneshot::Sender<()>,
}
fn login(name: &str, password: &str) -> User {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    let (out, rx) = mpsc::channel(8);
    let (tx, events) = std::sync::mpsc::channel();
    let (_stop, cancel) = tokio::sync::oneshot::channel();
    launch(
        address(&format!("{name}@localhost")).unwrap(),
        password.into(),
        std::env::var("TURNA_TEST_ENDPOINT").unwrap(),
        false,
        rx,
        tx,
        cancel,
    );
    User { out, events, _stop }
}
impl User {
    fn send(&self, cmd: Cmd) {
        self.out.blocking_send(cmd).ok().unwrap();
    }
    /// Beklenen olayı bulana kadar diğerlerini atlar.
    fn wait<T>(&self, what: &str, mut pick: impl FnMut(&Update) -> Option<T>) -> T {
        let end = std::time::Instant::now() + Duration::from_secs(40);
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("beklenen olay gelmedi: {what}"));
            if let Update::Failed(text) = &event {
                println!("  ({what}) bilgi: {text}");
            }
            if let Some(found) = pick(&event) {
                return found;
            }
        }
    }
    fn online(&self) {
        self.wait("online", |u| matches!(u, Update::Link(true)).then_some(()));
    }
    fn line(&self, text: &str) -> (String, String, bool) {
        self.wait(text, |u| match u {
            Update::Line(l) if l.text == text => Some((l.chat.clone(), l.sender.clone(), l.own)),
            _ => None,
        })
    }
    fn joined(&self, room: &str) {
        self.wait(room, |u| {
            matches!(u, Update::Joined(r, true, _) if r == room).then_some(())
        })
    }
    fn failed(&self, part: &str) {
        self.wait(part, |u| {
            matches!(u, Update::Failed(t) if t.contains(part)).then_some(())
        })
    }
}

#[test]
fn whole_conversation() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let ada = login("ada", "test-only");
    let efe = login("efe", "test-only");
    ada.online();
    efe.online();

    // Bire bir mesaj.
    ada.send(Cmd::Text(j("efe"), "Çay <3 & kahve?".into()));
    assert!(ada.line("Çay <3 & kahve?").2);
    let (chat, sender, own) = efe.line("Çay <3 & kahve?");
    assert_eq!(
        (chat.as_str(), sender.as_str(), own),
        ("ada@localhost", "", false)
    );

    // Kısa adla yeni grup. Davetsiz girilemez.
    std::thread::sleep(Duration::from_secs(1)); // Sunucu hizmetleri keşfedilsin.
    let id = "kuş-gözlemi@rooms.localhost";
    let room = address(id).unwrap();
    ada.send(Cmd::Join("Kuş Gözlemi".into()));
    ada.joined(id);
    std::thread::sleep(Duration::from_millis(500)); // Oda ayarı uygulansın.
    efe.send(Cmd::Join(id.into()));
    efe.failed("yalnızca üyelere açık");

    // Davet, katılma ve grup mesajı.
    ada.send(Cmd::Invite(room.clone(), j("efe")));
    let by = efe.wait("davet", |u| match u {
        Update::Invited(r, by) if r == id => Some(by.clone()),
        _ => None,
    });
    assert_eq!(by, "ada@localhost");
    efe.send(Cmd::Join(id.into()));
    efe.joined(id);
    ada.wait("iki üye", |u| {
        matches!(u, Update::Group(_, _, Some(2))).then_some(())
    });
    efe.send(Cmd::Text(room.clone(), "Günaydın grup".into()));
    assert_eq!(ada.line("Günaydın grup"), (id.into(), "efe".into(), false));
    assert!(efe.line("Günaydın grup").2);

    // Gruba fotoğraf: yükleme, bağlantı ve indirme.
    let image = image::RgbImage::from_fn(2400, 1200, |x, y| image::Rgb([x as u8, y as u8, 90]));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    ada.send(Cmd::Photo(room.clone(), png.into_inner()));
    let url = efe.wait("fotoğraf", |u| match u {
        Update::Line(l) if !l.link.is_empty() => Some(l.link.clone()),
        _ => None,
    });
    efe.send(Cmd::Fetch(url.clone()));
    let size = efe.wait("indirme", |u| match u {
        Update::Photo(u, p) if *u == url => Some(p.as_ref().map(|p| (p.width(), p.height()))),
        _ => None,
    });
    assert_eq!(size, Some((1280, 640)));
    efe.send(Cmd::Photo(room.clone(), b"bozuk".to_vec()));
    efe.failed("açılamadı");

    // Sunucu yeniden başlayınca bağlantı ve grup kendiliğinden döner.
    let container = std::env::var("TURNA_TEST_CONTAINER").unwrap();
    let status = std::process::Command::new("docker")
        .args(["restart", "-t", "2", &container])
        .stdout(std::process::Stdio::null())
        .status();
    assert!(status.unwrap().success());
    for user in [&ada, &efe] {
        user.online();
        user.wait("gruba dönüş", |u| {
            matches!(u, Update::Group(r, _, Some(2)) if r == id).then_some(())
        });
    }
    ada.send(Cmd::Text(room.clone(), "Geri geldik".into()));
    assert_eq!(efe.line("Geri geldik").1, "ada");

    // Yer imi: yeni oturum gruba kendiliğinden katılır. Ayrılınca silinir.
    drop(ada);
    let ada = login("ada", "test-only");
    ada.joined(id);
    ada.send(Cmd::Leave(room.clone()));
    std::thread::sleep(Duration::from_secs(1));
    drop(ada);
    let ada = login("ada", "test-only");
    ada.online();
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        !ada.events
            .try_iter()
            .any(|u| matches!(u, Update::Joined(..)))
    );
}
#[test]
fn wrong_password_ends() {
    let user = login("can", "yanlış");
    user.wait("kapanış", |u| {
        matches!(u, Update::Closed(_)).then_some(())
    });
}
