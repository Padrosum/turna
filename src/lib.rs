mod call;
#[cfg(target_os = "android")]
mod installer;
mod lens;
mod net;
mod omemo;
mod people;
mod photo;
mod places;
mod ring;
mod session;
mod shared;
mod store;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "desktop.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;
mod talk;
mod update;
mod voice;
mod words;
use net::{Cmd, Line, Update, address};
use photo::Pixels;
use shared::Signal;
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::mpsc::Receiver};
use words::{say, tr};
slint::slint! {#[edition = "1.19"] export {Turna, Peer, Friend, Mate, Match, Spot, Member, Entry, Reaction, Tray, Spliced, Theme, Lang, Guest, Key, Ours} from "src/app.slint";}

/// Bellekte tutulan en çok fotoğraf ve ses. Eskisi yeniden istenince indirilir.
const PHOTOS: usize = 16;

thread_local! {
    /// Dil değişince metinleri yeniden sorduran işler: pencere ve tepsi.
    static SPOKEN: RefCell<Vec<Box<dyn Fn()>>> = RefCell::default();
}
/// Bileşenin metinlerini sözlüğe bağlar.
macro_rules! speak {
    ($w:expr) => {{
        let lang = $w.global::<Lang>();
        lang.on_look(|text, _| tr(&text).into());
        lang.on_put(|text, value, _| words::fill(&text, &[&value]).into());
        lang.set_turn(1);
        let weak = $w.as_weak();
        SPOKEN.with_borrow_mut(|all| {
            all.push(Box::new(move || {
                if let Some(w) = weak.upgrade() {
                    let lang = w.global::<Lang>();
                    lang.set_turn(lang.get_turn() + 1);
                }
            }))
        });
    }};
}
#[derive(Default)]
struct Chat {
    id: String,
    name: String,
    /// Bu ana kadarki mesajlar okundu.
    read: i64,
    /// Sunucuda daha eski mesaj var mı. Henüz sorulmadıysa boş.
    more: Option<bool>,
    /// Bu cihazda ekranda olmayan daha eski mesaj var.
    kept: bool,
    loading: bool,
    lines: Vec<Line>,
    draft: String,
    group: bool,
    joined: bool,
    members: usize,
    /// Kişi listesinde, onayımızı bekliyor, onayını bekliyoruz.
    listed: bool,
    asked: bool,
    waiting: bool,
    blocked: bool,
    pinned: bool,
    face: Option<photo::Face>,
    /// Grubun üyeleri ve bizim yetkimiz.
    crew: Vec<net::Mate>,
    rank: u8,
    /// 0 çevrimdışı veya bilinmiyor, 3 çevrimiçi.
    presence: u8,
    /// Şu an yazanlar ve son haberleri.
    typing: Vec<(String, std::time::Instant)>,
}
impl Chat {
    fn unread(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.unread && l.at > self.read)
            .count()
    }
    fn last(&self) -> i64 {
        self.lines.last().map_or(i64::MIN, |l| l.at)
    }
    fn title(&self) -> String {
        if self.name.is_empty() {
            self.id.split('@').next().unwrap_or_default().into()
        } else {
            self.name.clone()
        }
    }
    fn initial(&self) -> String {
        people::initial(&self.title())
    }
    fn detail(&self) -> String {
        if let Some(typers) = self.typers() {
            typers
        } else if self.group && self.joined {
            format!("{} · {}", words::count(self.members, "{} kişi"), self.id)
        } else if let Some(state) = self.state() {
            format!("{state} · {}", self.id)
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
                    format!("{} · ", tr("Sen"))
                } else if m.sender.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", m.sender)
                };
                let text = if m.gone {
                    tr("Mesaj silindi").to_owned()
                } else if m.link.is_empty() {
                    m.shown().lines().next().unwrap_or_default().to_owned()
                } else {
                    photo::label(&m.link).to_owned()
                };
                format!("{who}{text}")
            })
            .unwrap_or_else(|| self.id.clone());
        let preview = self.typers().unwrap_or(preview);
        Peer {
            id: self.id.clone().into(),
            initial: self.initial().into(),
            online: self.presence as i32,
            title: title.into(),
            preview: preview.into(),
            badge: match self.unread() {
                0 => SharedString::default(),
                n => n.to_string().into(),
            },
            time: self
                .lines
                .last()
                .map(|l| l.time.as_str().into())
                .unwrap_or_default(),
            group: self.group,
            face: people::image(&self.face),
            pinned: self.pinned,
        }
    }
}
/// Yalnız ad yazılınca giriş ekranında seçili sunucu kullanılır.
fn account(text: &str, home: &str) -> Option<tokio_xmpp::jid::BareJid> {
    let text = text.trim();
    if text.contains('@') {
        address(text)
    } else {
        address(&format!("{text}@{home}"))
    }
}
/// Davet bağlantısındaki kod (XEP-0445). Yalnız kod yazılmışsa kendisi.
fn invite(text: &str) -> &str {
    let text = text.trim();
    let code = text.split_once("preauth=").map_or(text, |(_, code)| code);
    code.split([';', '&', '#']).next().unwrap_or_default()
}
/// Önerilen sunucuların hepsinde geçerli bir ad ve makul bir parola.
fn check_new(name: &str, password: &str, again: &str) -> Result<(), &'static str> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-_".contains(c);
    if !(2..=32).contains(&name.len()) || !name.chars().all(plain) {
        Err("Ad 2-32 karakter olmalı. Küçük harf, rakam, nokta, tire ve alt çizgi kullan.")
    } else if password.chars().count() < 10 {
        Err("Parola en az 10 karakter olmalı.")
    } else if password != again {
        Err("Parolalar aynı değil.")
    } else {
        Ok(())
    }
}
/// Görünüm ayarları. Gizli bilgi taşımaz.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Look {
    /// 0 sistem, 1 aydınlık, 2 karanlık.
    mode: i32,
    accent: i32,
    scale: f32,
    /// Yazdığımız ve okuduğumuz karşı tarafa bildirilsin.
    telling: bool,
    /// Dil: 0 cihazın dili, 1 Türkçe, 2 İngilizce. Hiç seçilmediyse boş.
    tongue: Option<i32>,
}
impl Default for Look {
    fn default() -> Self {
        Self {
            mode: 0,
            accent: 0,
            scale: 1.,
            telling: true,
            tongue: None,
        }
    }
}
impl Look {
    fn load(platform: &update::Platform) -> Self {
        let read = || {
            let file = session::dir(platform)?.join("look.json");
            serde_json::from_slice(&std::fs::read(file).ok()?).ok()
        };
        read().unwrap_or_default()
    }
    /// Dil seçimi gelmeden önce kuranlar Türkçe kalır, yeni kurulum cihazın diline uyar.
    fn speak(&mut self, platform: &update::Platform) -> i32 {
        let old = || {
            let files = std::fs::read_dir(session::dir(platform)?).ok()?;
            let ours = |name: &str| {
                name == "look.json"
                    || name == "session.v1"
                    || name.ends_with(".omemo")
                    || name.ends_with(".db")
            };
            files
                .flatten()
                .find(|f| ours(&f.file_name().to_string_lossy()))
        };
        let choice = self.tongue.unwrap_or_else(|| old().is_some() as i32);
        if self.tongue.is_none() {
            self.tongue = Some(choice);
            self.save(platform);
        }
        words::choose(choice, &system::language());
        choice
    }
    fn save(&self, platform: &update::Platform) {
        let write = || -> Option<()> {
            let dir = session::dir(platform)?;
            std::fs::create_dir_all(&dir).ok()?;
            std::fs::write(dir.join("look.json"), serde_json::to_vec(self).ok()?).ok()
        };
        if write().is_none() {
            eprintln!("Turna: görünüm ayarı kaydedilemedi");
        }
    }
}
/// Fotoğrafın veya sesin durumu: iniyor, alınamadı veya hazır.
enum Shot {
    Loading,
    Failed,
    Ready(Pixels),
    Sound(net::Sound),
    /// İndirilenler'e kaydedildi, yeri.
    Saved(String),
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
    voice: voice::Voice,
    /// Sunucu mesaj geçmişini saklıyor.
    archive: bool,
    /// Kişi sohbetlerinin ilk yüklemeden eskisi de var.
    deeper: bool,
    /// Ekranda en son gösterilen sohbet ve son mesajı.
    shown: (String, i64),
    /// Kayıtlı hesabın adresi ve kasa anahtarı.
    vault: (String, String),
    /// Uçtan uca şifrelemesi belirlenmiş sohbetler.
    secure: HashMap<String, bool>,
    /// Yeni gruba seçilen kişiler.
    guests: Vec<String>,
    /// Yazdığımızın bildirildiği sohbet ve son tuşun zamanı.
    composing: Option<(String, std::time::Instant)>,
    /// Süren arama ve mikrofon iznini bekleyen iş.
    call: Option<net::Ring>,
    wanted: Option<Cmd>,
    /// Mesajlarda aramanın sonuçları ve sohbette açılacak olan.
    hits: Vec<net::Hit>,
    seek: Option<(String, i32)>,
    /// Geri yüklenmek üzere seçilen yedek.
    backup: Vec<u8>,
    /// Düzenlemeden önceki taslak.
    kept: String,
    /// Açık grup araması ve sunucunun üyeleri.
    search: places::Search,
    members: Vec<net::Member>,
    /// Kendi profil fotoğrafımız.
    face: Option<photo::Face>,
    out: Option<tokio::sync::mpsc::Sender<Cmd>>,
    updates: Option<Receiver<Update>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    Rc::new(VecModel::from(v)).into()
}
impl State {
    /// Ağ iş parçacığını başlatır. Arayüz olmadan da çalışır.
    fn connect(
        &mut self,
        login: &session::Login,
        patient: bool,
        saved: bool,
        create: Option<String>,
        dir: Option<std::path::PathBuf>,
    ) -> bool {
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
        shared::set_commands(out.clone());
        self.out = Some(out);
        self.updates = Some(updates);
        self.stop = Some(stop);
        let start = net::Start {
            jid,
            password: login.password.clone(),
            server: login.server.clone(),
            patient,
            saved,
            create,
            vault: dir.zip(login.secret()),
        };
        net::launch(start, rx, tx, cancel);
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
    fn entry(&self, m: &Line, secure: bool) -> Entry {
        let shot = self.photos.iter().find(|(url, _)| *url == m.link);
        let kind = (!m.link.is_empty()).then(|| photo::kind(&m.link));
        Entry {
            uid: m.uid,
            gone: m.gone,
            body: if m.gone {
                tr("Bu mesaj silindi").into()
            } else {
                m.shown().into()
            },
            emoji: only_emoji(&m.text),
            own: m.own,
            time: [
                (secure && !m.secure).then_some(tr("şifresiz")),
                Some(m.time.as_str()),
                (m.edited && !m.gone).then_some(tr("düzenlendi")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
            editable: m.own && !m.gone && !m.call && m.link.is_empty(),
            call: m.call,
            quote_who: m
                .quote
                .as_ref()
                .map(|q| q.0.as_str().into())
                .unwrap_or_default(),
            quote: m
                .quote
                .as_ref()
                .map(|q| q.1.as_str().into())
                .unwrap_or_default(),
            mine: m.mine.as_str().into(),
            reactions: model(
                m.reactions
                    .iter()
                    .map(|(emoji, count)| Reaction {
                        emoji: emoji.into(),
                        count: *count as i32,
                    })
                    .collect(),
            ),
            sender: if m.own {
                SharedString::default()
            } else {
                m.sender.as_str().into()
            },
            link: m.link.as_str().into(),
            voice: kind == Some(photo::Kind::Voice),
            file: match kind {
                Some(photo::Kind::File) => photo::name(&m.link).into(),
                _ => SharedString::default(),
            },
            photo: match shot {
                Some((_, Shot::Ready(pixels))) => Image::from_rgb8(pixels.clone()),
                _ => Image::default(),
            },
            status: match shot {
                None if kind == Some(photo::Kind::Voice) => tr("Sesli mesaj").into(),
                None if kind == Some(photo::Kind::File) => tr("İndir").into(),
                Some((_, Shot::Saved(_))) if photo::opens(&photo::name(&m.link)).is_some() => {
                    tr("İndirildi · Aç").into()
                }
                Some((_, Shot::Saved(_))) => tr("İndirilenler klasöründe").into(),
                None => tr("Fotoğrafı göster").into(),
                Some((_, Shot::Loading)) => tr("Yükleniyor…").into(),
                Some((_, Shot::Failed)) => tr("Alınamadı. Tekrar dene").into(),
                Some((_, Shot::Ready(_))) => "".into(),
                Some((_, Shot::Sound(data))) => match voice::length(data) {
                    Some(ms) => voice::clock(ms).into(),
                    None => tr("Sesli mesaj").into(),
                },
            },
        }
    }
    fn refresh(&mut self, w: &Turna) {
        let active = w.get_active();
        if shared::visible()
            && let Some(c) = self
                .chats
                .iter_mut()
                .find(|c| c.id == active.as_str() && c.unread() > 0)
        {
            c.read = c.last();
            system::clear(&c.id);
            if let Some(out) = &self.out {
                let _ = out.try_send(Cmd::Read(c.id.clone(), w.get_telling()));
            }
        }
        self.voice.show(w);
        self.show_call(w);
        self.pulse(w);
        w.set_linked(self.linked);
        self.show_lists(w);
        self.show_person(w);
        self.show_me(w);
        if let Some(c) = self.chats.iter().find(|c| c.id == active.as_str()) {
            w.set_person(c.title().into());
            w.set_detail(c.detail().into());
            w.set_group(c.group);
            // Bağlanırken gruplara kendiliğinden girilir, düğme o arada çıkmasın.
            w.set_joined(!c.group || c.joined || !self.linked);
            w.set_older(self.more(c));
            w.set_loading(c.loading);
            w.set_archive(self.archive);
            let secure = self.secure.get(&c.id) == Some(&true);
            w.set_secure(secure);
            let mut lines = c
                .lines
                .iter()
                .map(|m| self.entry(m, secure))
                .collect::<Vec<_>>();
            // Durum yalnız ulaştığı son mesajda yazar, öncekiler için de geçerlidir.
            let mut best = 0;
            for (line, m) in lines.iter_mut().zip(&c.lines).rev() {
                if m.own && !m.gone && m.tick > best {
                    best = m.tick;
                    let state = if best == 2 {
                        tr("Okundu")
                    } else {
                        tr("İletildi")
                    };
                    line.time = format!("{} · {state}", line.time).into();
                }
            }
            w.set_lines(model(lines));
            // Eski mesajlar yüklenince yerinde kal, yeni mesajda sona in.
            let shown = (c.id.clone(), c.last());
            if shown != self.shown {
                w.set_bottom(w.get_bottom().wrapping_add(1));
                self.shown = shown;
            }
            self.seek_to(w);
        }
    }
    fn more(&self, c: &Chat) -> bool {
        let server = || c.more.unwrap_or(self.archive && (c.group || self.deeper));
        (c.kept || (self.linked && server())) && c.lines.len() < 1900
    }
    fn older(&mut self, id: &str) {
        let Some(c) = self.chats.iter().find(|c| c.id == id) else {
            return;
        };
        if c.loading || !self.more(c) {
            return;
        }
        let sent = self
            .out
            .as_ref()
            .is_some_and(|o| o.try_send(Cmd::Older(id.into())).is_ok());
        self.chat(id).loading = sent;
    }
    /// Kişi listesi ve elle eklenen davetliler.
    fn show_guests(&self, w: &Turna) {
        let known = self
            .chats
            .iter()
            .filter(|c| !c.group && !c.asked && !c.blocked && c.id != self.account);
        let mut list = known.map(|c| (c.id.clone(), c.title())).collect::<Vec<_>>();
        for id in &self.guests {
            if !list.iter().any(|(known, _)| known == id) {
                list.push((id.clone(), id.clone()));
            }
        }
        let list = list.into_iter().map(|(id, title)| Guest {
            chosen: self.guests.contains(&id),
            id: id.into(),
            title: title.into(),
        });
        w.set_guests(model(list.collect()));
    }
    fn select(&mut self, w: &Turna, id: &str) {
        self.hush();
        self.drop_about(w);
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
        w.set_seek(0);
        self.seek = None;
        w.set_inviting(false);
        w.set_leaving(false);
        w.set_picking(false);
        w.set_page("".into());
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
        let empty = c.lines.is_empty();
        w.set_draft(c.draft.as_str().into());
        if empty {
            self.older(&key);
        }
        if let Some(out) = &self.out {
            let _ = out.try_send(Cmd::Peek(j));
        }
        w.set_target("".into());
        w.set_target_heard("".into());
        w.set_active(key.as_str().into());
        shared::set_chat(&key);
        system::clear(&key);
        self.recall_photos(&key);
        self.refresh(w);
    }
    fn clear(&mut self, w: &Turna) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        for c in &self.chats {
            system::clear(&c.id);
        }
        self.voice.end();
        let voice = std::mem::take(&mut self.voice);
        *self = Self {
            voice,
            interacted: true,
            vault: std::mem::take(&mut self.vault),
            ..Self::default()
        };
        shared::set_chat("");
        w.set_online(false);
        w.set_busy(false);
        w.set_sending(false);
        w.set_about(0);
        w.set_about_edit(false);
        w.set_pulse(false);
        w.set_viewing(false);
        w.set_page("".into());
        w.set_call_stage(0);
        w.set_admin(false);
        w.set_can_invite(false);
        w.set_members(model(vec![]));
        w.set_spots(model(vec![]));
        w.set_spots_more(false);
        w.set_seeking(0);
        w.set_place_query("".into());
        w.set_place_heard("".into());
        w.set_password("".into());
        w.set_account("".into());
        w.set_active("".into());
        w.set_info("".into());
        w.set_target("".into());
        w.set_target_heard("".into());
        w.set_draft("".into());
        w.set_person("".into());
        w.set_query("".into());
        w.set_query_heard("".into());
        w.set_tab(0);
        w.set_backup_busy(false);
        w.set_backup_password("".into());
        w.set_backup_again("".into());
        w.set_spare_code("".into());
        w.set_spare_entry("".into());
        w.set_spare_found("".into());
        w.set_spare_returning(false);
        w.set_friends(Default::default());
        w.set_hits(Default::default());
        w.set_people(Default::default());
        w.set_lines(Default::default());
    }
    fn shot(&mut self, url: String, shot: Shot) {
        self.photos.retain(|(u, _)| *u != url);
        self.photos.push((url, shot));
        // Kaydedilmiş dosyanın yalnız yeri tutulur, yer kaplamaz.
        let heavy = |(_, shot): &&(String, Shot)| !matches!(shot, Shot::Saved(_));
        if self.photos.iter().filter(heavy).count() > PHOTOS {
            let first = self.photos.iter().position(|p| heavy(&p));
            self.photos.remove(first.unwrap());
        }
    }
    fn sound(&self, url: &str) -> Option<net::Sound> {
        self.photos.iter().find_map(|(u, shot)| match shot {
            Shot::Sound(data) if u == url => Some(data.clone()),
            _ => None,
        })
    }
    fn fetch(&mut self, w: &Turna, url: &str) {
        let mut shots = self.photos.iter();
        let busy = shots.any(|(u, shot)| u == url && !matches!(shot, Shot::Failed));
        if !busy && self.send(w, Cmd::Fetch(url.into())) {
            self.shot(url.into(), Shot::Loading);
            self.refresh(w);
        }
    }
    /// Dosyayı İndirilenler'e kaydeder, kaydedilmişse açar.
    fn save(&mut self, w: &Turna, url: &str, app: &update::Platform) {
        let name = photo::name(url);
        let shot = self.photos.iter().find(|(u, _)| u == url);
        match shot.map(|(_, shot)| shot) {
            Some(Shot::Loading) => return,
            Some(Shot::Saved(place)) => {
                if let Some(mime) = photo::opens(&name)
                    && !system::open_file(app, place, mime)
                {
                    w.set_info("Bu dosyayı açacak bir uygulama bulunamadı.".into());
                }
                return;
            }
            _ => {}
        }
        w.set_info("".into());
        self.shot(url.into(), Shot::Loading);
        let (url, app) = (url.to_owned(), app.clone());
        std::thread::spawn(move || {
            let data = photo::download(&url).map_err(|e| eprintln!("Turna: dosya inmedi: {e}"));
            let place = data.ok().and_then(|d| system::save(&app, &name, &d));
            shared::signal(shared::Signal::Saved(url, place));
        });
        self.refresh(w);
    }
    /// Dosya gönderilebiliyorsa seçim için sohbeti hatırlar.
    fn picks(&mut self, w: &Turna) -> bool {
        if !self.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
            return false;
        }
        self.photo_for = w.get_active().into();
        true
    }
    fn update(&mut self, w: &Turna, u: Update) {
        match u {
            Update::Online | Update::Opened => {
                w.set_busy(false);
                w.set_online(true);
            }
            Update::Link(linked) => {
                self.linked = linked;
                if !linked {
                    self.composing = None;
                    for c in &mut self.chats {
                        c.loading = false;
                        c.typing.clear();
                        c.presence = 0;
                    }
                }
            }
            Update::Archive(more) => {
                self.archive = true;
                self.deeper = more;
            }
            Update::Older(id, more) => {
                let c = self.chat(&id);
                c.loading = false;
                c.more = Some(more);
            }
            Update::Read(id, at) => {
                let c = self.chat(&id);
                c.read = c.read.max(at);
            }
            Update::Left(id) => {
                if w.get_active() == id.as_str() {
                    self.select(w, "");
                    w.set_notice("Bu gruptan başka bir cihazında ayrıldın.".into());
                    w.set_info(w.get_notice());
                }
                self.chats.retain(|c| c.id != id);
            }
            Update::Contact(id, name, waiting) => {
                let c = self.chat(&id);
                (c.name, c.listed, c.waiting) = (name, true, waiting);
            }
            Update::Unlisted(id) => {
                let c = self.chat(&id);
                (c.listed, c.waiting, c.presence) = (false, false, 0);
                c.name.clear();
            }
            Update::Asked(id, on) => self.chat(&id).asked = on,
            Update::Blocked(id, on) => {
                let c = self.chat(&id);
                c.blocked = on;
                if on {
                    c.presence = 0;
                    c.typing.clear();
                }
            }
            Update::Pinned(id, on) => {
                self.chat(&id).pinned = on;
                self.chats.sort_by_key(Chat::place);
            }
            Update::Face(id, face) if id == self.account => self.face = face,
            Update::Face(id, face) => self.chat(&id).face = face,
            Update::Places(query, found, more) => self.places(w, &query, found, more),
            Update::Near(query, all) => self.near(w, &query, all),
            Update::Admin(admin, invites) => {
                w.set_admin(admin);
                w.set_can_invite(invites);
            }
            Update::Members(all) => {
                self.members = all;
                self.show_members(w);
            }
            Update::Invitation(link) => w.set_invitation(link.into()),
            Update::Password(who, password) => {
                w.set_password_for(who.into());
                w.set_new_password(password.into());
            }
            Update::Crew(id, rank, crew) => {
                let c = self.chat(&id);
                (c.rank, c.crew) = (rank, crew);
            }
            Update::Presence(id, state) => self.chat(&id).presence = state,
            Update::Past(id, lines, more) => {
                self.past(&id, lines, more);
                if w.get_active() == id.as_str() {
                    self.recall_photos(&id);
                }
            }
            Update::Found(query, hits) => self.found(w, &query, hits),
            Update::Cleared(id) => self.clear_lines(&id),
            Update::Pruned(until) => {
                for c in &mut self.chats {
                    c.lines.retain(|l| l.at >= until);
                }
            }
            Update::Keeping(days) => self.keeping(w, days),
            Update::Backup(data) => self.backup_event(w, data),
            Update::Reset => {
                for c in &mut self.chats {
                    c.lines.clear();
                }
            }
            Update::Restored(result) => self.restored(w, result),
            Update::Spare(shown) => self.spare(w, shown),
            Update::SpareBack(result) => self.spare_back(w, result),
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
                if !joined {
                    c.crew.clear();
                    c.rank = 0;
                }
                if open {
                    self.select(w, &id);
                }
            }
            Update::Invited(id, by) => {
                let c = self.chat(&id);
                c.group = true;
                c.joined = false;
                self.line(Line {
                    uid: -1,
                    chat: id,
                    text: say!("{} seni bu gruba davet etti.", by),
                    unread: true,
                    // Davet sunucu bilgisidir, şifresiz mesaj gibi işaretlenmez.
                    secure: true,
                    at: chrono::Local::now().timestamp_millis(),
                    time: net::clock(chrono::Local::now()),
                    ..Default::default()
                });
            }
            Update::Line(line) => {
                if !line.own {
                    self.typing(&line.chat, &line.sender, false);
                }
                self.line(line);
            }
            Update::Typing(id, sender, on) => self.typing(&id, &sender, on),
            Update::Edited(id, uid, text, link) => {
                if let Some(line) = self.known(&id, uid) {
                    line.text = text;
                    line.link = link;
                    line.edited = true;
                }
            }
            Update::Reacted(id, uid, all, mine) => {
                if let Some(line) = self.known(&id, uid) {
                    line.reactions = all;
                    line.mine = mine;
                }
            }
            Update::Ticked(id, uid, tick) => {
                if let Some(line) = self.known(&id, uid) {
                    line.tick = tick;
                }
            }
            Update::Photo(url, pixels) => {
                self.shot(url, pixels.map_or(Shot::Failed, Shot::Ready));
            }
            Update::Voice(url, Some(sound)) => {
                self.voice_ready(&url, &sound);
                self.shot(url, Shot::Sound(sound));
            }
            Update::Voice(url, None) => self.shot(url, Shot::Failed),
            Update::Secure(id, on) => {
                self.secure.insert(id, on);
            }
            Update::Keys(id, mine, prints) => {
                if w.get_active() == id.as_str() {
                    w.set_own_print(omemo::pretty(&mine).into());
                    w.set_keys(model(prints.into_iter().map(key).collect()));
                }
            }
            Update::Erased(id, uid, note) => {
                if w.get_about() == uid {
                    self.drop_about(w);
                }
                let c = self.chat(&id);
                let Some(at) = c.lines.iter().position(|l| l.uid == uid) else {
                    return;
                };
                let line = &mut c.lines[at];
                let link = std::mem::take(&mut line.link);
                line.text.clear();
                line.gone = true;
                line.quote = None;
                line.reactions.clear();
                line.unread = false;
                if !note {
                    c.lines.remove(at);
                }
                if !link.is_empty() {
                    self.voice.forget(&link);
                }
                self.photos
                    .retain(|(url, _)| link.is_empty() || *url != link);
            }
            Update::Unsent(id, text) => {
                if w.get_active() == id.as_str() && w.get_draft().is_empty() {
                    w.set_draft(text.into());
                } else {
                    let c = self.chat(&id);
                    if c.draft.is_empty() {
                        c.draft = text;
                    }
                }
            }
            Update::Call(call) => self.call = call,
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
    /// Ekranda duran mesaj.
    fn known(&mut self, chat: &str, uid: i32) -> Option<&mut Line> {
        let c = self.chats.iter_mut().find(|c| c.id == chat)?;
        c.lines.iter_mut().find(|l| l.uid == uid)
    }
    fn line(&mut self, line: Line) {
        let c = self.chat(&line.chat);
        if line.own {
            // Yanıt yazılan sohbet, hangi cihazdan olursa olsun okunmuştur.
            c.read = c.read.max(line.at);
        }
        let pos = c.lines.partition_point(|l| l.at <= line.at);
        c.lines.insert(pos, line);
        if c.lines.len() > 2000 {
            c.lines.remove(0);
        }
        self.chats.sort_by_key(Chat::place);
    }
}

fn key(print: net::Print) -> Key {
    use omemo::Trust::*;
    Key {
        who: print.who.into(),
        text: omemo::pretty(&print.print).into(),
        id: print.print.into(),
        state: match (print.trust, print.trusted) {
            (Some(Verified), _) => 2,
            (Some(Denied), _) => 0,
            (None, true) => 1,
            (None, false) => 3,
        },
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
    let Ok(Some(mut login)) = session::load(context) else {
        return false;
    };
    if login.ensure_key() && session::save(context, &login).is_err() {
        login.key.clear();
    }
    let mut state = State::default();
    let started = state.connect(&login, true, true, None, session::dir(context));
    if started {
        parked.state = Some(state);
    }
    started
}

pub fn run(platform: update::Platform) {
    #[allow(deprecated)]
    let _ = tokio_xmpp::rustls::crypto::ring::default_provider().install_default();
    #[cfg(not(target_os = "android"))]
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
        #[cfg(windows)]
        update::sweep();
    }
    let w = Turna::new().unwrap();
    color_emoji();
    let mut look = Look::load(&platform);
    let tongue = look.speak(&platform);
    w.global::<Lang>().set_choice(tongue);
    speak!(w);
    #[cfg(not(target_os = "android"))]
    w.global::<Theme>().set_emoji(
        if cfg!(windows) {
            "Segoe UI Emoji"
        } else {
            "Noto Color Emoji"
        }
        .into(),
    );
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
    w.set_scale_step(if look.scale < 1. {
        0
    } else if look.scale < 1.1 {
        1
    } else if look.scale < 1.25 {
        2
    } else {
        3
    });
    w.set_telling(look.telling);
    let theme = w.global::<Theme>();
    theme.set_accent(look.accent);
    theme.set_scale(look.scale);
    if look.mode != 0 {
        theme.invoke_apply(look.mode);
    }
    let weak = w.as_weak();
    let context = platform.clone();
    let spoken = std::cell::Cell::new(words::english());
    w.on_look_changed(move || {
        let w = weak.unwrap();
        let theme = w.global::<Theme>();
        let look = Look {
            mode: theme.get_mode(),
            accent: theme.get_accent(),
            scale: theme.get_scale(),
            telling: w.get_telling(),
            tongue: Some(w.global::<Lang>().get_choice()),
        };
        look.save(&context);
        words::choose(look.tongue.unwrap_or(0), &system::language());
        if words::english() != spoken.replace(words::english()) {
            SPOKEN.with_borrow(|all| all.iter().for_each(|f| f()));
            shared::signal(Signal::Spoken);
        }
    });
    let (store, storage_events, worker) = session::worker(platform.clone());
    let shutdown = store.clone();
    let _updates = update::setup(&w, platform.clone());
    state.voice.app = Some(platform.clone());
    let state = Rc::new(RefCell::new(state));
    let callback = || {
        let weak = w.as_weak();
        let s = state.clone();
        move || (weak.unwrap(), s.clone())
    };
    let ui = callback();
    let context = platform.clone();
    w.on_login(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        if w.get_busy() {
            return;
        }
        s.interacted = true;
        let Some(jid) = account(&w.get_user(), &w.get_provider()) else {
            w.set_info("Kullanıcı adını veya ad@sunucu.org biçiminde adresini yaz.".into());
            return;
        };
        if w.get_password().is_empty() {
            w.set_info("Parolanı gir.".into());
            return;
        }
        let create =
            (w.get_creating() && !s.restoring).then(|| invite(&w.get_invite_code()).to_owned());
        if create.is_some() {
            let name = jid.node().map(|n| n.as_str()).unwrap_or_default();
            let again = w.get_password_again();
            if let Err(e) = check_new(name, &w.get_password(), &again) {
                w.set_info(e.into());
                return;
            }
            let ours = w.global::<Ours>().get_host() == jid.domain().as_str();
            if ours && create.as_deref() == Some("") {
                w.set_info(
                    "Davet bağlantısını yapıştır. Davetin yoksa TurnaChat yöneticisinden iste."
                        .into(),
                );
                return;
            }
        }
        w.set_password_again("".into());
        let mut login = session::Login {
            user: jid.to_string(),
            server: w.get_host().trim().into(),
            password: w.get_password().to_string(),
            key: String::new(),
        };
        if s.vault.0 == login.user {
            login.key = s.vault.1.clone();
        }
        let fresh = login.ensure_key();
        s.vault = (login.user.clone(), login.key.clone());
        w.set_account(jid.to_string().into());
        w.set_busy(true);
        w.set_info("".into());
        w.set_password("".into());
        let saved = std::mem::take(&mut s.restoring);
        s.connect(
            &login,
            false,
            saved && !fresh,
            create,
            session::dir(&context),
        );
        if !saved || fresh {
            s.pending = Some(login);
        }
    });
    let ui = callback();
    let context = platform.clone();
    w.on_browse(move |url| {
        if !system::browse(&context, &url) {
            ui().0
                .set_info(say!("Tarayıcı açılamadı. Adres: {}", url).into());
        }
    });
    let ui = callback();
    w.on_open(move |id| {
        let (w, s) = ui();
        s.borrow_mut().select(&w, &id);
    });
    let ui = callback();
    let forget = store.clone();
    let context = platform.clone();
    w.on_cancel(move || {
        let (w, s) = ui();
        let logout = w.get_online() || !w.get_busy();
        if logout {
            // Açık oturum bu cihazı sunucudaki listeden de kaldırır.
            let mut s = s.borrow_mut();
            if let (Some(out), Some(stop)) = (s.out.take(), s.stop.take()) {
                let _ = out.try_send(Cmd::Forget(stop));
            }
            s.vault = Default::default();
            if let Some(dir) = session::dir(&context) {
                omemo::wipe(&dir);
            }
        }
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
        let mut s = s.borrow_mut();
        let cmd = match (w.get_about(), w.get_about_edit()) {
            (0, _) => Cmd::Text(j, body),
            (uid, false) => Cmd::Reply(j, body, uid),
            (uid, true) => Cmd::Edit(j, body, uid),
        };
        if !s.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar gönder.".into());
        } else if s.send(&w, cmd) {
            // Mesaj "yazıyor"u da bitirir.
            s.composing = None;
            s.rewrite(&w, "");
            s.drop_about(&w);
        }
    });
    let ui = callback();
    w.on_join(move |target| {
        let (w, s) = ui();
        if target.trim().is_empty() {
            w.set_info("Grup adresini veya yeni grubun adını yaz.".into());
        } else if s.borrow().send(&w, Cmd::Join(target.trim().into())) {
            w.set_target("".into());
            w.set_target_heard("".into());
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
    let context = platform.clone();
    w.on_fetch(move |url| {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        if photo::kind(&url) == photo::Kind::File {
            s.save(&w, &url, &context);
        } else {
            s.fetch(&w, &url);
        }
    });
    let ui = callback();
    w.on_listen(move |url| {
        let (w, s) = ui();
        s.borrow_mut().listen(&w, &url);
    });
    let ui = callback();
    w.on_dial(move |video| {
        let (w, s) = ui();
        s.borrow_mut().dial(&w, video);
    });
    let ui = callback();
    w.on_pick_up(move |video| {
        let (w, s) = ui();
        s.borrow_mut().pick_up(&w, video);
    });
    let ui = callback();
    w.on_camera(move |on| {
        let (w, s) = ui();
        s.borrow_mut().camera(&w, on);
    });
    let ui = callback();
    w.on_flip(move || {
        let (w, s) = ui();
        s.borrow().send(&w, Cmd::Flip);
    });
    let ui = callback();
    shared::on_paint(move || {
        let (w, s) = ui();
        s.borrow().show_faces(&w);
    });
    w.on_hang_up(shared::hang_up);
    let ui = callback();
    w.on_mute(move |on| {
        let (w, s) = ui();
        s.borrow().send(&w, Cmd::Mute(on));
    });
    let ui = callback();
    w.on_call_tick(move || {
        let (w, s) = ui();
        s.borrow().show_call(&w);
    });
    #[cfg(target_os = "android")]
    w.on_loud(|on| system::loud(on));
    let ui = callback();
    w.on_record(move || {
        let (w, s) = ui();
        s.borrow_mut().record(&w);
    });
    let ui = callback();
    w.on_record_stop(move || {
        let (w, s) = ui();
        s.borrow_mut().record_stop(&w);
    });
    let ui = callback();
    w.on_record_send(move || {
        let (w, s) = ui();
        s.borrow_mut().record_send(&w);
    });
    let ui = callback();
    w.on_record_drop(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        s.voice.drop_take();
        s.voice.show(&w);
    });
    let ui = callback();
    w.on_voice_tick(move || {
        let (w, s) = ui();
        s.borrow_mut().voice.show(&w);
    });
    let ui = callback();
    w.on_new_group(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        s.guests.clear();
        s.show_guests(&w);
        w.set_group_name("".into());
        w.set_info("".into());
        w.set_page("group".into());
    });
    let ui = callback();
    w.on_toggle_guest(move |id| {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        let Some(jid) = address(&id) else {
            w.set_info("Kişiyi ad@sunucu.org biçiminde yaz.".into());
            return;
        };
        w.set_info("".into());
        let id = jid.to_string();
        if s.guests.contains(&id) {
            s.guests.retain(|g| *g != id);
        } else {
            s.guests.push(id);
        }
        s.show_guests(&w);
    });
    let ui = callback();
    w.on_create(move |secure| {
        let (w, s) = ui();
        let s = s.borrow();
        let name = w.get_group_name().trim().to_owned();
        if name.is_empty() {
            w.set_info("Gruba bir ad ver.".into());
        } else if !s.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
        } else {
            let guests = s.guests.iter().filter_map(|g| address(g)).collect();
            if s.send(&w, Cmd::Create(name, guests, secure)) {
                w.set_page("".into());
            }
        }
    });
    let ui = callback();
    w.on_erase(move |uid, everyone| {
        let (w, s) = ui();
        let s = s.borrow();
        if everyone && !s.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
            return;
        }
        s.send(&w, Cmd::Erase(w.get_active().into(), uid, everyone));
    });
    let ui = callback();
    w.on_begin_about(move |uid, edit| {
        let (w, s) = ui();
        s.borrow_mut().begin_about(&w, uid, edit);
    });
    let ui = callback();
    w.on_drop_about(move || {
        let (w, s) = ui();
        s.borrow_mut().drop_about(&w);
    });
    let ui = callback();
    w.on_react(move |uid, emoji| {
        let (w, s) = ui();
        let s = s.borrow();
        if s.linked {
            s.send(&w, Cmd::React(w.get_active().into(), uid, emoji.into()));
        } else {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
        }
    });
    let ui = callback();
    w.on_typed(move || {
        let (w, s) = ui();
        s.borrow_mut().typed(&w);
    });
    let ui = callback();
    w.on_typing_tick(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        if s.typing_tick(&w) {
            s.refresh(&w);
        }
    });
    let ui = callback();
    w.on_set_secure(move |on| {
        let (w, s) = ui();
        let id = w.get_active().to_string();
        let s = s.borrow();
        if s.send(&w, Cmd::Secure(id.clone(), on)) {
            s.send(&w, Cmd::Keys(id));
        }
    });
    let ui = callback();
    w.on_show_keys(move || {
        let (w, s) = ui();
        w.set_keys(Default::default());
        if s.borrow().send(&w, Cmd::Keys(w.get_active().into())) {
            w.set_page("keys".into());
        }
    });
    let ui = callback();
    w.on_trust(move |print, state| {
        let (w, s) = ui();
        let trust = match state {
            0 => Some(omemo::Trust::Denied),
            2 => Some(omemo::Trust::Verified),
            _ => None,
        };
        s.borrow().send(&w, Cmd::Trust(print.into(), trust));
    });
    people::setup(&w, &state, &platform);
    places::setup(&w, &state);
    let ui = callback();
    w.on_load_older(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        s.older(&w.get_active());
        s.refresh(&w);
    });
    w.on_splice(|text, at, add| {
        let at = text.floor_char_boundary(at.max(0) as usize);
        Spliced {
            text: format!("{}{add}{}", &text[..at], &text[at..]).into(),
            at: (at + add.len()) as i32,
        }
    });
    let ui = callback();
    let context = platform.clone();
    w.on_pick(move || {
        let (w, s) = ui();
        if s.borrow_mut().picks(&w) {
            system::pick(&context);
        }
    });
    let ui = callback();
    let context = platform.clone();
    w.on_pick_file(move || {
        let (w, s) = ui();
        if s.borrow_mut().picks(&w) {
            system::pick_file(&context);
        }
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
                    if s.vault.0.is_empty() {
                        s.vault = (login.user.clone(), login.key.clone());
                    }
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
                    if matches!(u, Update::Online)
                        && let Some(login) = s.pending.take()
                    {
                        let _ = store.send(session::Request::Save(login));
                    }
                    #[cfg(target_os = "android")]
                    if matches!(u, Update::Online | Update::Opened) {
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
                Signal::Spoken => {
                    if !w.get_checking() && !w.get_installed() && w.get_apk().is_empty() {
                        w.set_release_text(update::idle().into());
                    }
                    dirty = true;
                }
                Signal::Open(id) => {
                    #[cfg(not(target_os = "android"))]
                    show(&w);
                    if !id.is_empty() && w.get_online() {
                        s.select(&w, &id);
                    }
                }
                Signal::Photo(Ok(data)) => {
                    let to: String = std::mem::take(&mut s.photo_for);
                    if to == people::FACE {
                        s.send(&w, Cmd::Face(Some(data)));
                        continue;
                    }
                    let to = address(&to);
                    if let Some(to) = to
                        && s.send(&w, Cmd::Photo(to, data))
                    {
                        w.set_sending(true);
                    }
                }
                Signal::Photo(Err(message)) => w.set_info(message.into()),
                Signal::Audio(audio) => s.audio(&w, audio),
                Signal::Mic(allowed) => s.mic_answer(&w, allowed),
                Signal::PickUp(chat) => {
                    #[cfg(not(target_os = "android"))]
                    show(&w);
                    if w.get_online() {
                        s.picked(&w, &chat);
                    }
                }
                Signal::CallSound(message) => {
                    w.set_info(message.into());
                    s.show_call(&w);
                }
                Signal::BackupSaved(name) => s.backup_saved(&w, name),
                Signal::File(Ok((name, data))) if s.photo_for == people::BACKUP => {
                    s.photo_for.clear();
                    s.backup_picked(&w, name, data);
                }
                Signal::File(Ok((name, data))) => {
                    let to = address(&std::mem::take(&mut s.photo_for));
                    if let Some(to) = to
                        && s.send(&w, Cmd::File(to, name, data))
                    {
                        w.set_sending(true);
                    }
                }
                Signal::File(Err(message)) => w.set_info(message.into()),
                Signal::Saved(url, place) => {
                    if place.is_none() {
                        w.set_info(
                            "Dosya indirilemedi. Bağlantını ve boş alanını kontrol et.".into(),
                        );
                    }
                    // Oturum bu arada kapandıysa kayıt boşta kalmasın.
                    if s.photos.iter().any(|(u, _)| *u == url) {
                        s.shot(url, place.map_or(Shot::Failed, Shot::Saved));
                        dirty = true;
                    }
                }
                #[cfg(not(target_os = "android"))]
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
            .any(|c| c.id == w.get_active().as_str() && c.unread() > 0);
        if dirty || unread {
            s.refresh(&w);
        }
    });
    shared::wake();
    #[cfg(feature = "preview")]
    preview(&w, &mut state.borrow_mut());
    #[cfg(not(target_os = "android"))]
    let result = desktop(&w);
    #[cfg(target_os = "android")]
    let result = w.run();
    shared::ui_closed();
    let _ = shutdown.send(session::Request::Shutdown);
    let _ = worker.join();
    #[cfg(target_os = "android")]
    {
        let mut state = state.borrow_mut();
        state.voice.end();
        state.voice.app = None;
        state.select(&w, "");
        let mut parked = PARKED.lock().unwrap();
        parked.ui = false;
        if w.get_online() {
            parked.state = Some(std::mem::take(&mut *state));
        }
    }
    result.unwrap();
}
/// Gönderilecek dosyayı boyut sınırıyla okur.
fn read_file(name: String, file: Option<std::fs::File>) -> Result<(String, Vec<u8>), &'static str> {
    use std::io::Read;
    let mut data = Vec::new();
    let read = file.map(|f| f.take(photo::LARGEST as u64 + 1).read_to_end(&mut data));
    match read {
        Some(Ok(0)) => Err("Bu dosya boş."),
        Some(Ok(size)) if size > photo::LARGEST => {
            Err("Dosya çok büyük. En çok 100 MB gönderebilirsin.")
        }
        Some(Ok(_)) => Ok((name, data)),
        _ => Err("Dosya okunamadı. Başka bir dosya dene."),
    }
}
/// Yalnız birkaç emojiden oluşan mesaj büyük gösterilir.
fn only_emoji(text: &str) -> bool {
    let sign = |c: char| matches!(c, '\u{200d}' | '\u{fe0f}' | '\u{203c}'..='\u{3299}' | '\u{1f000}'..='\u{1faff}' | '\u{e0020}'..='\u{e007f}');
    let signs = text.chars().filter(|c| !c.is_whitespace());
    !text.trim().is_empty() && signs.clone().count() <= 24 && signs.clone().all(sign)
}
#[test]
fn invite_codes() {
    assert_eq!(invite(" xmpp:ornek.org?register;preauth=aB-_9 "), "aB-_9");
    assert_eq!(invite("xmpp:ornek.org?register;preauth=aB9;ibr=y"), "aB9");
    assert_eq!(invite("aB-_9"), "aB-_9");
    assert_eq!(invite(" "), "");
}
#[test]
fn emoji_messages() {
    assert!(only_emoji("❤️ 👨‍👩‍👧 🇹🇷"));
    assert!(!only_emoji("Selam 👋"));
    assert!(!only_emoji("123"));
    assert!(!only_emoji(" "));
}
/// Emojiler sistemdeki renkli yazı tiplerinden gelsin. Yazı tipinin adı telefona göre
/// değişir ve Android bayrakları ayrı dosyada tutar, bu yüzden hepsi aranır.
fn color_emoji() {
    use slint::fontique_012::{fontique::GenericFamily, shared_collection};
    let mut fonts = shared_collection();
    let mut emoji = fonts
        .generic_families(GenericFamily::Emoji)
        .collect::<Vec<_>>();
    if cfg!(target_os = "android") {
        let mut names = fonts
            .family_names()
            .filter(|n| n.to_lowercase().contains("emoji"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        // Telefonun kendi emojileri varsa önce onlar, bayrak dosyası en sonda.
        names.sort_by_key(|n| {
            let n = n.to_lowercase();
            (n.contains("flags"), n.contains("noto"), n)
        });
        emoji = names.iter().filter_map(|n| fonts.family_id(n)).collect();
        fonts.set_generic_families(GenericFamily::Emoji, emoji.iter().copied());
    }
    // Tek renkli yazı tipleri renkli olanın önüne geçmesin, harf ve boşluklar etkilenmesin.
    for kind in [GenericFamily::SystemUi, GenericFamily::SansSerif] {
        let mut families = fonts.generic_families(kind).collect::<Vec<_>>();
        if !families.is_empty() {
            families.splice(1..1, emoji.iter().copied());
            fonts.set_generic_families(kind, families.into_iter());
        }
    }
}
#[cfg(not(target_os = "android"))]
fn show(w: &Turna) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = w.show();
    w.window().with_winit_window(|window| window.focus_window());
}
/// Oturum açıkken pencereyi kapatmak Turna'yı tepside çalışır bırakır.
#[cfg(not(target_os = "android"))]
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
                    tr("Turna arka planda açık"),
                    tr("Mesajların gelmeye devam eder. Kapatmak için tepsi menüsünü veya listedeki Kapat düğmesini kullan."),
                    false,
                );
            }
        }
        slint::CloseRequestResponse::HideWindow
    });
    let tray = Tray::new()?;
    speak!(tray);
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
/// Servis ekrandan önce başlarsa dili o yükler.
#[cfg(target_os = "android")]
fn speak(platform: &update::Platform) {
    Look::load(platform).speak(platform);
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
/// Örnek yazışmaların İngilizcesi, yalnız ekran görüntüsü için.
#[cfg(feature = "preview")]
fn sample(text: &str) -> &str {
    if !words::english() {
        return text;
    }
    match text {
        "Göl kenarında buluşalım mı?" => "Shall we meet by the lake?",
        "Olur, gün batımından önce orada olurum. 🌅" => {
            "Sure, I'll be there before sunset. 🌅"
        }
        "Harika! Fotoğraf makineni de getir, geçen hafta burada turnalar vardı." => {
            "Great! Bring your camera too, there were cranes here last week."
        }
        "Fotoğrafları gönderdim." => "I sent the photos.",
        "Yarın görüşürüz!" => "See you tomorrow!",
        "Kuş gözlemi" => "Birdwatching",
        "Sabah sazlıkta kimler var?" => "Who's at the reeds this morning?",
        "Ben altıda oradayım." => "I'll be there at six.",
        "Hafta sonu gezisi" => "Weekend trip",
        "Ada Yılmaz" => "Ada Miller",
        "Diğer cihazın" => "Your other device",
        "Deniz" => "Alex",
        "Defne" => "Daphne",
        "Efe" => "Ethan",
        _ => text,
    }
}
#[cfg(feature = "preview")]
fn preview(w: &Turna, s: &mut State) {
    let Ok(mode) = std::env::var("TURNA_PREVIEW") else {
        return;
    };
    let clock = std::cell::Cell::new(chrono::Local::now());
    let line = |chat: &str, sender: &str, text: &str, own: bool| {
        clock.set(clock.get() + chrono::TimeDelta::milliseconds(1));
        Update::Line(Line {
            uid: clock.get().timestamp_subsec_millis() as i32 + 1,
            gone: text.is_empty(),
            chat: chat.into(),
            sender: sample(sender).into(),
            text: sample(text).into(),
            link: photo::link(text, false).unwrap_or_default(),
            own,
            unread: !own,
            secure: !text.starts_with("Göl"),
            at: clock.get().timestamp_millis(),
            time: net::clock(clock.get()),
            ..Default::default()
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
            s.update(w, Update::Contact(jid.clone(), sample(name).into(), false));
            s.update(w, line(&jid, "", msg, false));
        }
        let ada = "ada@example.org";
        let mine = "Olur, gün batımından önce orada olurum. 🌅";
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
        s.update(w, line(ada, "", "❤️🦩", true));
        let room = "kus-gozlemi@conference.example.org";
        let photo = "https://example.org/turna.jpg";
        s.update(
            w,
            Update::Group(room.into(), Some(sample("Kuş gözlemi").into()), Some(4)),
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
        let tint = |r: u8, g: u8, b: u8| {
            let picture = image::RgbImage::from_fn(300, 300, |x, y| {
                let head = (x as f32 - 150.).hypot(y as f32 - 120.) < 55.;
                let body = (x as f32 - 150.).hypot((y as f32 - 300.) * 0.9) < 105.;
                let far = (y / 5) as u8;
                if head {
                    image::Rgb([244, 205, 172])
                } else if body {
                    image::Rgb([r, g, b])
                } else {
                    image::Rgb([b.saturating_add(70 - far / 2), 196 - far, 205 - far])
                }
            });
            let mut png = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
            photo::face(&png.into_inner()).ok()
        };
        s.account = "deniz@example.org".into();
        s.update(w, Update::Face(ada.into(), tint(178, 72, 44)));
        s.update(
            w,
            Update::Face("defne@example.org".into(), tint(52, 92, 70)),
        );
        s.update(w, Update::Face(s.account.clone(), tint(40, 70, 110)));
        let crew = [
            ("deniz", "Deniz", 3, true),
            ("ada", "Ada Yılmaz", 2, true),
            ("defne", "Defne", 1, false),
            ("efe", "Efe", 1, true),
        ];
        let crew = crew.map(|(id, name, rank, here)| net::Mate {
            jid: format!("{id}@example.org"),
            name: name.into(),
            rank,
            here,
            me: rank == 3,
        });
        s.update(w, Update::Crew(room.into(), 3, crew.into()));
        s.update(w, Update::Blocked(ada.into(), mode.contains("block")));
        s.update(w, Update::Pinned("defne@example.org".into(), true));
        s.archive = true;
        s.deeper = true;
        s.select(w, if mode.contains("group") { room } else { ada });
        w.set_picking(mode.contains("emoji"));
        w.set_draft(
            if mode.contains("emoji") {
                "Görüşürüz 👋🏼❤️"
            } else {
                ""
            }
            .into(),
        );
        s.secure.insert(ada.into(), true);
        s.secure.insert(room.into(), true);
        s.refresh(w);
        let theme = w.global::<Theme>();
        if mode.contains("voice") {
            let url = "https://example.org/ses.m4a";
            s.update(w, line(ada, "", url, false));
            s.update(w, line(ada, "", url, true));
            let file = "aesgcm://example.org/gezi-video.mp4#00";
            s.update(w, line(ada, "", file, false));
            s.update(w, line(ada, "", file, true));
            s.refresh(w);
            w.set_recording(2);
            w.set_record_for(ada.into());
            w.set_record_text("0:07".into());
        }
        if mode.contains("erase") {
            let chat = &mut s.chat(ada).lines;
            let uid = chat[1].uid;
            chat[0].gone = true;
            s.refresh(w);
            w.set_marked(uid);
        }
        if mode.contains("about") {
            let lines = &mut s.chat(ada).lines;
            let n = lines.len();
            lines[n - 2].reactions = vec![("👍".into(), 1), ("❤️".into(), 2)];
            lines[n - 2].mine = "❤️".into();
            lines[1].quote = Some((
                sample("Ada Yılmaz").into(),
                sample("Göl kenarında buluşalım mı?").into(),
            ));
            lines[1].edited = true;
            lines[1].tick = 2;
            lines[n - 1].tick = 1;
            let (uid, last) = (lines[n - 2].uid, lines[1].uid);
            s.update(w, Update::Typing(ada.into(), String::new(), true));
            s.refresh(w);
            w.set_marked(uid);
            s.begin_about(w, last, mode.contains("edit"));
        }
        if mode.contains("dark") {
            theme.invoke_apply(2);
        } else {
            theme.invoke_apply(1);
        }
        if let Some((_, accent)) = mode.split_once("accent") {
            theme.set_accent(accent[..1].parse().unwrap());
        }
        if mode.contains("people") {
            for (id, name) in [("can", "Can"), ("zeynep", "Zeynep Ağabeyoğlu")] {
                let id = format!("{id}@example.org");
                s.update(w, Update::Contact(id, sample(name).into(), name == "Can"));
            }
            s.update(w, Update::Presence(ada.into(), 3));
            s.update(w, Update::Presence("efe@example.org".into(), 2));
            s.update(w, Update::Asked("mert@jabber.de".into(), true));
            w.set_tab(1);
            if mode.contains("add") {
                w.set_target("mert@jabber.de".into());
                w.set_target_heard("mert@jabber.de".into());
            }
            s.refresh(w);
        }
        if mode.contains("find") {
            w.set_query("göl".into());
            w.set_query_heard("göl".into());
            w.set_searched(true);
            let uid = s.chat(ada).lines[0].uid;
            s.hits = vec![net::Hit {
                chat: ada.into(),
                uid,
                who: String::new(),
                text: "Göl kenarında buluşalım mı?".into(),
                time: "18:04".into(),
            }];
            s.seek = Some((ada.into(), uid));
            s.refresh(w);
        }
        if mode.contains("spots") || mode.contains("spot-page") {
            let place = |name: &str, about: &str, lang: &str, n: u32| net::Place {
                jid: format!(
                    "{}@gruplar.example.org",
                    name.to_lowercase().replace(' ', "-")
                ),
                name: name.into(),
                about: about.into(),
                language: lang.into(),
                people: (n > 0).then_some(n),
                near: n == 0,
            };
            let all = vec![
                place(
                    "Linux Kullanıcıları",
                    "Linux üzerine sohbet, soru ve yardım. Yeni başlayanlar da hoş geldi.",
                    "tr",
                    128,
                ),
                place("Linux Support", "General Linux support", "en", 74),
                place("Linux oyunları", "", "tr", 31),
            ];
            s.select(w, "");
            w.set_tab(2);
            w.set_place_query("linux".into());
            w.set_place_heard("linux".into());
            s.search.query = "linux".into();
            let near = vec![place("Linux Şanlıurfa", "", "", 0)];
            s.update(w, Update::Near("linux".into(), near));
            s.update(
                w,
                Update::Places("linux".into(), Some((all, "x".into())), false),
            );
            s.refresh(w);
            w.set_spot(slint::Model::row_data(&w.get_spots(), 1).unwrap());
        }
        if let Some((_, stage)) = mode.split_once("call") {
            use net::Stage::*;
            let (stage, secs) = match stage.chars().next() {
                Some('1') => (Incoming, None),
                Some('2') => (Ringing, None),
                _ => (Live, Some(192)),
            };
            s.call = Some(net::Ring {
                chat: ada.into(),
                title: sample("Ada Yılmaz").into(),
                stage,
                since: secs.and_then(|s| {
                    std::time::Instant::now().checked_sub(std::time::Duration::from_secs(s))
                }),
                muted: mode.contains("muted"),
                lens: mode.contains("video").then(|| {
                    let (lens, _) = lens::Lens::new();
                    lens.turn_on(true);
                    lens.preview(&lens::pattern(3, 40));
                    lens.watched(&lens::pattern(20, 200));
                    lens
                }),
            });
            let note = |text: &str, own| {
                let Update::Line(mut line) = line(ada, "", text, own) else {
                    unreachable!()
                };
                line.call = true;
                Update::Line(line)
            };
            s.update(w, note("Cevapsız sesli arama", false));
            s.update(w, note("Sesli arama · 3:12", true));
            s.refresh(w);
        }
        if mode.contains("desk") || mode.contains("admin") {
            s.update(w, Update::Admin(true, true));
            let member = |id: &str, here| net::Member {
                jid: format!("{id}@example.org"),
                here,
                me: id == "deniz",
            };
            s.update(
                w,
                Update::Members(vec![
                    member("ada", true),
                    member("deniz", true),
                    member("efe", false),
                ]),
            );
            let weak = w.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
                let w = weak.unwrap();
                w.set_member("ada@example.org".into());
                w.set_invitation(
                    "xmpp:example.org?register;preauth=V3rYs3cr3tT0k3nF0rPr3v1ew".into(),
                );
                w.set_password_for("ada@example.org".into());
                w.set_new_password("5f3a9-1c27b-e44d0".into());
            });
        }
        if mode.contains("spot-page") {
            w.set_page("spot".into());
        }
        if mode.contains("spare2") {
            w.set_spare_found("02.01.2027 03:12".into());
        }
        if mode.contains("spare3") {
            w.set_spare_code("7K3M-Q9XA-2HVT-0C8R-WN5E-J4PD".into());
            w.set_spare_when("02.01.2027 03:12".into());
        }
        for page in [
            "desk", "settings", "newgroup", "keys", "backup", "restore", "person", "spare",
        ] {
            if mode.contains(page) {
                w.set_page(page.trim_start_matches("new").into());
            }
        }
        w.set_contact_name(s.chat(w.get_active().as_str()).name.clone().into());
        if mode.contains("mate") {
            // Sayfa açılırken seçim temizlenir.
            let weak = w.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
                weak.unwrap().set_mate("ada@example.org".into());
            });
        }
        s.show_person(w);
        s.guests = vec![ada.into(), "can@example.org".into()];
        s.show_guests(w);
        w.set_group_name(sample("Hafta sonu gezisi").into());
        w.set_own_print(omemo::pretty(&"5f3a91c2".repeat(8)).into());
        w.set_keys(model(
            [("Ada Yılmaz", 2), ("Ada Yılmaz", 3), ("Diğer cihazın", 1)]
                .map(|(who, state)| Key {
                    who: sample(who).into(),
                    text: omemo::pretty(&"07be44d1".repeat(8)).into(),
                    id: "x".into(),
                    state,
                })
                .into(),
        ));
    }
    w.set_creating(mode.contains("create"));
    if mode.contains("invite") {
        w.set_provider(w.global::<Ours>().get_host());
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

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::{
        Clipboard, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };

    /// Ekransız pencere. Panoya yazılanı sistem panosu yerine `1`de tutar.
    struct Bench(Rc<MinimalSoftwareWindow>, Rc<RefCell<Option<String>>>);
    impl Platform for Bench {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
        fn set_clipboard_text(&self, text: &str, clipboard: Clipboard) {
            if matches!(clipboard, Clipboard::DefaultClipboard) {
                *self.1.borrow_mut() = Some(text.into());
            }
        }
    }

    /// Seçilen mesajın altındaki düğmelerin olduğu alana sırayla dokunur, panoya düşeni verir.
    fn copied(w: &Turna, pane: &Rc<RefCell<Option<String>>>, width: f32) -> Option<String> {
        *pane.borrow_mut() = None;
        for y in (80..360).step_by(20) {
            for x in (10..width as i32).step_by(40) {
                w.set_marked(1);
                w.window().take_snapshot().unwrap();
                let position = slint::LogicalPosition::new(x as f32, y as f32);
                let button = PointerEventButton::Left;
                w.window()
                    .dispatch_event(WindowEvent::PointerPressed { position, button });
                w.window()
                    .dispatch_event(WindowEvent::PointerReleased { position, button });
                if pane.borrow().is_some() {
                    return pane.borrow_mut().take();
                }
            }
        }
        None
    }

    #[test]
    fn people_are_not_translated() {
        words::choose(2, "");
        let line = |text: &str, call| Line {
            text: text.into(),
            call,
            ..Default::default()
        };
        assert_eq!(line("Geri", false).shown(), "Geri");
        assert_eq!(
            line("Sesli arama · 3:12", false).shown(),
            "Sesli arama · 3:12"
        );
        assert_eq!(
            line("Cevapsız sesli arama", true).shown(),
            "Missed voice call"
        );
        assert_eq!(
            line("Bu mesaj çözülemedi.", false).shown(),
            "This message couldn't be decrypted."
        );
    }
    #[test]
    fn copies_messages() {
        let pane = Rc::new(RefCell::new(None));
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Bench(window, pane.clone()))).unwrap();
        let w = Turna::new().unwrap();
        speak!(w);
        // Dil açıkken değişince pencere metinleri yeniden sorar.
        let back = || w.global::<Lang>().invoke_t("Geri".into());
        assert_eq!(back(), "Geri");
        words::choose(2, "");
        SPOKEN.with_borrow(|all| all.iter().for_each(|f| f()));
        assert_eq!(back(), "Back");
        words::choose(1, "");
        SPOKEN.with_borrow(|all| all.iter().for_each(|f| f()));
        w.show().unwrap();
        w.set_online(true);
        w.set_active("ada@example.org".into());
        let text = "Göl kenarında\nbuluşalım mı? 🌅";
        let entry = Entry {
            uid: 1,
            body: text.into(),
            time: "12:00".into(),
            ..Default::default()
        };
        let show = |e: Entry| w.set_lines(Rc::new(slint::VecModel::from(vec![e])).into());
        // Telefon ve bilgisayar genişliği.
        for width in [380., 1100.] {
            w.window().set_size(slint::LogicalSize::new(width, 740.));
            for (own, joined) in [(false, true), (true, true), (true, false)] {
                w.set_joined(joined);
                show(Entry {
                    own,
                    editable: own,
                    ..entry.clone()
                });
                assert_eq!(
                    copied(&w, &pane, width).as_deref(),
                    Some(text),
                    "{width} {own}"
                );
            }
            // Silinen mesajda ve dosyada kopyalanacak metin yok.
            w.set_joined(true);
            show(Entry {
                gone: true,
                ..entry.clone()
            });
            assert_eq!(copied(&w, &pane, width), None);
            show(Entry {
                link: "https://example.org/a.pdf".into(),
                ..entry.clone()
            });
            assert_eq!(copied(&w, &pane, width), None);
        }
    }
}
