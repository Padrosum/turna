//! server_test.py'nin açtığı gerçek Prosody sunucusuna karşı çalışır.
use super::*;
use std::sync::mpsc::Receiver;

struct User {
    out: mpsc::Sender<Cmd>,
    events: Receiver<Update>,
    _stop: tokio::sync::oneshot::Sender<()>,
}
fn login(name: &str, password: &str) -> User {
    login_at(
        name,
        password,
        std::env::var("TURNA_TEST_ENDPOINT").unwrap(),
    )
}
fn login_at(name: &str, password: &str, server: String) -> User {
    start(name, password, server, None)
}
/// Şifreleme kasası `dir` içinde duran cihaz.
fn secure(name: &str, dir: &std::path::Path) -> User {
    let server = std::env::var("TURNA_TEST_ENDPOINT").unwrap();
    let user = start(name, "test-only", server, Some((dir.into(), [7; 32])));
    user.wait("arşiv", |u| matches!(u, Update::Archive(_)).then_some(()));
    user
}
fn start(
    name: &str,
    password: &str,
    server: String,
    vault: Option<(std::path::PathBuf, [u8; 32])>,
) -> User {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    let (out, rx) = mpsc::channel(8);
    let (tx, events) = std::sync::mpsc::channel();
    let (_stop, cancel) = tokio::sync::oneshot::channel();
    launch(
        address(&format!("{name}@localhost")).unwrap(),
        password.into(),
        server,
        false,
        false,
        vault,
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
            if let Update::Closed(text) = &event {
                println!("  ({what}) kapandı: {text}");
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

fn docker(args: &[&str]) -> std::process::Output {
    let container = std::env::var("TURNA_TEST_CONTAINER").unwrap();
    let mut command = std::process::Command::new("docker");
    command.args(["exec", &container]).args(args);
    command.output().unwrap()
}
impl User {
    /// Şifreli gelen veya giden metin.
    fn sealed(&self, text: &str) -> (String, String, bool) {
        self.wait(text, |u| match u {
            Update::Line(l) if l.text == text => {
                assert!(l.secure, "şifresiz: {text}");
                Some((l.chat.clone(), l.sender.clone(), l.own))
            }
            _ => None,
        })
    }
}
/// OMEMO: çoklu cihaz, kaçan mesaj, grup, fotoğraf, geri düşmeme ve çıkış.
#[test]
fn encrypted_chats() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let phone = secure("efe", &at("telefon"));
    let desk = secure("efe", &at("masa"));
    let can = secure("can", &at("can"));
    std::thread::sleep(Duration::from_secs(1)); // Cihaz listeleri yayımlansın.
    let ada = secure("ada", &at("ada"));

    ada.send(Cmd::Text(j("efe"), "GIZLI-bir".into()));
    assert!(ada.sealed("GIZLI-bir").2);
    for device in [&phone, &desk] {
        assert_eq!(
            device.sealed("GIZLI-bir"),
            ("ada@localhost".into(), "".into(), false)
        );
    }
    phone.send(Cmd::Text(j("ada"), "GIZLI-iki".into()));
    ada.sealed("GIZLI-iki");
    assert!(desk.sealed("GIZLI-iki").2);

    // Kapalı cihaz kaçanları sırayla çözer, eskileri kasasından gösterir.
    drop(desk);
    std::thread::sleep(Duration::from_secs(2));
    for n in 0..30 {
        ada.send(Cmd::Text(j("efe"), format!("GIZLI-{n}")));
    }
    phone.sealed("GIZLI-29");
    let server = std::env::var("TURNA_TEST_ENDPOINT").unwrap();
    let desk = start("efe", "test-only", server, Some((at("masa"), [7; 32])));
    let mut lines = vec![];
    desk.wait("kaçanlar", |u| {
        if let Update::Line(l) = u {
            assert!(l.secure);
            lines.push((l.at, l.text.clone()));
        }
        (lines.len() == 32).then_some(())
    });
    lines.sort_by_key(|l| l.0);
    let want = ["GIZLI-bir".to_owned(), "GIZLI-iki".into()].into_iter();
    let want = want.chain((0..30).map(|n| format!("GIZLI-{n}")));
    assert!(lines.into_iter().map(|l| l.1).eq(want));

    // Yeni grup: ad, davet ve şifreleme birlikte kurulur.
    std::thread::sleep(Duration::from_secs(1));
    ada.send(Cmd::Create(
        "Göl Gezisi".into(),
        vec![j("efe"), j("can")],
        true,
    ));
    let id = phone.wait("davet", |u| match u {
        Update::Invited(room, _) => Some(room.clone()),
        _ => None,
    });
    assert!(id.starts_with("göl-gezisi-"), "{id}");
    let room = address(&id).unwrap();
    phone.send(Cmd::Join(id.clone()));
    phone.wait("grup adı", |u| {
        matches!(u, Update::Group(r, Some(n), _) if *r == id && n == "Göl Gezisi").then_some(())
    });
    // can henüz katılmadı, yine de sonradan okuyabilmeli.
    phone.send(Cmd::Text(room.clone(), "GIZLI-grup".into()));
    assert_eq!(ada.sealed("GIZLI-grup"), (id.clone(), "efe".into(), false));
    assert!(phone.sealed("GIZLI-grup").2);
    can.send(Cmd::Join(id.clone()));
    assert_eq!(can.sealed("GIZLI-grup").1, "efe");

    // Fotoğraf sunucuda şifreli durur, anahtarı mesajın içindedir.
    let image = image::RgbImage::from_pixel(64, 32, image::Rgb([200, 30, 90]));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    can.send(Cmd::Photo(room.clone(), png.into_inner()));
    let url = ada.wait("şifreli fotoğraf", |u| match u {
        Update::Line(l) if !l.link.is_empty() => Some(l.link.clone()),
        _ => None,
    });
    assert!(url.starts_with("aesgcm://"));
    ada.send(Cmd::Fetch(url));
    let size = ada.wait("indirme", |u| match u {
        Update::Photo(_, p) => Some(p.as_ref().map(|p| (p.width(), p.height()))),
        _ => None,
    });
    assert_eq!(size, Some((64, 32)));

    // OMEMO'su olmayana şifresiz gider, istenirse şifresiz gönderilmez.
    let plain = login("defne", "test-only");
    plain.online();
    ada.send(Cmd::Text(j("defne"), "acik-mesaj".into()));
    plain.line("acik-mesaj");
    ada.send(Cmd::Secure("defne@localhost".into(), true));
    ada.send(Cmd::Text(j("defne"), "GIZLI-kalsin".into()));
    ada.wait("taslağa dönüş", |u| {
        matches!(u, Update::Unsent(_, t) if t == "GIZLI-kalsin").then_some(())
    });

    // Çıkış cihazı listeden ve diskten siler. Kalan cihaz okumayı sürdürür.
    let (guard, ended) = tokio::sync::oneshot::channel::<()>();
    phone.send(Cmd::Forget(guard));
    assert!(ended.blocking_recv().is_err());
    assert_eq!(std::fs::read_dir(at("telefon")).unwrap().count(), 0);
    ada.send(Cmd::Text(j("efe"), "GIZLI-son".into()));
    desk.sealed("GIZLI-son");
    desk.send(Cmd::Keys("ada@localhost".into()));
    desk.wait("cihazlar", |u| {
        matches!(u, Update::Keys(_, _, k) if k.len() == 1).then_some(())
    });

    // Sunucunun diskinde şifresiz mesaj durur, şifreliler durmaz.
    let find = |text: &str| docker(&["grep", "-rlaF", text, "/var/lib/prosody"]).stdout;
    assert!(!find("acik-mesaj").is_empty());
    assert_eq!(String::from_utf8_lossy(&find("GIZLI")), "");
}
/// Bağımsız OMEMO uygulamasıyla (slixmpp-omemo) karşılıklı mesaj ve grup.
#[test]
fn foreign_client() {
    let dir = tempfile::tempdir().unwrap();
    let ada = secure("ada", dir.path());
    let bot = address("bot@localhost").unwrap();
    for text in ["merhaba", "ikinci mesaj"] {
        ada.send(Cmd::Text(bot.clone(), text.into()));
        assert!(ada.sealed(text).2);
        ada.sealed(&format!("yankı: {text}"));
    }
    ada.send(Cmd::Create("Ortak".into(), vec![bot], true));
    let id = ada.wait("bot katıldı", |u| match u {
        Update::Group(id, _, Some(2)) => Some(id.clone()),
        _ => None,
    });
    ada.send(Cmd::Text(address(&id).unwrap(), "gruba selam".into()));
    assert_eq!(ada.sealed("yankı: gruba selam"), (id, "bot".into(), false));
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
/// Kesilip yeniden açılabilen aktarıcı. Ağ kopmasını taklit eder.
struct Tunnel {
    port: u16,
    open: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Tunnel {
    fn new() -> Self {
        use std::{net::*, sync::atomic::*};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let open = std::sync::Arc::new(AtomicBool::new(true));
        let gate = open.clone();
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                if !gate.load(Ordering::SeqCst) {
                    continue;
                }
                let server =
                    TcpStream::connect(std::env::var("TURNA_TEST_ENDPOINT").unwrap()).unwrap();
                for (mut a, mut b) in [
                    (client.try_clone().unwrap(), server.try_clone().unwrap()),
                    (server.try_clone().unwrap(), client.try_clone().unwrap()),
                ] {
                    std::thread::spawn(move || std::io::copy(&mut a, &mut b));
                }
                let gate = gate.clone();
                std::thread::spawn(move || {
                    while gate.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    let _ = client.shutdown(Shutdown::Both);
                    let _ = server.shutdown(Shutdown::Both);
                });
            }
        });
        Self { port, open }
    }
    fn set(&self, open: bool) {
        self.open.store(open, std::sync::atomic::Ordering::SeqCst);
    }
}
/// Aynı hesabın iki cihazı: kopyalar, okunma, geçmiş, gruplar ve kaçan mesajlar.
#[test]
fn devices_stay_in_sync() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let tunnel = Tunnel::new();
    let desktop = login("defne", "test-only");
    let phone = login_at("defne", "test-only", format!("127.0.0.1:{}", tunnel.port));
    let can = login("can", "test-only");
    for user in [&desktop, &phone, &can] {
        user.wait("arşiv", |u| matches!(u, Update::Archive(_)).then_some(()));
    }

    // Birinden yazılan diğerinde kendi mesajı olarak görünür.
    desktop.send(Cmd::Text(j("can"), "Masaüstünden 🌅".into()));
    let copy = phone.line("Masaüstünden 🌅");
    assert_eq!(copy, ("can@localhost".into(), String::new(), true));

    // Gelen mesaj ikisine de düşer, birinde okununca diğerinde de okunur.
    can.line("Masaüstünden 🌅");
    can.send(Cmd::Text(j("defne"), "Gördüm 👍🏼".into()));
    desktop.line("Gördüm 👍🏼");
    let at = phone.wait("gelen kopya", |u| match u {
        Update::Line(l) if l.text == "Gördüm 👍🏼" && l.unread => Some(l.at),
        _ => None,
    });
    desktop.send(Cmd::Read("can@localhost".into(), false));
    phone.wait("okundu", |u| {
        matches!(u, Update::Read(c, t) if c == "can@localhost" && *t == at).then_some(())
    });

    // Grup diğer cihazda kendiliğinden açılır ve kapanır.
    std::thread::sleep(Duration::from_secs(1));
    desktop.send(Cmd::Join("eşit".into()));
    let id = "eşit@rooms.localhost";
    desktop.joined(id);
    phone.joined(id);
    phone.send(Cmd::Text(address(id).unwrap(), "Telefondan gruba".into()));
    assert!(desktop.line("Telefondan gruba").2);

    // Ağ yokken kaçan mesajlar sırayla, birer kez ve yeni olarak gelir.
    tunnel.set(false);
    std::thread::sleep(Duration::from_secs(4));
    for n in 0..60 {
        can.send(Cmd::Text(j("defne"), format!("kaçan {n}")));
    }
    desktop.line("kaçan 59");
    desktop.send(Cmd::Text(address(id).unwrap(), "Grupta kaçan".into()));
    desktop.line("Grupta kaçan");
    tunnel.set(true);
    phone.online();
    let (mut missed, mut room) = (vec![], 0);
    phone.wait("kaçanlar", |u| {
        if let Update::Line(l) = u {
            if l.text == "Grupta kaçan" {
                room += 1;
            } else {
                assert!(l.unread, "{}", l.text);
                missed.push((l.at, l.text.clone()));
            }
        }
        (missed.len() >= 60 && room == 1).then_some(())
    });
    std::thread::sleep(Duration::from_secs(2));
    let extra = phone.events.try_iter();
    assert_eq!(extra.filter(|u| matches!(u, Update::Line(_))).count(), 0);
    missed.sort_by_key(|m| m.0);
    let texts = missed.into_iter().map(|m| m.1).collect::<Vec<_>>();
    assert_eq!(
        texts,
        (0..60).map(|n| format!("kaçan {n}")).collect::<Vec<_>>()
    );

    // Başka cihazda ayrılınan grup burada da kapanır.
    desktop.send(Cmd::Leave(address(id).unwrap()));
    phone.wait("ayrıldı", |u| {
        matches!(u, Update::Left(r) if r == id).then_some(())
    });

    // Yeni cihaz geçmişi ve okunma durumunu sunucudan alır.
    desktop.send(Cmd::Read("can@localhost".into(), false));
    std::thread::sleep(Duration::from_secs(1));
    let fresh = login("defne", "test-only");
    let mut lines = vec![];
    let read = fresh.wait("geçmiş", |u| match u {
        Update::Line(l) => {
            lines.push((l.at, l.text.clone(), l.own));
            None
        }
        Update::Read(_, at) => Some(*at),
        _ => None,
    });
    assert!(lines.iter().all(|l| l.0 <= read));
    fresh.wait("tüm geçmiş", |u| {
        if let Update::Line(l) = u {
            lines.push((l.at, l.text.clone(), l.own));
        }
        (lines.len() == 62).then_some(())
    });
    assert!(lines.iter().any(|l| l.1 == "Masaüstünden 🌅" && l.2));
    fresh.send(Cmd::Older("can@localhost".into()));
    fresh.wait("eski sayfa", |u| {
        assert!(!matches!(u, Update::Line(_)), "yinelenen mesaj");
        matches!(u, Update::Older(..)).then_some(())
    });
}
impl User {
    fn uid(&self, text: &str) -> i32 {
        self.wait(text, |u| match u {
            Update::Line(l) if l.text == text => Some(l.uid),
            _ => None,
        })
    }
    fn erased(&self, uid: i32, note: bool) {
        self.wait("silindi", |u| {
            matches!(u, Update::Erased(_, i, n) if *i == uid && *n == note).then_some(())
        })
    }
}
/// Mesaj silme: iki taraf, kendi diğer cihazı, grup, yeniden açılış ve sahte istek.
#[test]
fn erases_messages() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let efe = secure("efe", &at("efe"));
    std::thread::sleep(Duration::from_secs(1));
    let ada = secure("ada", &at("ada"));
    let desk = secure("ada", &at("masa"));
    std::thread::sleep(Duration::from_secs(1));
    let id = "efe@localhost".to_owned();

    for text in ["pişman", "kalsın", "bende dursun"] {
        ada.send(Cmd::Text(j("efe"), text.into()));
    }
    let regret = ada.uid("pişman");
    let kept = ada.uid("kalsın");
    let (theirs, other) = (efe.uid("pişman"), desk.uid("pişman"));
    let local = efe.uid("bende dursun");
    ada.send(Cmd::Erase(id.clone(), regret, true));
    ada.erased(regret, true);
    efe.erased(theirs, true);
    desk.erased(other, true);

    // Başkasının mesajı herkesten silinemez, elle yazılmış istek de işe yaramaz.
    let from = "ada@localhost".to_owned();
    efe.send(Cmd::Erase(from.clone(), local, true));
    efe.failed("herkesten silinemiyor");
    efe.send(Cmd::Erase(from, local, false));
    efe.erased(local, false);

    // Grupta silme.
    ada.send(Cmd::Create("Silgi".into(), vec![j("efe")], false));
    let room = efe.wait("davet", |u| match u {
        Update::Invited(room, _) => Some(room.clone()),
        _ => None,
    });
    efe.send(Cmd::Join(room.clone()));
    efe.joined(&room);
    ada.send(Cmd::Text(address(&room).unwrap(), "grupta pişman".into()));
    let (mine, theirs) = (ada.uid("grupta pişman"), efe.uid("grupta pişman"));
    ada.send(Cmd::Erase(room.clone(), mine, true));
    efe.erased(theirs, true);

    // Yeniden açılışta silinenler geri gelmez.
    drop((efe, ada));
    std::thread::sleep(Duration::from_secs(2));
    let server = || std::env::var("TURNA_TEST_ENDPOINT").unwrap();
    for (name, want) in [("efe", 2), ("ada", 3)] {
        let user = start(name, "test-only", server(), Some((at(name), [7; 32])));
        // Arşivde önce mesaj, sonra silme isteği durur. Ekranda kalan sonuca bakılır.
        let mut lines = HashMap::new();
        user.wait("geçmiş ve grup", |u| {
            match u {
                Update::Line(l) => {
                    lines.insert(l.uid, (l.chat.clone(), l.text.clone(), l.gone));
                }
                Update::Erased(_, uid, true) => lines.get_mut(uid).unwrap().2 = true,
                _ => {}
            }
            let gone = lines.values().filter(|l| l.2).count();
            (lines.len() == want + 1 && gone == 2).then_some(())
        });
        std::thread::sleep(Duration::from_secs(1));
        let extra = user.events.try_iter();
        assert_eq!(extra.filter(|u| matches!(u, Update::Line(_))).count(), 0);
        for (chat, text, gone) in lines.values() {
            assert!(chat != &room || *gone);
            assert!(*gone || !text.contains("pişman"), "{text}");
        }
        assert!(lines.values().any(|l| l.1 == "kalsın" && !l.2));
        let stays = lines.values().any(|l| l.1 == "bende dursun");
        assert_eq!(stays, name == "ada");
    }
    assert!(kept > regret);
}
#[test]
fn only_authors_retract() {
    let gone = |own, sender: &str, who: Option<&str>, group| Gone {
        own,
        sender: sender.into(),
        who: who.map(Into::into),
        id: "1".into(),
        group,
    };
    let ada = Some("ada@x".to_owned());
    // Grupta aynı takma adı alan başkası, özel mesajda aynı odadan başkası.
    assert!(gone(false, "ada", Some("ada@x"), true).hits(false, "ada", &ada, "1"));
    assert!(gone(false, "yeni ad", Some("ada@x"), true).hits(false, "ada", &ada, "1"));
    assert!(!gone(false, "ada", Some("kem@x"), true).hits(false, "ada", &ada, "1"));
    let room = Some("oda@x".to_owned());
    assert!(
        !gone(false, "kem · yalnızca sana", Some("oda@x"), false).hits(
            false,
            "ada · yalnızca sana",
            &room,
            "1"
        )
    );
    assert!(!gone(false, "", Some("ada@x"), false).hits(true, "", &ada, "1"));
    assert!(!gone(false, "ada", None, true).hits(false, "ada", &None, ""));
}
/// Uygulamadan hesap açma (XEP-0077).
#[test]
fn creates_account() {
    let open = |name: &str| {
        #[allow(deprecated)]
        let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
        let (out, rx) = mpsc::channel(8);
        let (tx, events) = std::sync::mpsc::channel();
        let (_stop, cancel) = tokio::sync::oneshot::channel();
        launch(
            address(&format!("{name}@localhost")).unwrap(),
            "uzun-bir-parola".into(),
            std::env::var("TURNA_TEST_ENDPOINT").unwrap(),
            false,
            true,
            None,
            rx,
            tx,
            cancel,
        );
        User { out, events, _stop }
    };
    let new = open("yeni.kisi");
    new.online();
    new.send(Cmd::Text(
        address("can@localhost").unwrap(),
        "ilk mesaj".into(),
    ));
    new.line("ilk mesaj");
    open("yeni.kisi").wait("alınmış ad", |u| {
        matches!(u, Update::Closed(e) if e.contains("alınmış")).then_some(())
    });
}
/// Sesli mesaj: şifreli ve şifresiz yükleme, bağlantı, indirme ve sunucudaki ad.
#[test]
fn sends_voice() {
    let dir = tempfile::tempdir().unwrap();
    let efe = secure("efe", &dir.path().join("efe"));
    std::thread::sleep(Duration::from_secs(1)); // Cihaz listesi yayımlansın.
    let ada = secure("ada", &dir.path().join("ada"));
    let sound = Sound::new((0..9000u32).map(|n| (n * 7) as u8).collect::<Vec<_>>());
    // Yükleme alanı girişten hemen sonra bulunur.
    std::thread::sleep(Duration::from_secs(2));
    let to = address("efe@localhost").unwrap();
    for sealed in [false, true] {
        ada.send(Cmd::Secure(to.to_string(), sealed));
        ada.send(Cmd::Voice(to.clone(), sound.clone()));
        let sent = ada.wait("gönderilen ses", |u| match u {
            Update::Voice(url, Some(data)) => Some((url.clone(), data.clone())),
            _ => None,
        });
        // Gönderen kendi kaydını aynı nesneyle tanır, yeniden indirmez.
        assert!(std::sync::Arc::ptr_eq(&sent.1, &sound));
        let url = efe.wait("gelen ses", |u| match u {
            Update::Line(l) if !l.own && !l.link.is_empty() => Some(l.link.clone()),
            _ => None,
        });
        assert_eq!(url, sent.0);
        assert_eq!(photo::kind(&url), photo::Kind::Voice, "{url}");
        assert_eq!(url.starts_with("aesgcm://"), sealed);
        efe.send(Cmd::Fetch(url));
        let got = efe.wait("inen ses", |u| match u {
            Update::Voice(_, data) => Some(data.clone()),
            _ => None,
        });
        assert_eq!(got.unwrap(), sound);
    }
}
/// Dosya: adı, şifreli sohbette adın gizlenmesi, indirme ve sıradan bağlantı ayrımı.
#[test]
fn sends_files() {
    let dir = tempfile::tempdir().unwrap();
    let efe = secure("efe", &dir.path().join("efe"));
    std::thread::sleep(Duration::from_secs(1)); // Cihaz listesi yayımlansın.
    let ada = secure("ada", &dir.path().join("ada"));
    std::thread::sleep(Duration::from_secs(2)); // Yükleme alanı bulunsun.
    let data = (0..3_000_000u32)
        .map(|n| (n % 251) as u8)
        .collect::<Vec<_>>();
    let to = address("efe@localhost").unwrap();
    for (sealed, name) in [(false, "Gezi planı.pdf"), (true, "dosya.pdf")] {
        ada.send(Cmd::Secure(to.to_string(), sealed));
        ada.send(Cmd::File(to.clone(), "Gezi planı.pdf".into(), data.clone()));
        for user in [&ada, &efe] {
            let url = user.wait("dosya", |u| match u {
                Update::Line(l) if !l.link.is_empty() => Some(l.link.clone()),
                _ => None,
            });
            assert_eq!(photo::kind(&url), photo::Kind::File);
            assert_eq!(photo::name(&url), name);
            assert_eq!(url.starts_with("aesgcm://"), sealed);
            assert!(photo::download(&url).unwrap() == data);
        }
    }
    ada.send(Cmd::Text(to, "https://example.org/rapor.pdf".into()));
    let link = efe.wait("sıradan bağlantı", |u| match u {
        Update::Line(l) => Some(l.link.clone()),
        _ => None,
    });
    assert_eq!(link, "");
}
impl User {
    fn edited(&self, uid: i32, text: &str) {
        self.wait(text, |u| {
            matches!(u, Update::Edited(_, i, t, _) if *i == uid && t == text).then_some(())
        })
    }
    fn reacted(&self, uid: i32, want: &[(&str, usize)], mine: &str) {
        self.wait("tepki", |u| match u {
            Update::Reacted(_, i, all, m) if *i == uid => {
                let all = all.iter().map(|(e, n)| (e.as_str(), *n));
                (all.eq(want.iter().copied()) && m == mine).then_some(())
            }
            _ => None,
        })
    }
    fn ticked(&self, uid: i32, tick: u8) {
        self.wait("durum", |u| {
            matches!(u, Update::Ticked(_, i, t) if *i == uid && *t == tick).then_some(())
        })
    }
    fn typing(&self, who: &str, on: bool) {
        self.wait("yazıyor", |u| {
            matches!(u, Update::Typing(_, s, o) if s == who && *o == on).then_some(())
        })
    }
    /// Yanıtın sıra numarası. Metinde alıntı kalmamalı.
    fn quoted(&self, text: &str, who: &str, quote: &str) -> i32 {
        self.wait(text, |u| match u {
            Update::Line(l) if l.text == text => {
                let (name, said) = l.quote.as_ref().expect("alıntı yok");
                assert_eq!((name.as_str(), said.as_str()), (who, quote));
                Some(l.uid)
            }
            _ => None,
        })
    }
}
/// Yanıt, düzenleme, tepki, yazıyor, iletildi ve okundu: iki taraf, kendi diğer
/// cihazı, grup ve yeniden açılış.
#[test]
fn answers_and_marks() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let efe = secure("efe", &at("efe"));
    std::thread::sleep(Duration::from_secs(1));
    let ada = secure("ada", &at("ada"));
    let desk = secure("ada", &at("masa"));
    std::thread::sleep(Duration::from_secs(1));
    let (to_efe, to_ada) = ("efe@localhost".to_owned(), "ada@localhost".to_owned());

    // Hiç yazışılmamış kişiye ne yazıldığı ne de alındığı bildirilir.
    efe.send(Cmd::Typing(j("ada"), true));
    ada.send(Cmd::Text(j("efe"), "buluşalım mı".into()));
    let (first, theirs) = (ada.uid("buluşalım mı"), efe.uid("buluşalım mı"));
    desk.uid("buluşalım mı");
    efe.send(Cmd::Reply(j("ada"), "olur\nsaat kaçta".into(), theirs));
    efe.quoted("olur\nsaat kaçta", "ada", "buluşalım mı");
    for early in ada.events.try_iter() {
        assert!(!matches!(
            early,
            Update::Ticked(..) | Update::Typing(_, _, true)
        ));
    }
    let answer = ada.quoted("olur\nsaat kaçta", "Sen", "buluşalım mı");
    desk.quoted("olur\nsaat kaçta", "Sen", "buluşalım mı");
    ada.ticked_not(first);

    ada.send(Cmd::Typing(j("efe"), true));
    efe.typing("", true);
    ada.send(Cmd::Typing(j("efe"), false));
    efe.typing("", false);

    ada.send(Cmd::Text(j("efe"), "altıda".into()));
    let (time, seen) = (ada.uid("altıda"), efe.uid("altıda"));
    let other = desk.uid("altıda");
    ada.ticked(time, 1);
    efe.send(Cmd::Read(to_ada.clone(), false));
    ada.send(Cmd::Edit(j("efe"), "yedide".into(), time));
    ada.edited(time, "yedide");
    efe.edited(seen, "yedide");
    desk.edited(other, "yedide");
    efe.send(Cmd::React(to_ada.clone(), seen, "👍".into()));
    efe.reacted(seen, &[("👍", 1)], "👍");
    // Okundu bilgisi kapalıyken gönderilmez.
    ada.wait("tepki", |u| match u {
        Update::Ticked(_, _, 2) => panic!("okundu bilgisi sızdı"),
        Update::Reacted(_, i, all, mine) => {
            assert_eq!((*i, all.len(), mine.as_str()), (time, 1, ""));
            Some(())
        }
        _ => None,
    });
    ada.send(Cmd::React(to_efe.clone(), time, "👍".into()));
    efe.reacted(seen, &[("👍", 2)], "👍");
    efe.send(Cmd::React(to_ada.clone(), seen, "👍".into()));
    ada.reacted(time, &[("👍", 1)], "👍");
    efe.send(Cmd::Read(to_ada.clone(), true));
    ada.ticked(first, 2);
    ada.ticked(time, 2);

    // Başkasının mesajı düzenlenemez, şifreli mesaj şifresiz düzenlenemez.
    efe.send(Cmd::Edit(j("ada"), "sahte".into(), seen));
    efe.failed("düzenlenemiyor");
    ada.send(Cmd::Secure(to_efe.clone(), false));
    ada.send(Cmd::Edit(j("efe"), "açık".into(), time));
    ada.wait("taslak", |u| {
        matches!(u, Update::Unsent(_, t) if t == "açık").then_some(())
    });
    ada.send(Cmd::Secure(to_efe.clone(), true));

    // Silinen mesajın düzenlenmiş metni de kalmaz.
    ada.send(Cmd::Text(j("efe"), "pişman bir".into()));
    let (regret, theirs) = (ada.uid("pişman bir"), efe.uid("pişman bir"));
    ada.send(Cmd::Edit(j("efe"), "pişman iki".into(), regret));
    efe.edited(theirs, "pişman iki");
    ada.send(Cmd::Erase(to_efe.clone(), regret, true));
    efe.erased(theirs, true);

    // Grup.
    ada.send(Cmd::Create("Yanıtlar".into(), vec![j("efe")], false));
    let room = efe.wait("davet", |u| match u {
        Update::Invited(room, _) => Some(room.clone()),
        _ => None,
    });
    let hall = address(&room).unwrap();
    efe.send(Cmd::Join(room.clone()));
    efe.joined(&room);
    ada.send(Cmd::Typing(hall.clone(), true));
    efe.typing("ada", true);
    ada.send(Cmd::Text(hall.clone(), "gruba soru".into()));
    let (mine, theirs) = (ada.uid("gruba soru"), efe.uid("gruba soru"));
    efe.send(Cmd::Reply(hall.clone(), "gruptan yanıt".into(), theirs));
    ada.quoted("gruptan yanıt", "Sen", "gruba soru");
    efe.quoted("gruptan yanıt", "ada", "gruba soru");
    ada.send(Cmd::Edit(hall, "gruba düzgün soru".into(), mine));
    ada.edited(mine, "gruba düzgün soru");
    efe.edited(theirs, "gruba düzgün soru");
    efe.send(Cmd::React(room.clone(), theirs, "❤️".into()));
    ada.reacted(mine, &[("❤️", 1)], "");
    efe.reacted(theirs, &[("❤️", 1)], "❤️");

    // Yeniden açılışta hepsi arşivden aynı hâle gelir.
    drop((efe, ada, desk));
    std::thread::sleep(Duration::from_secs(2));
    for name in ["ada", "efe"] {
        let user = start(
            name,
            "test-only",
            std::env::var("TURNA_TEST_ENDPOINT").unwrap(),
            Some((at(name), [7; 32])),
        );
        let mut lines = HashMap::<i32, Line>::new();
        user.wait("geçmiş ve grup", |u| {
            match u {
                Update::Line(l) => {
                    let copy = Line {
                        text: l.text.clone(),
                        quote: l.quote.clone(),
                        gone: l.gone,
                        own: l.own,
                        ..Default::default()
                    };
                    assert!(lines.insert(l.uid, copy).is_none());
                }
                Update::Edited(_, uid, text, _) => lines.get_mut(uid).unwrap().text = text.clone(),
                Update::Reacted(_, uid, all, _) => {
                    lines.get_mut(uid).unwrap().reactions = all.clone()
                }
                Update::Ticked(_, uid, tick) => lines.get_mut(uid).unwrap().tick = *tick,
                Update::Erased(_, uid, true) => lines.get_mut(uid).unwrap().gone = true,
                _ => {}
            }
            let find = |text: &str| lines.values().find(|l| l.text == text && !l.gone);
            let has = |text: &str, emoji: &str| {
                find(text).is_some_and(|l| l.reactions == [(emoji.to_owned(), 1)])
            };
            let quotes = lines.values().filter(|l| l.quote.is_some()).count();
            let done = has("yedide", "👍")
                && has("gruba düzgün soru", "❤️")
                && quotes == 2
                && lines.values().filter(|l| l.gone).count() == 1
                && (name == "efe" || find("yedide").unwrap().tick == 2);
            done.then_some(())
        });
        std::thread::sleep(Duration::from_secs(1));
        let extra = user.events.try_iter();
        assert_eq!(extra.filter(|u| matches!(u, Update::Line(_))).count(), 0);
        assert_eq!(lines.len(), 6);
        for line in lines.values().filter(|l| !l.gone) {
            assert!(!line.text.contains("pişman") && !line.text.contains('>'));
            assert!(!["altıda", "gruba soru"].contains(&line.text.as_str()));
        }
    }
    assert!(answer > first);
}
impl User {
    /// Şimdiye kadar hiç durum bildirilmedi.
    fn ticked_not(&self, uid: i32) {
        let early = self.events.try_iter();
        assert!(
            !early
                .into_iter()
                .any(|u| matches!(u, Update::Ticked(_, i, _) if i == uid))
        );
    }
}
/// Gerçek sunuculara bağlanır ve yalnız kayıt formunu ister, hesap açmaz.
#[test]
#[ignore = "İnternet gerektirir"]
fn public_servers_offer_accounts() {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    let (tx, _events) = std::sync::mpsc::channel();
    let connector = Connector {
        server: String::new(),
        emit: Emitter(tx),
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    // movim.eu kaydı kendi sitesine yönlendirir, uygulama da orayı açar.
    for (server, offers) in [("jabber.de", true), ("uuxo.net", true), ("movim.eu", false)] {
        let jid = address(&format!("deneme@{server}")).unwrap();
        let found = rt.block_on(registration(&connector, &jid));
        assert_eq!(found.is_ok(), offers, "{server}: {:?}", found.err());
    }
}
#[test]
fn wrong_password_ends() {
    let user = login("can", "yanlış");
    user.wait("kapanış", |u| {
        matches!(u, Update::Closed(_)).then_some(())
    });
}
