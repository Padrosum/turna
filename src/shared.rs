//! Ağ iş parçacığı, arayüz ve işletim sistemi arasındaki ortak durum.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub enum Signal {
    /// Pencereyi öne getir, boş değilse bu sohbeti aç.
    Open(String),
    /// Seçilen görsel. Hata metni kullanıcıya gösterilir.
    Photo(Result<Vec<u8>, &'static str>),
    /// Seçilen dosyanın adı ve içeriği.
    File(Result<(String, Vec<u8>), &'static str>),
    /// İndirilen dosyanın bağlantısı ve kaydedildiği yer.
    Saved(String, Option<String>),
    /// Yedeğin İndirilenler'deki adı, kaydedilemediyse boş.
    BackupSaved(Option<String>),
    /// Arayüzün dili değişti, hazır metinler yenilensin.
    Spoken,
    Audio(crate::voice::Audio),
    /// Mikrofon izni sonucu.
    Mic(bool),
    /// Gelen arama bildirimden yanıtlandı.
    #[cfg_attr(test, allow(dead_code))]
    PickUp(String),
    /// Aramanın ses aygıtı veya kamerası açılamadı.
    CallSound(&'static str),
    #[cfg(not(target_os = "android"))]
    Quit,
}
struct Watch {
    visible: bool,
    chat: String,
}
static WATCH: Mutex<Watch> = Mutex::new(Watch {
    visible: false,
    chat: String::new(),
});
static SIGNALS: Mutex<Vec<Signal>> = Mutex::new(Vec::new());
thread_local! {
    static TICK: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

static ALIVE: AtomicBool = AtomicBool::new(false);

/// Arayüz iş parçacığında çalışacak işleyiciyi belirler.
pub fn on_tick(tick: impl Fn() + 'static) {
    TICK.set(Some(Rc::new(tick)));
    ALIVE.store(true, Ordering::SeqCst);
}
pub fn ui_closed() {
    ALIVE.store(false, Ordering::SeqCst);
    TICK.take();
    PAINT.take();
}
pub fn wake() {
    // Arka planda arayüz yoksa kuyruk, uygulama açılınca okunur.
    if !ALIVE.load(Ordering::SeqCst) {
        return;
    }
    let _ = slint::invoke_from_event_loop(|| {
        let tick = TICK.with_borrow(Clone::clone);
        if let Some(tick) = tick {
            tick();
        }
    });
}
thread_local! {
    static PAINT: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}
static PAINTING: AtomicBool = AtomicBool::new(false);
/// Görüntülü aramanın karesini çizen işleyici. Saniyede onlarca kez çalışır, başka iş yapmaz.
pub fn on_paint(paint: impl Fn() + 'static) {
    PAINT.set(Some(Rc::new(paint)));
}
pub fn paint() {
    if !ALIVE.load(Ordering::SeqCst) || PAINTING.swap(true, Ordering::SeqCst) {
        return;
    }
    let sent = slint::invoke_from_event_loop(|| {
        PAINTING.store(false, Ordering::SeqCst);
        if let Some(paint) = PAINT.with_borrow(Clone::clone) {
            paint();
        }
    });
    if sent.is_err() {
        PAINTING.store(false, Ordering::SeqCst);
    }
}
pub fn signal(signal: Signal) {
    SIGNALS.lock().unwrap().push(signal);
    wake();
}
pub fn signals() -> Vec<Signal> {
    std::mem::take(&mut *SIGNALS.lock().unwrap())
}
/// Süren oturumun komut kanalı. Bildirimden gelen "Reddet" arayüz kapalıyken de işler.
static COMMANDS: Mutex<Option<tokio::sync::mpsc::Sender<crate::net::Cmd>>> = Mutex::new(None);
pub fn set_commands(out: tokio::sync::mpsc::Sender<crate::net::Cmd>) {
    *COMMANDS.lock().unwrap() = Some(out);
}
pub fn hang_up() {
    if let Some(out) = &*COMMANDS.lock().unwrap() {
        let _ = out.try_send(crate::net::Cmd::Hang);
    }
}
pub fn visible() -> bool {
    WATCH.lock().unwrap().visible
}
pub fn set_visible(visible: bool) {
    WATCH.lock().unwrap().visible = visible;
    wake();
}
pub fn set_chat(chat: &str) {
    WATCH.lock().unwrap().chat = chat.into();
}
/// Sınamalar bildirimi masaüstünde göstermez, burada toplar.
#[cfg(test)]
pub static SHOWN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
/// Kullanıcı o sohbete bakmıyorsa sistem bildirimi gösterir.
pub fn notify(chat: &str, title: &str, body: &str, group: bool) {
    {
        let watch = WATCH.lock().unwrap();
        if watch.visible && watch.chat == chat {
            return;
        }
    }
    let body = body.chars().take(240).collect::<String>();
    #[cfg(test)]
    SHOWN.lock().unwrap().push(body.clone());
    if !cfg!(test) {
        crate::system::notify(chat, title, &body, group);
    }
}
/// Sohbet başka bir cihazda okundu, bildirimi kaldır.
pub fn clear(chat: &str) {
    crate::system::clear(chat);
}
pub fn closed() {
    crate::system::closed();
}

/// Yalnız kullanıcının açabildiği dosya. Windows'ta kullanıcı klasörünün izni geçerlidir.
pub fn private_file(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.create(true).append(true).open(path)
}
pub fn private_dir(path: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(path)
}
/// Dosyayı klasöre yeni bir adla yazar, var olanın üzerine yazmaz.
#[cfg(not(target_os = "android"))]
pub fn save_in(dir: &std::path::Path, name: &str, data: &[u8]) -> Option<String> {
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
                if let Err(e) = std::io::Write::write_all(&mut file, data) {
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
/// Seçilen görseli en çok 64 MB olarak okur.
#[cfg(not(target_os = "android"))]
pub fn read(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(64 << 20).read_to_end(&mut data).ok()?;
    (data.len() < 64 << 20).then_some(data)
}
#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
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
}
