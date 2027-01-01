#[cfg(target_os = "android")]
mod installer;
mod net;
mod photo;
mod session;
mod shared;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(not(target_os = "android"), path = "desktop.rs")]
mod system;
mod update;
use net::{Cmd, Line, Update, address};
use photo::Pixels;
use shared::Signal;
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, rc::Rc, sync::mpsc::Receiver};
slint::slint! {#[edition = "1.19"] export {Turna, Peer, Entry, Tray} from "src/app.slint";}

/// Bellekte tutulan en çok fotoğraf. Eskisi yeniden istenince indirilir.
const PHOTOS: usize = 16;

#[derive(Default)]
struct Chat {
    id: String,
    name: String,
    unread: usize,
    lines: Vec<Line>,
    draft: String,
    group: bool,
    joined: bool,
    members: usize,
}
impl Chat {
    fn title(&self) -> String {
        if self.name.is_empty() {
            self.id.split('@').next().unwrap_or_default().into()
        } else {
            self.name.clone()
        }
    }
    fn detail(&self) -> String {
        if self.group && self.joined {
            format!("{} kişi · {}", self.members, self.id)
        } else {
            self.id.clone()
        }
    }
    fn peer(&self) -> Peer {
        let title = self.title();
        let preview = self
            .lines
            .last()
            .map(|m| {
                let who = if m.own {
                    "Sen · ".to_owned()
                } else if m.sender.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", m.sender)
                };
                let text = if m.link.is_empty() {
                    m.text.lines().next().unwrap_or_default()
                } else {
                    "Fotoğraf"
                };
                format!("{who}{text}")
            })
            .unwrap_or_else(|| self.id.clone());
        Peer {
            id: self.id.clone().into(),
            initial: title
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string()
                .into(),
            title: title.into(),
            preview: preview.into(),
            badge: if self.unread == 0 {
                SharedString::default()
            } else {
                self.unread.to_string().into()
            },
            time: self
                .lines
                .last()
                .map(|l| l.time.as_str().into())
                .unwrap_or_default(),
            group: self.group,
        }
    }
}
/// Fotoğrafın durumu: iniyor, alınamadı veya hazır.
enum Shot {
    Loading,
    Failed,
    Ready(Pixels),
}
#[derive(Default)]
struct State {
    account: String,
    linked: bool,
    pending: Option<session::Login>,
    restoring: bool,
    interacted: bool,
    chats: Vec<Chat>,
    photos: Vec<(String, Shot)>,
    photo_for: String,
    out: Option<tokio::sync::mpsc::Sender<Cmd>>,
    updates: Option<Receiver<Update>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    Rc::new(VecModel::from(v)).into()
}
impl State {
    /// Ağ iş parçacığını başlatır. Arayüz olmadan da çalışır.
    fn connect(&mut self, login: &session::Login, patient: bool) -> bool {
        let Some(jid) = address(&login.user) else {
            return false;
        };
        // Yalnız sınama derlemesi: öykünücüye konan geçici sunucu sertifikası.
        #[cfg(all(target_os = "android", feature = "tls-test"))]
        unsafe {
            std::env::set_var(
                "SSL_CERT_FILE",
                "/system/etc/security/cacerts/turna-test.pem",
            )
        };
        #[allow(deprecated)]
        let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
        let (out, rx) = tokio::sync::mpsc::channel(32);
        let (tx, updates) = std::sync::mpsc::channel();
        let (stop, cancel) = tokio::sync::oneshot::channel();
        self.account = jid.to_string();
        self.out = Some(out);
        self.updates = Some(updates);
        self.stop = Some(stop);
        net::launch(
            jid,
            login.password.clone(),
            login.server.clone(),
            patient,
            rx,
            tx,
            cancel,
        );
        true
    }
    fn send(&self, w: &Turna, cmd: Cmd) -> bool {
        let sent = self.out.as_ref().is_some_and(|o| o.try_send(cmd).is_ok());
        w.set_info(
            if sent {
                ""
            } else {
                "Gönderilemedi. Tekrar dene."
            }
            .into(),
        );
        sent
    }
    fn chat(&mut self, id: &str) -> &mut Chat {
        let pos = self
            .chats
            .iter()
            .position(|c| c.id == id)
            .unwrap_or_else(|| {
                self.chats.push(Chat {
                    id: id.into(),
                    ..Default::default()
                });
                self.chats.len() - 1
            });
        &mut self.chats[pos]
    }
    fn entry(&self, m: &Line) -> Entry {
        let shot = self.photos.iter().find(|(url, _)| *url == m.link);
        Entry {
            body: m.text.as_str().into(),
            own: m.own,
            time: m.time.as_str().into(),
            sender: if m.own {
                SharedString::default()
            } else {
                m.sender.as_str().into()
            },
            link: m.link.as_str().into(),
            photo: match shot {
                Some((_, Shot::Ready(pixels))) => Image::from_rgb8(pixels.clone()),
                _ => Image::default(),
            },
            status: match shot {
                None => "Fotoğrafı göster",
                Some((_, Shot::Loading)) => "Yükleniyor…",
                Some((_, Shot::Failed)) => "Alınamadı. Tekrar dene",
                Some((_, Shot::Ready(_))) => "",
            }
            .into(),
        }
    }
    fn refresh(&mut self, w: &Turna) {
        let active = w.get_active();
        if shared::visible()
            && let Some(c) = self
                .chats
                .iter_mut()
                .find(|c| c.id == active.as_str() && c.unread > 0)
        {
            c.unread = 0;
            system::clear(&c.id);
        }
        w.set_linked(self.linked);
        w.set_people(model(self.chats.iter().map(Chat::peer).collect()));
        if let Some(c) = self.chats.iter().find(|c| c.id == active.as_str()) {
            w.set_person(c.title().into());
            w.set_detail(c.detail().into());
            w.set_group(c.group);
            w.set_joined(!c.group || c.joined);
            w.set_scroll_end(false);
            w.set_lines(model(c.lines.iter().map(|m| self.entry(m)).collect()));
            w.set_scroll_end(true);
        }
    }
    fn select(&mut self, w: &Turna, id: &str) {
        if !w.get_active().is_empty() {
            let draft = w.get_draft().to_string();
            if let Some(c) = self
                .chats
                .iter_mut()
                .find(|c| c.id == w.get_active().as_str())
            {
                c.draft = draft;
            }
        }
        w.set_info("".into());
        w.set_inviting(false);
        w.set_leaving(false);
        if id.is_empty() {
            w.set_active("".into());
            w.set_draft("".into());
            shared::set_chat("");
            return;
        }
        let Some(j) = address(id) else {
            w.set_info("Adresi ad@sunucu.org biçiminde yaz.".into());
            return;
        };
        let key = j.to_string();
        let c = self.chat(&key);
        c.unread = 0;
        w.set_draft(c.draft.as_str().into());
        w.set_target("".into());
        w.set_active(key.as_str().into());
        shared::set_chat(&key);
        system::clear(&key);
        self.refresh(w);
    }
    fn clear(&mut self, w: &Turna) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        for c in &self.chats {
            system::clear(&c.id);
        }
        *self = Self {
            interacted: true,
            ..Self::default()
        };
        shared::set_chat("");
        w.set_online(false);
        w.set_busy(false);
        w.set_sending(false);
        w.set_viewing(false);
        w.set_password("".into());
        w.set_account("".into());
        w.set_active("".into());
        w.set_info("".into());
        w.set_target("".into());
        w.set_draft("".into());
        w.set_person("".into());
        w.set_people(Default::default());
        w.set_lines(Default::default());
    }
    fn shot(&mut self, url: String, shot: Shot) {
        self.photos.retain(|(u, _)| *u != url);
        self.photos.push((url, shot));
        if self.photos.len() > PHOTOS {
            self.photos.remove(0);
        }
    }
    fn update(&mut self, w: &Turna, u: Update) {
        match u {
            Update::Online => {
                w.set_busy(false);
                w.set_online(true);
            }
            Update::Link(linked) => self.linked = linked,
            Update::Contact(id, name) => self.chat(&id).name = name,
            Update::Group(id, name, members) => {
                let c = self.chat(&id);
                c.group = true;
                if let Some(name) = name {
                    c.name = name;
                }
                if let Some(members) = members {
                    c.members = members;
                }
            }
            Update::Joined(id, joined, open) => {
                let c = self.chat(&id);
                c.group = true;
                c.joined = joined;
                if open {
                    self.select(w, &id);
                }
            }
            Update::Invited(id, by) => {
                let c = self.chat(&id);
                c.group = true;
                c.joined = false;
                self.line(
                    w,
                    Line {
                        chat: id,
                        sender: String::new(),
                        text: format!("{by} seni bu gruba davet etti."),
                        link: String::new(),
                        own: false,
                        time: chrono::Local::now().format("%H:%M").to_string(),
                    },
                );
            }
            Update::Line(line) => self.line(w, line),
            Update::Photo(url, pixels) => {
                self.shot(url, pixels.map_or(Shot::Failed, Shot::Ready));
            }
            Update::Sent => w.set_sending(false),
            Update::Failed(msg) => w.set_info(msg.into()),
            Update::Notice(msg) => {
                w.set_notice(msg.as_str().into());
                w.set_info(msg.into());
            }
            Update::Closed(msg) => {
                self.clear(w);
                w.set_info(msg.into());
            }
        }
    }
    fn line(&mut self, w: &Turna, line: Line) {
        let id = line.chat.clone();
        let c = self.chat(&id);
        if !line.own && (id != w.get_active().as_str() || !shared::visible()) {
            c.unread += 1;
        }
        c.lines.push(line);
        if c.lines.len() > 500 {
            c.lines.remove(0);
        }
        let pos = self.chats.iter().position(|c| c.id == id).unwrap();
        self.chats[..=pos].rotate_right(1);
    }
}

/// Android'de arayüz kapanınca bağlantı burada bekler.
#[cfg(target_os = "android")]
struct Parked {
    ui: bool,
    state: Option<State>,
}
#[cfg(target_os = "android")]
static PARKED: std::sync::Mutex<Parked> = std::sync::Mutex::new(Parked {
    ui: false,
    state: None,
});
/// Servis yeniden başladığında bağlantıyı arayüz olmadan kurar.
#[cfg(target_os = "android")]
fn resume(context: &system::Context) -> bool {
    let mut parked = PARKED.lock().unwrap();
    if parked.ui || parked.state.is_some() {
        return true;
    }
    let Ok(Some(login)) = session::load(context) else {
        return false;
    };
    let mut state = State::default();
    let started = state.connect(&login, true);
    if started {
        parked.state = Some(state);
    }
    started
}

pub fn run(platform: update::Platform) {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    #[cfg(target_os = "linux")]
    {
        if std::env::args().any(|s| matches!(s.as_str(), "--check-update" | "--verify-release")) {
            if let Err(e) = update::cli() {
                eprintln!("{e}");
                std::process::exit(1)
            }
            return;
        }
        if !cfg!(feature = "preview") && system::already_running() {
            return;
        }
    }
    let w = Turna::new().unwrap();
    #[cfg(target_os = "android")]
    let mut state = {
        let mut parked = PARKED.lock().unwrap();
        parked.ui = true;
        parked.state.take().unwrap_or_default()
    };
    #[cfg(not(target_os = "android"))]
    let mut state = State::default();
    let resumed = state.out.is_some();
    if resumed {
        // Servisin veya önceki ekranın sürdürdüğü oturumu göster.
        state.interacted = true;
        w.set_saved(true);
        w.set_online(true);
        w.set_account(state.account.as_str().into());
        state.refresh(&w);
    }
    let (store, storage_events, worker) = session::worker(platform.clone());
    let shutdown = store.clone();
    let _updates = update::setup(&w, platform.clone());
    let state = Rc::new(RefCell::new(state));
    let callback = || {
        let weak = w.as_weak();
        let s = state.clone();
        move || (weak.unwrap(), s.clone())
    };
    let ui = callback();
    w.on_login(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        if w.get_busy() {
            return;
        }
        s.interacted = true;
        let Some(jid) = address(&w.get_user()) else {
            w.set_info("XMPP adresini ad@sunucu.org biçiminde yaz.".into());
            return;
        };
        if w.get_password().is_empty() {
            w.set_info("Parolanı gir.".into());
            return;
        }
        let login = session::Login {
            user: jid.to_string(),
            server: w.get_host().trim().into(),
            password: w.get_password().to_string(),
        };
        w.set_account(jid.to_string().into());
        w.set_busy(true);
        w.set_info("".into());
        w.set_password("".into());
        s.connect(&login, false);
        if !std::mem::take(&mut s.restoring) {
            s.pending = Some(login);
        }
    });
    let ui = callback();
    w.on_open(move |id| {
        let (w, s) = ui();
        s.borrow_mut().select(&w, &id);
    });
    let ui = callback();
    let forget = store.clone();
    #[cfg(target_os = "android")]
    let context = platform.clone();
    w.on_cancel(move || {
        let (w, s) = ui();
        let logout = w.get_online() || !w.get_busy();
        s.borrow_mut().clear(&w);
        #[cfg(target_os = "android")]
        system::link(&context, false);
        if logout {
            w.set_user("".into());
            w.set_host("".into());
            w.set_advanced(false);
            w.set_forgetting(true);
            let _ = forget.send(session::Request::Forget);
        }
    });
    let ui = callback();
    w.on_send(move || {
        let (w, s) = ui();
        let Some(j) = address(&w.get_active()) else {
            return;
        };
        let body = w.get_draft().trim().to_owned();
        if body.is_empty() {
            return;
        }
        let s = s.borrow();
        if !s.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar gönder.".into());
        } else if s.send(&w, Cmd::Text(j, body)) {
            w.set_draft("".into());
        }
    });
    let ui = callback();
    w.on_join(move |target| {
        let (w, s) = ui();
        if target.trim().is_empty() {
            w.set_info("Grup adresini veya yeni grubun adını yaz.".into());
        } else if s.borrow().send(&w, Cmd::Join(target.trim().into())) {
            w.set_target("".into());
        }
    });
    let ui = callback();
    w.on_leave(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        let id = w.get_active();
        if let Some(room) = address(&id)
            && s.send(&w, Cmd::Leave(room))
        {
            s.select(&w, "");
            s.chats.retain(|c| c.id != id.as_str());
            s.refresh(&w);
        }
    });
    let ui = callback();
    w.on_invite(move |who| {
        let (w, s) = ui();
        let (Some(room), Some(who)) = (address(&w.get_active()), address(&who)) else {
            w.set_info("Davet edeceğin kişiyi ad@sunucu.org biçiminde yaz.".into());
            return;
        };
        if s.borrow().send(&w, Cmd::Invite(room, who)) {
            w.set_inviting(false);
        }
    });
    let ui = callback();
    w.on_fetch(move |url| {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        let busy = s
            .photos
            .iter()
            .any(|(u, shot)| *u == url.as_str() && !matches!(shot, Shot::Failed));
        if !busy && s.send(&w, Cmd::Fetch(url.to_string())) {
            s.shot(url.into(), Shot::Loading);
            s.refresh(&w);
        }
    });
    let ui = callback();
    let context = platform.clone();
    w.on_pick(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        if !s.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
            return;
        }
        s.photo_for = w.get_active().into();
        system::pick(&context);
    });
    #[cfg(target_os = "android")]
    {
        let context = platform.clone();
        w.on_exempt(move || system::exempt(&context));
    }
    let ui = callback();
    #[cfg(target_os = "android")]
    let context = platform.clone();
    shared::on_tick(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        let mut dirty = false;
        for event in storage_events.try_iter() {
            use session::Event;
            match event {
                Event::Loaded(Some(login)) => {
                    w.set_saved(true);
                    if !s.interacted
                        && w.get_user().is_empty()
                        && w.get_password().is_empty()
                        && w.get_host().is_empty()
                    {
                        s.restoring = true;
                        drop(s);
                        w.set_user(login.user.into());
                        w.set_advanced(!login.server.is_empty());
                        w.set_host(login.server.into());
                        w.set_password(login.password.into());
                        w.invoke_login();
                        return shared::wake();
                    }
                }
                Event::Loaded(None) => {}
                Event::Saved => w.set_saved(true),
                Event::Forgotten => {
                    w.set_saved(false);
                    w.set_forgetting(false);
                }
                Event::Failed(message) => {
                    w.set_forgetting(false);
                    w.set_saved(true);
                    w.set_info(message.into());
                }
            }
        }
        while let Some(rx) = s.updates.as_ref() {
            match rx.try_recv() {
                Ok(u) => {
                    if matches!(u, Update::Online) {
                        if let Some(login) = s.pending.take() {
                            let _ = store.send(session::Request::Save(login));
                        }
                        #[cfg(target_os = "android")]
                        system::link(&context, true);
                    }
                    s.update(&w, u);
                    dirty = true
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    s.update(&w, Update::Closed("Bağlantı sonlandı.".into()));
                    dirty = true;
                }
            }
        }
        for signal in shared::signals() {
            match signal {
                Signal::Open(id) => {
                    #[cfg(target_os = "linux")]
                    show(&w);
                    if !id.is_empty() && w.get_online() {
                        s.select(&w, &id);
                    }
                }
                Signal::Photo(Ok(data)) => {
                    let to: String = std::mem::take(&mut s.photo_for);
                    let to = address(&to);
                    if let Some(to) = to
                        && s.send(&w, Cmd::Photo(to, data))
                    {
                        w.set_sending(true);
                    }
                }
                Signal::Photo(Err(message)) => w.set_info(message.into()),
                #[cfg(target_os = "linux")]
                Signal::Quit => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
        #[cfg(target_os = "android")]
        if shared::visible() {
            w.set_restricted(system::restricted(&context));
        }
        let unread = s
            .chats
            .iter()
            .any(|c| c.unread > 0 && c.id == w.get_active().as_str());
        if dirty || unread {
            s.refresh(&w);
        }
    });
    shared::wake();
    #[cfg(feature = "preview")]
    preview(&w, &mut state.borrow_mut());
    #[cfg(target_os = "linux")]
    let result = desktop(&w);
    #[cfg(target_os = "android")]
    let result = w.run();
    shared::ui_closed();
    let _ = shutdown.send(session::Request::Shutdown);
    let _ = worker.join();
    #[cfg(target_os = "android")]
    {
        let mut state = state.borrow_mut();
        state.select(&w, "");
        let mut parked = PARKED.lock().unwrap();
        parked.ui = false;
        if w.get_online() {
            parked.state = Some(std::mem::take(&mut *state));
        }
    }
    result.unwrap();
}
#[cfg(target_os = "linux")]
fn show(w: &Turna) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = w.show();
    w.window().with_winit_window(|window| window.focus_window());
}
/// Oturum açıkken pencereyi kapatmak Turna'yı tepside çalışır bırakır.
#[cfg(target_os = "linux")]
fn desktop(w: &Turna) -> Result<(), slint::PlatformError> {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
    w.set_desktop(true);
    w.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
    w.window().on_winit_window_event(|_, event| {
        if let WindowEvent::Focused(focused) = event {
            shared::set_visible(focused == &true);
        }
        EventResult::Propagate
    });
    let weak = w.as_weak();
    let told = std::cell::Cell::new(false);
    w.window().on_close_requested(move || {
        let w = weak.unwrap();
        // Yeni sürüm kurulduysa kapanmak onun açılmasını sağlar.
        if !w.get_online() || w.get_installed() {
            let _ = slint::quit_event_loop();
        } else {
            shared::set_visible(false);
            if !told.replace(true) {
                system::notify(
                    "",
                    "Turna arka planda açık",
                    "Mesajların gelmeye devam eder. Kapatmak için tepsi menüsünü veya listedeki Kapat düğmesini kullan.",
                    false,
                );
            }
        }
        slint::CloseRequestResponse::HideWindow
    });
    let tray = Tray::new()?;
    tray.on_open(|| shared::signal(Signal::Open(String::new())));
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
    if !cfg!(feature = "preview") {
        tray.show()?;
    }
    w.show()?;
    slint::run_event_loop_until_quit()
}
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    use slint::android::android_activity::{MainEvent, PollEvent};
    let context = system::Context::activity(&app).unwrap();
    slint::android::init_with_event_listener(app, |event| match event {
        PollEvent::Main(MainEvent::Resume { .. }) => shared::set_visible(true),
        PollEvent::Main(MainEvent::Pause | MainEvent::Stop | MainEvent::Destroy) => {
            shared::set_visible(false)
        }
        _ => {}
    })
    .unwrap();
    run(context);
}
#[cfg(feature = "preview")]
fn preview(w: &Turna, s: &mut State) {
    let Ok(mode) = std::env::var("TURNA_PREVIEW") else {
        return;
    };
    let line = |chat: &str, sender: &str, text: &str, own: bool| {
        Update::Line(Line {
            chat: chat.into(),
            sender: sender.into(),
            text: text.into(),
            link: photo::link(text).unwrap_or_default(),
            own,
            time: chrono::Local::now().format("%H:%M").to_string(),
        })
    };
    if mode.contains("chat") || mode.contains("group") {
        w.set_online(true);
        w.set_desktop(true);
        w.set_account("deniz@example.org".into());
        s.linked = true;
        for (id, name, msg) in [
            ("efe", "Efe", "Fotoğrafları gönderdim."),
            ("defne", "Defne", "Yarın görüşürüz!"),
            ("ada", "Ada Yılmaz", "Göl kenarında buluşalım mı?"),
        ] {
            let jid = format!("{id}@example.org");
            s.update(w, Update::Contact(jid.clone(), name.into()));
            s.update(w, line(&jid, "", msg, false));
        }
        let ada = "ada@example.org";
        let mine = "Olur, gün batımından önce orada olurum.";
        s.update(w, line(ada, "", mine, true));
        s.update(
            w,
            line(
                ada,
                "",
                "Harika! Fotoğraf makineni de getir, geçen hafta burada turnalar vardı.",
                false,
            ),
        );
        let room = "kus-gozlemi@conference.example.org";
        let photo = "https://example.org/turna.jpg";
        s.update(
            w,
            Update::Group(room.into(), Some("Kuş gözlemi".into()), Some(4)),
        );
        s.update(w, Update::Joined(room.into(), true, false));
        s.update(w, line(room, "Efe", "Sabah sazlıkta kimler var?", false));
        s.update(w, line(room, "", "Ben altıda oradayım.", true));
        s.update(w, line(room, "Defne", photo, false));
        s.update(w, line(room, "Efe", "https://example.org/eski.jpg", false));
        let sky = image::RgbImage::from_fn(1200, 800, |x, y| {
            let wave = (x as f32 / 90.).sin() * 14. + 520.;
            if y as f32 > wave {
                image::Rgb([38, 96 + (y / 12) as u8, 104])
            } else {
                image::Rgb([246, 214 - (y / 8) as u8, 180 - (y / 10) as u8])
            }
        });
        s.update(
            w,
            Update::Photo(
                photo.into(),
                Some(Pixels::clone_from_slice(sky.as_raw(), 1200, 800)),
            ),
        );
        s.select(w, if mode.contains("group") { room } else { ada });
    }
    w.show().unwrap();
    if mode.contains("mobile") {
        w.window().set_size(slint::LogicalSize::new(380., 740.));
    }
    let weak = w.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(1200), move || {
        let image = weak.unwrap().window().take_snapshot().unwrap();
        let mut data = format!("P6\n{} {}\n255\n", image.width(), image.height()).into_bytes();
        for p in image.as_slice() {
            data.extend([p.r, p.g, p.b]);
        }
        std::fs::write("target/preview.ppm", data).unwrap();
        slint::quit_event_loop().unwrap();
    });
}
