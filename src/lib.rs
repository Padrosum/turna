#[cfg(target_os = "android")]
mod installer;
mod net;
mod session;
mod update;
use net::{Out, Update, address};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, rc::Rc, sync::mpsc::Receiver};
slint::slint! {#[edition = "1.19"] export {Turna, Peer, Entry} from "src/app.slint";}

#[derive(Default)]
struct Chat {
    id: String,
    name: String,
    unread: usize,
    lines: Vec<Entry>,
    draft: SharedString,
}
impl Chat {
    fn title(&self) -> String {
        if self.name.is_empty() {
            self.id.split('@').next().unwrap_or_default().into()
        } else {
            self.name.clone()
        }
    }
    fn peer(&self) -> Peer {
        let title = self.title();
        let preview = self
            .lines
            .last()
            .map(|m| {
                format!(
                    "{}{}",
                    if m.own { "Sen · " } else { "" },
                    m.body.lines().next().unwrap_or_default()
                )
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
                .map(|l| l.time.clone())
                .unwrap_or_default(),
        }
    }
}
#[derive(Default)]
struct State {
    pending: Option<session::Login>,
    restoring: bool,
    interacted: bool,
    chats: Vec<Chat>,
    out: Option<tokio::sync::mpsc::Sender<Out>>,
    updates: Option<Receiver<Update>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    Rc::new(VecModel::from(v)).into()
}
impl State {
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
    fn refresh(&self, w: &Turna) {
        w.set_people(model(self.chats.iter().map(Chat::peer).collect()));
        if let Some(c) = self.chats.iter().find(|c| c.id == w.get_active().as_str()) {
            w.set_person(c.title().into());
            w.set_scroll_end(false);
            w.set_lines(model(c.lines.clone()));
            w.set_scroll_end(true);
        }
    }
    fn select(&mut self, w: &Turna, id: &str) {
        if !w.get_active().is_empty() {
            self.chat(&w.get_active()).draft = w.get_draft();
        }
        w.set_info("".into());
        if id.is_empty() {
            w.set_active("".into());
            w.set_draft("".into());
            return;
        }
        let Some(j) = address(id) else {
            w.set_info("Adresi ad@sunucu.org biçiminde yaz.".into());
            return;
        };
        let key = j.to_string();
        let c = self.chat(&key);
        c.unread = 0;
        w.set_draft(c.draft.clone());
        w.set_target("".into());
        w.set_active(key.into());
        self.refresh(w);
    }
    fn clear(&mut self, w: &Turna) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        *self = Self {
            interacted: true,
            ..Self::default()
        };
        w.set_online(false);
        w.set_busy(false);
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
    fn update(&mut self, w: &Turna, u: Update) {
        match u {
            Update::Online => {
                w.set_busy(false);
                w.set_online(true);
            }
            Update::Contact(id, name) => self.chat(&id).name = name,
            Update::Line(id, text, own) => {
                let c = self.chat(&id);
                if !own && id != w.get_active().as_str() {
                    c.unread += 1;
                }
                c.lines.push(Entry {
                    body: text.into(),
                    own,
                    time: chrono::Local::now().format("%H:%M").to_string().into(),
                });
                if c.lines.len() > 500 {
                    c.lines.remove(0);
                }
                let pos = self.chats.iter().position(|c| c.id == id).unwrap();
                self.chats[..=pos].rotate_right(1);
            }
            Update::Failed(msg) => w.set_info(msg.into()),
            Update::Closed(msg) => {
                self.clear(w);
                w.set_info(msg.into());
            }
        }
    }
}

pub fn run(platform: update::Platform) {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    #[cfg(target_os = "linux")]
    if std::env::args().any(|s| matches!(s.as_str(), "--check-update" | "--verify-release")) {
        if let Err(e) = update::cli() {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    let w = Turna::new().unwrap();
    let (store, storage_events, worker) = session::worker(platform.clone());
    let shutdown = store.clone();
    let _updates = update::setup(&w, platform);
    let state = Rc::new(RefCell::new(State::default()));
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
        if !s.restoring {
            s.pending = Some(session::Login {
                user: jid.to_string(),
                server: w.get_host().trim().into(),
                password: w.get_password().to_string(),
            });
        }
        s.restoring = false;
        w.set_account(jid.to_string().into());
        w.set_busy(true);
        w.set_info("".into());
        let (out, rx) = tokio::sync::mpsc::channel(32);
        let (tx, updates) = std::sync::mpsc::channel();
        let (stop, cancel) = tokio::sync::oneshot::channel();
        s.out = Some(out);
        s.updates = Some(updates);
        s.stop = Some(stop);
        net::launch(
            jid,
            w.get_password().to_string(),
            w.get_host().trim().into(),
            rx,
            tx,
            cancel,
        );
        w.set_password("".into());
    });
    let ui = callback();
    w.on_open(move |id| {
        let (w, s) = ui();
        s.borrow_mut().select(&w, &id);
    });
    let ui = callback();
    let forget = store.clone();
    w.on_cancel(move || {
        let (w, s) = ui();
        let logout = w.get_online() || !w.get_busy();
        s.borrow_mut().clear(&w);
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
        if s.borrow()
            .out
            .as_ref()
            .is_some_and(|o| o.try_send((j, body)).is_ok())
        {
            w.set_draft("".into());
            w.set_info("".into());
        } else {
            w.set_info("Gönderilemedi. Tekrar dene.".into());
        }
    });
    let timer = slint::Timer::default();
    let ui = callback();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(110),
        move || {
            let (w, s) = ui();
            let mut s = s.borrow_mut();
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
                            return;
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
            let mut dirty = false;
            for _ in 0..128 {
                let Some(rx) = s.updates.as_ref() else { break };
                match rx.try_recv() {
                    Ok(u) => {
                        if matches!(u, Update::Online)
                            && let Some(login) = s.pending.take()
                        {
                            let _ = store.send(session::Request::Save(login));
                        }
                        s.update(&w, u);
                        dirty = true
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        s.update(&w, Update::Closed("Bağlantı sonlandı.".into()));
                        break;
                    }
                }
            }
            if dirty {
                s.refresh(&w);
            }
        },
    );
    #[cfg(feature = "preview")]
    preview(&w, &mut state.borrow_mut());
    let result = w.run();
    let _ = shutdown.send(session::Request::Shutdown);
    let _ = worker.join();
    result.unwrap();
}
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    slint::android::init(app.clone()).unwrap();
    run(app);
}
#[cfg(feature = "preview")]
fn preview(w: &Turna, s: &mut State) {
    let Ok(mode) = std::env::var("TURNA_PREVIEW") else {
        return;
    };
    if mode.contains("chat") {
        w.set_online(true);
        w.set_account("deniz@example.org".into());
        for (id, name, msg) in [
            ("efe", "Efe", "Fotoğrafları gönderdim."),
            ("defne", "Defne", "Yarın görüşürüz!"),
            ("ada", "Ada Yılmaz", "Göl kenarında buluşalım mı?"),
        ] {
            let jid = format!("{id}@example.org");
            s.update(w, Update::Contact(jid.clone(), name.into()));
            s.update(w, Update::Line(jid, msg.into(), false));
        }
        s.update(
            w,
            Update::Line(
                "ada@example.org".into(),
                "Olur, gün batımından önce orada olurum.".into(),
                true,
            ),
        );
        s.update(
            w,
            Update::Line(
                "ada@example.org".into(),
                "Harika! Fotoğraf makineni de getir, geçen hafta burada turnalar vardı.".into(),
                false,
            ),
        );
        s.select(w, "ada@example.org");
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
