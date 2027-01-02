//! server_test.py'nin açtığı gerçek Prosody sunucusuna karşı çalışır.
use super::*;
use std::sync::mpsc::Receiver;

struct User {
    out: mpsc::Sender<Cmd>,
    events: Receiver<Update>,
    /// Birlikte gelen saklı mesajlar tek tek verilir.
    queue: std::cell::RefCell<VecDeque<Update>>,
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
    begin(name, password, server, vault, false)
}
fn begin(
    name: &str,
    password: &str,
    server: String,
    vault: Option<(std::path::PathBuf, [u8; 32])>,
    saved: bool,
) -> User {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    let (out, rx) = mpsc::channel(8);
    let (tx, events) = std::sync::mpsc::channel();
    let (_stop, cancel) = tokio::sync::oneshot::channel();
    let start = Start {
        jid: address(&format!("{name}@localhost")).unwrap(),
        password: password.into(),
        server,
        patient: false,
        saved,
        create: None,
        vault,
    };
    launch(start, rx, tx, cancel);
    User {
        out,
        events,
        queue: Default::default(),
        _stop,
    }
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
            let queued = self.queue.borrow_mut().pop_front();
            let event = queued.unwrap_or_else(|| {
                let event = self.events.recv_timeout(left);
                event.unwrap_or_else(|_| panic!("beklenen olay gelmedi: {what}"))
            });
            if let Update::Past(_, lines, _) = event {
                let lines = lines.into_iter().map(Update::Line);
                self.queue.borrow_mut().extend(lines);
                continue;
            }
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

/// 0.7'den gelen cihaz: kasa var, saklanan geçmiş yok. Her şey arşivden kurulur.
fn upgraded(dir: &std::path::Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|e| e.to_string_lossy().starts_with("db"))
        {
            std::fs::remove_file(path).unwrap();
        }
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
    upgraded(&at("efe"));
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
        let start = Start {
            jid: address(&format!("{name}@localhost")).unwrap(),
            password: "uzun-bir-parola".into(),
            server: std::env::var("TURNA_TEST_ENDPOINT").unwrap(),
            patient: false,
            saved: false,
            create: Some(String::new()),
            vault: None,
        };
        launch(start, rx, tx, cancel);
        User {
            out,
            events,
            queue: Default::default(),
            _stop,
        }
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
    upgraded(&at("efe"));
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
                        tick: l.tick,
                        reactions: l.reactions.clone(),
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
        let found = rt.block_on(registration(&connector, &jid, ""));
        assert_eq!(found.is_ok(), offers, "{server}: {:?}", found.err());
    }
}
/// TurnaChat'te davetle hesap açar, yazışır ve dosya gönderir. İki davet ister:
/// `TURNA_INVITES="kod1 kod2"`. Açılan sinama1 ve sinama2 hesaplarını sonra sunucudan sil.
#[test]
#[ignore = "Gerçek sunucuda hesap açar"]
fn joins_turnachat() {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    let codes = std::env::var("TURNA_INVITES").unwrap();
    let codes: Vec<_> = codes.split_whitespace().collect();
    let host = "turnachat.duckdns.org";
    let open = |name: &str, code: &str| {
        let (out, rx) = mpsc::channel(8);
        let (tx, events) = std::sync::mpsc::channel();
        let (_stop, cancel) = tokio::sync::oneshot::channel();
        let start = Start {
            jid: address(&format!("{name}@{host}")).unwrap(),
            password: format!("{}-{}", random(), random()),
            server: String::new(),
            patient: false,
            saved: false,
            create: Some(code.into()),
            vault: None,
        };
        launch(start, rx, tx, cancel);
        User {
            out,
            events,
            queue: Default::default(),
            _stop,
        }
    };
    let one = open("sinama1", codes[0]);
    one.online();
    open("sinama3", codes[0]).wait("kullanılmış davet", |u| {
        matches!(u, Update::Closed(e) if e.contains("Davet geçersiz")).then_some(())
    });
    let two = open("sinama2", codes[1]);
    two.online();
    std::thread::sleep(Duration::from_secs(2)); // Yükleme alanı bulunsun.
    let to = address(&format!("sinama2@{host}")).unwrap();
    one.send(Cmd::Text(to.clone(), "merhaba".into()));
    two.line("merhaba");
    one.send(Cmd::File(to, "not.txt".into(), b"TurnaChat".to_vec()));
    two.wait("dosya", |u| match u {
        Update::Line(l) if l.text.starts_with("https://") => Some(()),
        _ => None,
    });
}
#[test]
fn wrong_password_ends() {
    let user = login("can", "yanlış");
    user.wait("kapanış", |u| {
        matches!(u, Update::Closed(_)).then_some(())
    });
}

impl User {
    /// `done` olana kadar gelen mesajların metni ve yeni olup olmadığı.
    fn lines_until(&self, done: impl Fn(&Update) -> bool) -> Vec<(String, bool)> {
        let mut lines = vec![];
        self.wait("mesajlar", |u| {
            if let Update::Line(l) = u {
                lines.push((l.text.clone(), l.unread));
            }
            done(u).then_some(())
        });
        lines
    }
    fn past(&self, chat: &str) -> (Vec<String>, Option<bool>) {
        loop {
            let event = self.events.recv_timeout(Duration::from_secs(20)).unwrap();
            if let Update::Past(id, lines, more) = event
                && id == chat
            {
                return (lines.into_iter().map(|l| l.text).collect(), more);
            }
        }
    }
    fn hits(&self, query: &str) -> Vec<Hit> {
        self.send(Cmd::Find(query.into()));
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < end {
            if let Ok(Update::Found(_, hits)) = self.events.recv_timeout(Duration::from_secs(20)) {
                return hits;
            }
        }
        panic!("arama bitmedi");
    }
    fn restored(&self) -> Result<usize, String> {
        self.wait("geri yükleme", |u| match u {
            Update::Restored(result) => Some(result.clone()),
            _ => None,
        })
    }
}
/// Geçmiş: bağlantısız açılış, yalnız eksikler, arama, yedek, silme ve çıkış.
#[test]
fn keeps_history() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let server = std::env::var("TURNA_TEST_ENDPOINT").unwrap();
    let again = |place: &str, server: &str| {
        let vault = Some((at(place), [7; 32]));
        begin("efe", "test-only", server.into(), vault, true)
    };
    let efe = secure("efe", &at("efe"));
    std::thread::sleep(Duration::from_secs(1));
    let ada = secure("ada", &at("ada"));
    let chat = "ada@localhost";
    for n in 0..70 {
        ada.send(Cmd::Text(j("efe"), format!("GIZLI-{n}")));
    }
    ada.sealed("GIZLI-69");
    efe.sealed("GIZLI-69");
    efe.send(Cmd::Text(j("ada"), "GIZLI-yanlıs".into()));
    let uid = efe.uid("GIZLI-yanlıs");
    ada.sealed("GIZLI-yanlıs");
    efe.send(Cmd::Edit(j("ada"), "GIZLI-doğru".into(), uid));
    efe.edited(uid, "GIZLI-doğru");
    efe.send(Cmd::React(chat.into(), uid, "👍".into()));
    efe.reacted(uid, &[("👍", 1)], "👍");

    // Grup da saklanır, kapalıyken yazılanlar yeni sayılır.
    ada.send(Cmd::Create("Göl".into(), vec![j("efe")], true));
    let room = efe.wait("davet", |u| match u {
        Update::Invited(room, _) => Some(room.clone()),
        _ => None,
    });
    efe.send(Cmd::Join(room.clone()));
    efe.joined(&room);
    std::thread::sleep(Duration::from_secs(1));
    ada.send(Cmd::Text(address(&room).unwrap(), "GIZLI-grup".into()));
    efe.sealed("GIZLI-grup");
    efe.send(Cmd::Read(chat.into(), true));
    efe.send(Cmd::Read(room.clone(), true));
    std::thread::sleep(Duration::from_secs(1));
    drop(efe);
    std::thread::sleep(Duration::from_secs(2));

    // Sunucuya ulaşılamasa da geçmiş açılır, eskisi cihazdan gelir, arama çalışır.
    let efe = again("efe", "127.0.0.1:1");
    let (lines, more) = efe.past(chat);
    assert_eq!((lines.len(), more), (50, Some(true)));
    assert_eq!(lines[0], "GIZLI-21");
    assert_eq!(lines.last().unwrap(), "GIZLI-doğru");
    efe.wait("açılış", |u| matches!(u, Update::Opened).then_some(()));
    efe.send(Cmd::Older(chat.into()));
    let (older, more) = efe.past(chat);
    assert_eq!((older.len(), more), (21, None));
    assert_eq!(older[0], "GIZLI-0");
    let hits = efe.hits("gizlı-DOĞRU");
    assert_eq!((hits.len(), hits[0].uid), (1, uid));
    assert!(efe.hits("yanlıs").is_empty());
    drop(efe);

    ada.send(Cmd::Text(j("efe"), "GIZLI-yeni".into()));
    ada.sealed("GIZLI-yeni");
    ada.send(Cmd::Text(address(&room).unwrap(), "GIZLI-gruba".into()));
    ada.sealed("GIZLI-gruba");
    let efe = again("efe", &server);
    let mut fresh = 0;
    let mut all = vec![];
    efe.wait("yeniler", |u| {
        if let Update::Line(l) = u {
            all.push(l.text.clone());
            let new = l.text == "GIZLI-yeni" || l.text == "GIZLI-gruba";
            assert_eq!(l.unread && !l.own && new, new, "{}", l.text);
            fresh += new as usize;
        }
        (fresh == 2).then_some(())
    });
    std::thread::sleep(Duration::from_secs(2));
    while let Ok(u) = efe.events.try_recv() {
        assert!(!matches!(u, Update::Line(_)), "yinelenen mesaj");
    }
    let mut once = all.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), all.len());

    // Yedek: yanlış parola ve başka hesap reddedilir.
    efe.send(Cmd::Backup("uzun parola".into()));
    let data = efe.wait("yedek", |u| match u {
        Update::Backup(data) => Some(data.clone().unwrap()),
        _ => None,
    });
    assert!(!data.windows(5).any(|w| w == b"GIZLI"));
    efe.send(Cmd::Restore(data.clone(), "uzun parola".into()));
    assert_eq!(efe.restored(), Ok(0));
    ada.send(Cmd::Restore(data.clone(), "uzun parola".into()));
    assert!(ada.restored().unwrap_err().contains("başka bir hesaba"));
    // Yeni cihaz eski şifreli mesajları okuyamaz, yedek onları geri getirir.
    let fresh = secure("efe", &at("yeni"));
    fresh.send(Cmd::Restore(data.clone(), "yanlış parola".into()));
    assert!(fresh.restored().unwrap_err().contains("Parola"));
    fresh.send(Cmd::Restore(data, "uzun parola".into()));
    assert!(fresh.wait("sıfırlama", |u| {
        matches!(u, Update::Reset).then_some(true)
    }));
    let (lines, _) = fresh.past(chat);
    assert!(lines.contains(&"GIZLI-doğru".to_owned()), "{lines:?}");
    assert!(lines.iter().all(|l| l.starts_with("GIZLI")), "{lines:?}");
    assert!(fresh.restored().unwrap() >= 70);
    assert_eq!(fresh.hits("gizli-doğru").len(), 1);

    // Silinen geçmiş yeniden açılınca da, sunucudan da dönmez.
    efe.send(Cmd::Clear(chat.into()));
    efe.wait("silme", |u| matches!(u, Update::Cleared(_)).then_some(()));
    efe.send(Cmd::Older(chat.into()));
    assert!(!efe.wait("eskisi yok", |u| match u {
        Update::Older(_, more) => Some(*more),
        _ => None,
    }));
    assert!(efe.hits("GIZLI-doğru").is_empty());
    drop(efe);
    std::thread::sleep(Duration::from_secs(1));
    let efe = again("efe", &server);
    let lines = efe.lines_until(|u| matches!(u, Update::Archive(_)));
    let lines = lines.into_iter().map(|l| l.0).collect::<Vec<_>>();
    assert!(lines.contains(&"GIZLI-grup".to_owned()), "{lines:?}");
    assert!(!lines.iter().any(|l| l == "GIZLI-doğru" || l == "GIZLI-5"));
    // Silmeden sonra yazışma sürer.
    ada.send(Cmd::Text(j("efe"), "GIZLI-sonra".into()));
    efe.sealed("GIZLI-sonra");

    let (guard, ended) = tokio::sync::oneshot::channel::<()>();
    efe.send(Cmd::Forget(guard));
    assert!(ended.blocking_recv().is_err());
    assert_eq!(std::fs::read_dir(at("efe")).unwrap().count(), 0);
}
/// Otomatik yedek: kodla açma, sunucuda okunmama, kaybolan cihazdan sonra geri yükleme, kapatma.
#[test]
fn spare_backup() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let shown = |user: &User, what: &str, want: &dyn Fn(&Shown) -> bool| {
        user.wait(what, |u| match u {
            Update::Spare(s) if want(s) => Some(s.clone()),
            _ => None,
        })
    };
    let back = |user: &User, code: &str| {
        user.send(Cmd::SpareBack(code.into()));
        user.wait("yedekten dönüş", |u| match u {
            Update::SpareBack(result) => Some(result.clone()),
            _ => None,
        })
    };
    let efe = secure("efe", &at("efe"));
    std::thread::sleep(Duration::from_secs(1));
    let ada = secure("ada", &at("ada"));
    for n in 0..5 {
        ada.send(Cmd::Text(j("efe"), format!("GIZLI-{n}")));
        efe.sealed(&format!("GIZLI-{n}"));
    }
    assert!(back(&efe, "kısa").unwrap_err().contains("24 harf"));
    efe.send(Cmd::SpareOn);
    let first = shown(&efe, "ilk yedek", &|s| s.at != 0 && !s.busy);
    assert!(!first.trouble && first.code.len() == 29, "{first:?}");
    // Arada gelen mesaj elle istenen yedeğe girer.
    ada.send(Cmd::Text(j("efe"), "GIZLI-son".into()));
    efe.sealed("GIZLI-son");
    efe.send(Cmd::SpareNow);
    shown(&efe, "ikinci yedek", &|s| s.at > first.at && !s.busy);
    // Kod yeniden açılışta da durur, aynı gün yeni yedek alınmaz.
    drop(efe);
    std::thread::sleep(Duration::from_secs(1));
    let server = std::env::var("TURNA_TEST_ENDPOINT").unwrap();
    let vault = Some((at("efe"), [7; 32]));
    let efe = begin("efe", "test-only", server, vault, true);
    let same = shown(&efe, "hesaptaki yedek", &|s| s.found != 0);
    assert!(same.code == first.code && same.at == same.found && !same.fresh);

    // Sunucuda ne metin ne kod okunur, kaydı yalnız hesabın kendisi görür.
    let find = |text: &str| docker(&["grep", "-rlaF", text, "/var/lib/prosody"]).stdout;
    for text in ["GIZLI", &first.code, &first.code.replace('-', "")] {
        assert_eq!(String::from_utf8_lossy(&find(text)), "");
    }
    let script = "grep -rlaE 'yedek(:|%3a)0' /var/lib/prosody | xargs grep -haE 'access_model'";
    let access = docker(&["sh", "-c", script]).stdout;
    let access = String::from_utf8_lossy(&access);
    assert!(access.contains("whitelist"), "{access}");

    // Cihaz kayboldu. Yenisi yedeği bulur, yanlış kodu reddeder, doğru kodla geçmişi getirir.
    let new = {
        let server = std::env::var("TURNA_TEST_ENDPOINT").unwrap();
        start("efe", "test-only", server, Some((at("yeni"), [7; 32])))
    };
    let found = shown(&new, "yedek önerisi", &|s| s.found != 0);
    assert!(found.fresh && found.code.is_empty() && found.found == same.at);
    let wrong = "0000-0000-0000-0000-0000-0000";
    assert!(back(&new, wrong).unwrap_err().contains("açmadı"));
    new.send(Cmd::SpareBack(first.code.to_lowercase().replace('-', " ")));
    let (lines, _) = loop {
        new.wait("sıfırlama", |u| matches!(u, Update::Reset).then_some(()));
        let got = new.past("ada@localhost");
        if !got.0.is_empty() {
            break got;
        }
    };
    for text in ["GIZLI-0", "GIZLI-4", "GIZLI-son"] {
        assert!(lines.contains(&text.to_owned()), "{lines:?}");
    }
    assert!(
        new.wait("sonuç", |u| match u {
            Update::SpareBack(result) => Some(result.clone()),
            _ => None,
        })
        .unwrap()
            >= 6
    );
    // Yeni cihaz aynı kodla yedeklemeyi sürdürür. Kapatınca yalnız kendi kaydı kalkar.
    let on = shown(&new, "yeni cihazın yedeği", &|s| s.at != 0 && !s.busy);
    assert!(on.code == first.code && !on.trouble);
    new.send(Cmd::SpareOff);
    let off = shown(&new, "kapandı", &|s| s.code.is_empty());
    assert_eq!(off.found, same.at);
    efe.send(Cmd::SpareOff);
    shown(&efe, "kayıt kalmadı", &|s| {
        s.code.is_empty() && s.found == 0
    });
}
/// Kişi ekleme, onay, çevrimiçi bilgisi, ad değiştirme ve çıkarma iki cihazda da görünür.
#[test]
fn manages_contacts() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ada = secure("ada", &dir.path().join("ada"));
    let other = login("ada", "test-only");
    other.online();
    let efe = secure("efe", &dir.path().join("efe"));
    let contact = |user: &User, id: &str, name: &str, waiting: bool| {
        user.wait(&format!("{id} {name} {waiting}"), |u| {
            matches!(u, Update::Contact(i, n, w) if i == id && n == name && *w == waiting)
                .then_some(())
        })
    };
    let asked = |user: &User, on: bool| {
        user.wait("istek", |u| {
            matches!(u, Update::Asked(_, o) if *o == on).then_some(())
        })
    };
    let presence = |user: &User, id: &str, want: u8| {
        user.wait("durum", |u| {
            matches!(u, Update::Presence(i, p) if i == id && *p == want).then_some(())
        })
    };
    ada.send(Cmd::Person(j("ada"), String::new()));
    ada.failed("Kendi adresini");
    ada.send(Cmd::Person(j("efe"), "Efe Ağabey".into()));
    contact(&ada, "efe@localhost", "Efe Ağabey", true);
    contact(&other, "efe@localhost", "Efe Ağabey", true);
    asked(&efe, true);
    efe.send(Cmd::Answer(j("ada"), true));
    asked(&efe, false);
    contact(&ada, "efe@localhost", "Efe Ağabey", false);
    // Karşılıklı ekleme yeniden sorulmaz.
    contact(&efe, "ada@localhost", "", false);
    presence(&ada, "efe@localhost", 3);
    presence(&efe, "ada@localhost", 3);

    ada.send(Cmd::Person(j("efe"), "Efe".into()));
    contact(&other, "efe@localhost", "Efe", false);
    drop(efe);
    presence(&ada, "efe@localhost", 0);

    // Geri çevrilen istek kapanır ve yeniden açılışta sorulmaz.
    let can = secure("can", &dir.path().join("can"));
    ada.send(Cmd::Person(j("can"), String::new()));
    asked(&can, true);
    can.send(Cmd::Answer(j("ada"), false));
    asked(&can, false);

    ada.send(Cmd::Unlist(j("efe")));
    for user in [&ada, &other] {
        user.wait("çıkarma", |u| {
            matches!(u, Update::Unlisted(i) if i == "efe@localhost").then_some(())
        });
    }
}

/// Profil fotoğrafı ve engelleme, hesabın öbür cihazında ve kapalıyken de geçerlidir.
#[test]
fn faces_and_blocks() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ada = secure("ada", &dir.path().join("ada"));
    let other = login("ada", "test-only");
    other.online();
    let efe = secure("efe", &dir.path().join("efe"));
    let friends = |user: &User, id: &str| {
        user.wait("kişi", |u| {
            matches!(u, Update::Contact(i, _, false) if i == id).then_some(())
        })
    };
    let face = |user: &User, id: &str, on: bool| {
        user.wait("fotoğraf", |u| {
            matches!(u, Update::Face(i, f) if i == id && f.is_some() == on).then_some(())
        })
    };
    let blocked = |user: &User, on: bool| {
        user.wait("engel", |u| {
            matches!(u, Update::Blocked(i, o) if i == "efe@localhost" && *o == on).then_some(())
        })
    };
    ada.send(Cmd::Person(j("efe"), String::new()));
    efe.wait("istek", |u| {
        matches!(u, Update::Asked(_, true)).then_some(())
    });
    efe.send(Cmd::Answer(j("ada"), true));
    friends(&ada, "efe@localhost");
    friends(&efe, "ada@localhost");

    let mut png = std::io::Cursor::new(Vec::new());
    let picture = image::RgbImage::from_fn(900, 600, |x, y| image::Rgb([x as u8, y as u8, 90]));
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    ada.send(Cmd::Face(Some(b"bozuk".to_vec())));
    ada.failed("görsel açılamadı");
    ada.send(Cmd::Face(Some(png.into_inner())));
    face(&ada, "ada@localhost", true);
    face(&other, "ada@localhost", true);
    face(&efe, "ada@localhost", true);

    // Saklanan fotoğraf ve sabitleme sunucuya ulaşmadan da görünür.
    efe.send(Cmd::Pin("ada@localhost".into(), true));
    efe.wait("sabit", |u| {
        matches!(u, Update::Pinned(i, true) if i == "ada@localhost").then_some(())
    });
    drop(efe);
    std::thread::sleep(Duration::from_secs(2));
    let vault = Some((dir.path().join("efe"), [7; 32]));
    let efe = begin("efe", "test-only", "127.0.0.1:1".into(), vault, true);
    efe.wait("sabit", |u| {
        matches!(u, Update::Pinned(i, true) if i == "ada@localhost").then_some(())
    });
    face(&efe, "ada@localhost", true);
    drop(efe);
    std::thread::sleep(Duration::from_secs(1));
    let efe = secure("efe", &dir.path().join("efe"));
    ada.send(Cmd::Face(None));
    face(&efe, "ada@localhost", false);
    face(&other, "ada@localhost", false);

    ada.send(Cmd::Block(j("efe"), true));
    blocked(&ada, true);
    blocked(&other, true);
    efe.wait("çevrimdışı", |u| {
        matches!(u, Update::Presence(i, 0) if i == "ada@localhost").then_some(())
    });
    efe.send(Cmd::Text(j("ada"), "GIZLI-engelli".into()));
    std::thread::sleep(Duration::from_secs(2));
    // Yeni giren cihaz engeli sunucudan öğrenir.
    let third = login("ada", "test-only");
    blocked(&third, true);
    third.send(Cmd::Block(j("efe"), false));
    blocked(&ada, false);
    efe.wait("yeniden çevrimiçi", |u| {
        matches!(u, Update::Presence(i, 3) if i == "ada@localhost").then_some(())
    });
    efe.send(Cmd::Text(j("ada"), "GIZLI-serbest".into()));
    let first = ada.wait("ilk mesaj", |u| match u {
        Update::Line(l) if !l.own => Some(l.text.clone()),
        _ => None,
    });
    assert_eq!(first, "GIZLI-serbest");
}

/// Yetkiler, üye çıkarma ve grubun adı.
#[test]
fn manages_groups() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let [ada, efe, can] = ["ada", "efe", "can"].map(|n| secure(n, &dir.path().join(n)));
    ada.send(Cmd::Create("Göl".into(), vec![j("efe"), j("can")], true));
    let mut id = String::new();
    for user in [&efe, &can] {
        id = user.wait("davet", |u| match u {
            Update::Invited(room, _) => Some(room.clone()),
            _ => None,
        });
        user.send(Cmd::Join(id.clone()));
        user.joined(&id);
    }
    let room = address(&id).unwrap();
    // Grubu gören kişinin yetkisi ve üyelerin beklenen yetkileri.
    let crew = |user: &User, mine: u8, want: &[(&str, u8)]| {
        user.wait(&format!("üyeler {mine} {want:?}"), |u| match u {
            Update::Crew(r, m, all) if *r == id && *m == mine => {
                let all = all.iter().map(|m| (m.jid.as_str(), m.rank));
                all.eq(want.iter().copied()).then_some(())
            }
            _ => None,
        })
    };
    let (a, e, c) = ("ada@localhost", "efe@localhost", "can@localhost");
    for user in [&ada, &efe] {
        user.send(Cmd::Crew(room.clone()));
    }
    crew(&ada, 3, &[(a, 3), (c, 1), (e, 1)]);
    crew(&efe, 1, &[(a, 3), (c, 1), (e, 1)]);
    efe.send(Cmd::Rank(room.clone(), j("can"), 0));
    efe.failed("kabul etmedi");

    ada.send(Cmd::Rank(room.clone(), j("efe"), 2));
    crew(&ada, 3, &[(a, 3), (e, 2), (c, 1)]);
    crew(&efe, 2, &[(a, 3), (e, 2), (c, 1)]);
    efe.send(Cmd::Rename(room.clone(), "Olmaz".into()));
    efe.failed("yalnız kurucu");

    efe.send(Cmd::Rank(room.clone(), j("can"), 0));
    can.failed("çıkarıldın");
    crew(&efe, 2, &[(a, 3), (e, 2)]);
    crew(&ada, 3, &[(a, 3), (e, 2)]);
    can.send(Cmd::Join(id.clone()));
    can.failed("davet iste");

    ada.send(Cmd::Rename(room.clone(), "Yeni Göl".into()));
    for user in [&ada, &efe] {
        user.wait("yeni ad", |u| {
            matches!(u, Update::Group(r, Some(n), _) if *r == id && n == "Yeni Göl").then_some(())
        });
    }
    // Ad değişince grup gizli ve şifreli kalır, çıkarılan kişi okuyamaz.
    can.send(Cmd::Join(id.clone()));
    can.failed("davet iste");
    ada.send(Cmd::Text(room.clone(), "GIZLI-sonra".into()));
    assert_eq!(efe.sealed("GIZLI-sonra").0, id);

    ada.send(Cmd::Rank(room.clone(), j("efe"), 1));
    crew(&efe, 1, &[(a, 3), (e, 1)]);
}
/// Yönetici üyeleri görür, davet eder, parola verir ve hesap siler. Üye yapamaz.
#[test]
fn runs_the_server() {
    let j = |name: &str| address(&format!("{name}@localhost")).unwrap();
    let rights = |user: &User| {
        user.wait("yetki", |u| match u {
            Update::Admin(admin, invites) => Some((*admin, *invites)),
            _ => None,
        })
    };
    let boss = login("zeynep", "test-only");
    assert_eq!(rights(&boss), (true, true));
    let efe = login("efe", "test-only");
    assert_eq!(rights(&efe), (false, false));

    let members = |want: &[(&str, bool)]| {
        boss.wait("üyeler", |u| match u {
            Update::Members(all) => {
                let all = all
                    .iter()
                    .map(|m| (m.jid.split('@').next().unwrap(), m.here));
                all.eq(want.iter().copied()).then_some(())
            }
            _ => None,
        })
    };
    boss.send(Cmd::Desk);
    members(&[
        ("ada", false),
        ("bot", false),
        ("can", false),
        ("defne", false),
        ("efe", true),
        ("zeynep", true),
    ]);

    boss.send(Cmd::NewMember);
    let link = boss.wait("davet", |u| match u {
        Update::Invitation(link) => Some(link.clone()),
        _ => None,
    });
    assert!(
        !crate::invite(&link).is_empty() && crate::invite(&link) != link,
        "{link}"
    );

    boss.send(Cmd::Password(j("can")));
    let password = boss.wait("parola", |u| match u {
        Update::Password(who, password) if who == "can@localhost" => Some(password.clone()),
        _ => None,
    });
    login("can", &password).online();
    let closed = |u: &Update| matches!(u, Update::Closed(_)).then_some(());
    login("can", "test-only").wait("eski parola", closed);

    boss.send(Cmd::Delete(j("defne")));
    boss.wait("silindi", |u| {
        matches!(u, Update::Members(all) if all.iter().all(|m| !m.jid.starts_with("defne")))
            .then_some(())
    });
    login("defne", "test-only").wait("silinen hesap", closed);

    // Yetki sunucuda denetlenir, düğmeyi görmeyen üye isteği elle yollasa da olmaz.
    for cmd in [
        Cmd::Delete(j("ada")),
        Cmd::Password(j("ada")),
        Cmd::NewMember,
    ] {
        efe.send(cmd);
        efe.failed("kabul etmedi");
    }
    login("ada", "test-only").online();

    // Bu sunucu dışarı çıkamaz, dizin yanıtsız kalınca arama yine biter.
    efe.send(Cmd::Places("linux".into(), String::new()));
    efe.wait("dizin", |u| {
        matches!(u, Update::Places(_, None, false)).then_some(())
    });
}
/// Gerçek dizinde arar. Bir davet ister: `TURNA_INVITES="kod"`. Hesabı sonra sil.
#[test]
#[ignore = "Gerçek sunucuda hesap açar"]
fn finds_places() {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    let (out, rx) = mpsc::channel(8);
    let (tx, events) = std::sync::mpsc::channel();
    let (_stop, cancel) = tokio::sync::oneshot::channel();
    let start = Start {
        jid: address("sinama1@turnachat.duckdns.org").unwrap(),
        password: format!("{}-{}", random(), random()),
        server: String::new(),
        patient: false,
        saved: false,
        create: Some(std::env::var("TURNA_INVITES").unwrap().trim().into()),
        vault: None,
    };
    launch(start, rx, tx, cancel);
    let user = User {
        out,
        events,
        queue: Default::default(),
        _stop,
    };
    user.online();
    std::thread::sleep(Duration::from_secs(2));
    let seek = |query: &str, after: &str| {
        user.send(Cmd::Places(query.into(), after.into()));
        let (all, next) = user
            .wait(query, |u| match u {
                Update::Places(q, found, _) if q == query => Some(found.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("dizin yanıt vermedi: {query:?} {after:?}"));
        println!("{query:?}: {} grup, sonraki {next:?}", all.len());
        for p in all.iter().take(5) {
            println!("  {} | {} | {:?} | {}", p.jid, p.name, p.people, p.language);
        }
        (all, next)
    };
    let (first, next) = seek("linux", "");
    assert!(!first.is_empty() && !next.is_empty());
    let (second, _) = seek("linux", &next);
    assert!(second.iter().all(|p| !first.contains(p)));
    seek("türkçe", "");
    seek("test", "");
    assert!(!seek("", "").0.is_empty());
}
/// Açık grup bulunur, katılınır ve yalnız adı geçen kişiye bildirim gider.
#[test]
fn open_groups() {
    let id = "acik-gol@rooms.localhost";
    let config = "{ persistent = true, public = true, name = 'Açık Göl' }";
    let create = format!("muc:create('{id}', {config})");
    let made = docker(&[
        "prosodyctl",
        "--config",
        "/test/prosody.cfg.lua",
        "shell",
        &create,
    ]);
    let made = String::from_utf8_lossy(&made.stdout).into_owned();
    assert!(made.contains(id), "{made}");
    let dir = tempfile::tempdir().unwrap();
    let [ada, efe] = ["ada", "efe"].map(|n| secure(n, &dir.path().join(n)));
    std::thread::sleep(Duration::from_secs(2)); // Grup sunucusu bulunsun.
    efe.send(Cmd::Places("acik".into(), String::new()));
    let near = efe.wait("yakındakiler", |u| match u {
        Update::Near(_, all) => Some(all.clone()),
        _ => None,
    });
    assert_eq!(near.len(), 1);
    assert_eq!((near[0].jid.as_str(), near[0].near), (id, true));
    for user in [&ada, &efe] {
        user.send(Cmd::Join(id.into()));
        user.joined(id);
        user.wait("grup bilgisi", |u| {
            matches!(u, Update::Group(r, Some(_), _) if r == id).then_some(())
        });
    }
    let room = address(id).unwrap();
    for text in ["sessiz mesaj", "selam Efe, sesli mesaj"] {
        ada.send(Cmd::Text(room.clone(), text.into()));
        assert_eq!(efe.line(text).0, id);
    }
    let shown = crate::shared::SHOWN.lock().unwrap().join("\n");
    assert!(shown.contains("sesli mesaj"), "{shown}");
    assert!(!shown.contains("sessiz mesaj"), "{shown}");
}

impl User {
    fn stage(&self, what: Stage) -> String {
        let what = |u: &Update| match u {
            Update::Call(Some(r)) if r.stage == what => Some(r.chat.clone()),
            _ => None,
        };
        self.wait("arama aşaması", what)
    }
    fn idle(&self) {
        self.wait("arama bitti", |u| {
            matches!(u, Update::Call(None)).then_some(())
        })
    }
    /// Sohbete yazılan arama sonucu.
    fn call_note(&self, start: &str) -> String {
        self.wait(start, |u| match u {
            Update::Line(l) if l.call && l.text.starts_with(start) => Some(l.text.clone()),
            _ => None,
        })
    }
}
/// Aramanın uçlarında son iki saniyede duyulan en yüksek seslerin gücü.
fn loudness() -> Vec<f64> {
    let levels = crate::call::fake::LEVELS.lock().unwrap();
    let mut ids = levels.iter().map(|l| l.0).collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    let one = |id: usize| {
        let all = levels.iter().rev().filter(|l| l.0 == id).take(200);
        let mut all = all.map(|l| l.1).collect::<Vec<_>>();
        all.sort_by(|a, b| b.total_cmp(a));
        all.iter().take(40).sum::<f64>() / 40.
    };
    ids.into_iter().map(one).collect()
}
fn befriend(a: &User, b: &User, to: &str, from: &str) {
    a.send(Cmd::Text(address(to).unwrap(), "selam".into()));
    b.line("selam");
    b.send(Cmd::Text(address(from).unwrap(), "buradayım".into()));
    a.line("buradayım");
}
fn nap(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
#[test]
fn calls() {
    let (ada, efe) = ("ada@localhost", "efe@localhost");
    let to = || address(efe).unwrap();
    let a = login("ada", "test-only");
    let b = login("efe", "test-only");
    a.online();
    b.online();
    // Tanımadığı birinin araması çaldırmaz, yalnız yazılır.
    a.send(Cmd::Call(to()));
    a.stage(Stage::Calling);
    b.call_note("Cevapsız sesli arama");
    a.send(Cmd::Hang);
    a.idle();
    befriend(&a, &b, efe, ada);

    a.send(Cmd::Call(to()));
    a.stage(Stage::Ringing);
    assert_eq!(b.stage(Stage::Incoming), ada);
    b.send(Cmd::PickUp);
    a.stage(Stage::Live);
    b.stage(Stage::Live);
    nap(3000);
    let loud = loudness();
    println!("ses gücü: {loud:?}");
    assert_eq!(loud.len(), 2);
    assert!(loud.iter().all(|l| *l > 300.));
    // Meşgulken üçüncü kişi çaldıramaz.
    let c = login("can", "test-only");
    c.online();
    c.send(Cmd::Text(to(), "ben can".into()));
    b.line("ben can");
    b.send(Cmd::Text(
        address("can@localhost").unwrap(),
        "merhaba".into(),
    ));
    c.line("merhaba");
    c.send(Cmd::Call(to()));
    c.failed("meşgul");
    b.call_note("Cevapsız sesli arama");
    // Susturulan mikrofon karşıya gitmez.
    a.send(Cmd::Mute(true));
    nap(2500);
    let quiet = loudness();
    println!("susturulunca: {quiet:?}");
    assert_eq!(quiet.iter().filter(|l| **l < 30.).count(), 1);
    b.send(Cmd::Hang);
    for user in [&a, &b] {
        println!("{}", user.call_note("Sesli arama · 0:"));
        user.idle();
    }

    // Reddetme ve vazgeçme.
    b.send(Cmd::Call(address(ada).unwrap()));
    a.stage(Stage::Incoming);
    a.send(Cmd::Hang);
    b.failed("aramayı reddetti");
    a.call_note("Reddedilen sesli arama");
    a.send(Cmd::Call(to()));
    b.stage(Stage::Incoming);
    a.send(Cmd::Hang);
    b.call_note("Cevapsız sesli arama");
    b.idle();
}
/// Aynı hesabın iki cihazı, çevrimdışıyken gelen arama ve aynı anda arama.
#[test]
fn calls_reach_every_device() {
    let (ada, efe) = ("ada@localhost", "efe@localhost");
    let to = || address(efe).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let server = || std::env::var("TURNA_TEST_ENDPOINT").unwrap();
    let vault = || Some((dir.path().into(), [7; 32]));
    let a = login("ada", "test-only");
    let phone = login("efe", "test-only");
    let desk = start("efe", "test-only", server(), vault());
    a.online();
    phone.online();
    desk.online();
    befriend(&a, &phone, efe, ada);
    desk.line("buradayım");
    a.send(Cmd::Call(to()));
    phone.stage(Stage::Incoming);
    desk.stage(Stage::Incoming);
    phone.send(Cmd::PickUp);
    desk.idle();
    a.stage(Stage::Live);
    phone.stage(Stage::Live);
    a.send(Cmd::Hang);
    phone.idle();
    a.idle();
    // İkisi birden arar, tek görüşme kurulur.
    drop(desk);
    nap(500);
    a.send(Cmd::Call(to()));
    phone.send(Cmd::Call(address(ada).unwrap()));
    a.stage(Stage::Live);
    phone.stage(Stage::Live);
    phone.send(Cmd::Hang);
    a.idle();
    drop(phone);
    nap(1500);
    a.send(Cmd::Call(to()));
    a.stage(Stage::Calling);
    nap(500);
    a.send(Cmd::Hang);
    a.idle();
    for _ in 0..2 {
        let back = begin("efe", "test-only", server(), vault(), true);
        let (mut notes, mut ready) = (vec![], None);
        // Cevapsızlar geçmiş alındıktan sonra yazılır, fazlası gelirse o da sayılsın.
        while ready.is_none_or(|at: std::time::Instant| at.elapsed().as_secs() < 2) {
            let queued = back.queue.borrow_mut().pop_front();
            let wait = Duration::from_millis(200);
            match queued.or_else(|| back.events.recv_timeout(wait).ok()) {
                Some(Update::Past(_, lines, _)) => notes.extend(lines),
                Some(Update::Line(line)) => notes.push(line),
                Some(Update::Archive(_)) => ready = Some(std::time::Instant::now()),
                _ => {}
            }
        }
        let notes = notes.iter().filter(|l| l.call).map(|l| l.text.clone());
        let notes = notes.collect::<Vec<_>>();
        println!("çevrimdışı: {notes:?}");
        // Yanıtlanan aramalar cevapsız sayılmaz, yeniden açılışta çoğalmaz.
        let missed = notes.iter().filter(|n| n.starts_with("Cevapsız")).count();
        assert_eq!(missed, 1);
    }
}
/// Turna'yla kod paylaşmayan bir istemciyle iki yönde konuşur (`tests/call_peer.py`).
#[test]
fn foreign_call() {
    let id = "bot@localhost";
    let bot = || address(id).unwrap();
    let ada = login("ada", "test-only");
    ada.online();
    ada.send(Cmd::Text(bot(), "selam".into()));
    for ours in [true, false] {
        if ours {
            ada.send(Cmd::Call(bot()));
        } else {
            ada.send(Cmd::Text(bot(), "ara".into()));
            ada.stage(Stage::Incoming);
            ada.send(Cmd::PickUp);
        }
        ada.stage(Stage::Live);
        ada.line("duydum");
        let loud = loudness();
        println!("biz aradık: {ours}, duyulan: {loud:?}");
        assert!(*loud.last().unwrap() > 300.);
        ada.send(Cmd::Hang);
        ada.call_note("Sesli arama · 0:");
        ada.line("kapandı");
        // Kapanmadan silinirse biten aramanın son ölçümü sonrakine karışır.
        crate::call::fake::LEVELS.lock().unwrap().clear();
    }
}

/// Görüntülü aramanın ekranı. Karşıdan hareketli kare gelene kadar bekler.
fn watch(lens: &crate::lens::Lens) -> slint::Rgb8Pixel {
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let (mut last, mut moved) = (None, 0);
    while std::time::Instant::now() < end {
        if let Some(now) = lens.faces().1 {
            let pixels = now.as_slice().to_vec();
            moved += last.as_ref().is_some_and(|l| *l != pixels) as u32;
            if moved == 10 {
                let mut all = pixels;
                all.sort_by_key(|p| p.r as u32 + p.g as u32 + p.b as u32);
                return all[all.len() / 2];
            }
            last = Some(pixels);
        }
        nap(40);
    }
    panic!("görüntü akmadı, hareketli kare: {moved}");
}
impl User {
    fn video(&self, what: Stage) -> std::sync::Arc<crate::lens::Lens> {
        self.wait("görüntülü arama", |u| match u {
            Update::Call(Some(r)) if r.stage == what => Some(r.lens.clone().expect("görüntüsüz")),
            _ => None,
        })
    }
}
#[test]
fn video_calls() {
    let (ada, efe) = ("ada@localhost", "efe@localhost");
    let to = || address(efe).unwrap();
    let (a, b) = (login("ada", "test-only"), login("efe", "test-only"));
    a.online();
    b.online();
    befriend(&a, &b, efe, ada);
    a.send(Cmd::Watch(to()));
    // Çalarken arayan yalnız kendini görür.
    b.video(Stage::Incoming);
    // Kamerayla yanıtlanır.
    b.send(Cmd::Camera(true));
    let (at_a, at_b) = (a.video(Stage::Live), b.video(Stage::Live));
    let colors = [watch(&at_a), watch(&at_b)];
    println!("renkler: {colors:?}");
    // İki uç kendi kamerasını değil, karşınınkini görür.
    assert!(colors.iter().any(|p| p.b > p.r) && colors.iter().any(|p| p.b < p.g));
    assert!(at_a.faces().0.is_some() && at_b.faces().0.is_some());
    nap(1000);
    assert!(loudness().iter().all(|l| *l > 300.));
    // Kapanan kamera karşıda kaybolur, açılınca geri gelir.
    a.send(Cmd::Camera(false));
    nap(4000);
    assert!(at_b.faces().1.is_none() && at_a.faces().1.is_some());
    a.send(Cmd::Camera(true));
    watch(&at_b);
    a.send(Cmd::Hang);
    for user in [&a, &b] {
        user.call_note("Görüntülü arama · 0:");
        user.idle();
    }
    assert!(!at_a.on() && !at_b.on());

    // Yalnız sesle yanıtlayan, karşıyı görür ama görünmez.
    a.send(Cmd::Watch(to()));
    b.video(Stage::Incoming);
    b.send(Cmd::PickUp);
    let (at_a, at_b) = (a.video(Stage::Live), b.video(Stage::Live));
    watch(&at_b);
    assert!(!at_b.on() && at_a.faces().1.is_none());
    b.send(Cmd::Hang);
    a.idle();
    b.idle();

    a.send(Cmd::Watch(to()));
    b.video(Stage::Incoming);
    a.send(Cmd::Hang);
    b.call_note("Cevapsız görüntülü arama");
    b.idle();
}
/// Turna'yla kod paylaşmayan istemciyle iki yönde görüntülü konuşur.
#[test]
fn foreign_video() {
    let id = "bot@localhost";
    let bot = || address(id).unwrap();
    let ada = login("ada", "test-only");
    ada.online();
    ada.send(Cmd::Text(bot(), "selam".into()));
    for ours in [true, false] {
        if ours {
            ada.send(Cmd::Watch(bot()));
        } else {
            ada.send(Cmd::Text(bot(), "izle".into()));
            ada.video(Stage::Incoming);
            ada.send(Cmd::Camera(true));
        }
        let lens = ada.video(Stage::Live);
        let color = watch(&lens);
        println!("biz aradık: {ours}, renk: {color:?}");
        assert!(color.b > 120 && color.r < 90);
        ada.line("gördüm");
        ada.send(Cmd::Hang);
        ada.call_note("Görüntülü arama · 0:");
        ada.line("kapandı");
    }
    // Akış numarası bildirmeyen istemciyle arama kopmaz, sesle sürer.
    ada.send(Cmd::Text(bot(), "numarasız".into()));
    ada.line("tamam");
    for ours in [true, false] {
        if ours {
            ada.send(Cmd::Watch(bot()));
        } else {
            ada.send(Cmd::Text(bot(), "izle".into()));
            ada.video(Stage::Incoming);
            ada.send(Cmd::Camera(true));
        }
        ada.failed("sesle sürüyor");
        ada.stage(Stage::Live);
        crate::call::fake::LEVELS.lock().unwrap().clear();
        ada.line("duydum");
        nap(1500);
        let loud = loudness();
        println!("sesle, biz aradık: {ours}, duyulan: {loud:?}");
        assert!(*loud.last().unwrap() > 300.);
        ada.send(Cmd::Hang);
        ada.call_note("Sesli arama · 0:");
        ada.line("kapandı");
    }
}
