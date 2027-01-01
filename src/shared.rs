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
    Audio(crate::voice::Audio),
    #[cfg(target_os = "linux")]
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
pub fn signal(signal: Signal) {
    SIGNALS.lock().unwrap().push(signal);
    wake();
}
pub fn signals() -> Vec<Signal> {
    std::mem::take(&mut *SIGNALS.lock().unwrap())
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
/// Kullanıcı o sohbete bakmıyorsa sistem bildirimi gösterir.
pub fn notify(chat: &str, title: &str, body: &str, group: bool) {
    {
        let watch = WATCH.lock().unwrap();
        if watch.visible && watch.chat == chat {
            return;
        }
    }
    let body = body.chars().take(240).collect::<String>();
    crate::system::notify(chat, title, &body, group);
}
/// Sohbet başka bir cihazda okundu, bildirimi kaldır.
pub fn clear(chat: &str) {
    crate::system::clear(chat);
}
pub fn closed() {
    crate::system::closed();
}
