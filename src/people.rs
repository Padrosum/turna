//! Kişiler bölümü, arama, geçmiş ayarları ve yedeğin arayüz tarafı.
use crate::words::{say, tr};
use crate::{
    Chat, Friend, Match, Mate, State, Turna, address, model,
    net::{Cmd, Hit, Line, fold},
    photo, system, update,
};
use slint::ComponentHandle;

/// Saklama seçenekleri, gün olarak.
const TERMS: [u32; 3] = [0, 365, 30];
/// Yedek seçilirken `photo_for` bu değeri alır.
pub const BACKUP: &str = "yedek";
/// Profil fotoğrafı seçilirken `photo_for` bu değeri alır.
pub const FACE: &str = "profil";
/// Açılan sohbette kendiliğinden gösterilen en çok fotoğraf.
const SHOWN: usize = 6;

/// Fotoğraf yoksa genişliği sıfır olan boş görsel.
pub fn image(face: &Option<photo::Face>) -> slint::Image {
    let face = face.clone().map(slint::Image::from_rgba8);
    face.unwrap_or_default()
}
pub fn initial(title: &str) -> String {
    let first = title.chars().next().unwrap_or('?');
    first.to_uppercase().to_string()
}
impl Chat {
    /// Çevrimiçi durumu, bilinmiyorsa boş.
    pub fn state(&self) -> Option<&'static str> {
        Some(match self.presence {
            3 => tr("Çevrimiçi"),
            2 => tr("Uzakta"),
            1 => tr("Meşgul"),
            _ => return None,
        })
    }
    fn friend(&self) -> Friend {
        let detail = if self.blocked {
            say!("Engellendi · {}", self.id)
        } else if self.asked {
            tr("Seni eklemek istiyor").into()
        } else if self.waiting {
            say!("Onay bekleniyor · {}", self.id)
        } else {
            self.id.clone()
        };
        Friend {
            id: self.id.as_str().into(),
            title: self.title().into(),
            initial: self.initial().into(),
            detail: detail.into(),
            online: self.presence as i32,
            asked: self.asked,
            blocked: self.blocked,
            face: image(&self.face),
        }
    }
    /// Sohbet listesinde yeri var mı. Hiç yazışılmamış kişi yalnız Kişiler'dedir.
    /// Listedeki sıra: önce sabitlenenler, sonra en yeni.
    pub fn place(&self) -> impl Ord + use<> {
        std::cmp::Reverse((self.pinned, self.last()))
    }
    fn open(&self, active: &str) -> bool {
        self.group
            || self.pinned
            || !self.lines.is_empty()
            || !self.draft.is_empty()
            || self.id == active
    }
}
impl State {
    /// Sohbet ve kişi listelerini arama kutularına göre gösterir.
    pub fn show_lists(&self, w: &Turna) {
        let active = w.get_active();
        let query = fold(w.get_query_heard().trim());
        let chats = self.chats.iter().filter(|c| c.open(&active));
        let chats = chats.filter(|c| fold(&c.title()).contains(&query) || c.id.contains(&query));
        w.set_people(model(chats.map(Chat::peer).collect()));
        let wanted = w.get_target_heard();
        let query = fold(wanted.trim());
        let all = self
            .chats
            .iter()
            .filter(|c| c.listed || c.asked || c.blocked);
        w.set_requests(all.clone().filter(|c| c.asked).count() as i32);
        let all = all.filter(|c| fold(&c.title()).contains(&query) || c.id.contains(&query));
        let mut all = all.collect::<Vec<_>>();
        all.sort_by_cached_key(|c| (!c.asked, c.blocked, fold(&c.title()), c.id.clone()));
        w.set_friends(model(all.into_iter().map(Chat::friend).collect()));
        let known = |id: &str| self.chats.iter().any(|c| c.listed && c.id == id);
        let typed = address(&wanted).map(|j| j.to_string());
        w.set_addable(typed.is_some_and(|id| !known(&id) && id != self.account));
        let hits = self.hits.iter().map(|hit| {
            let chat = self.chats.iter().find(|c| c.id == hit.chat);
            Match {
                chat: hit.chat.as_str().into(),
                uid: hit.uid,
                title: chat.map_or_else(|| hit.chat.clone(), Chat::title).into(),
                text: if hit.who.is_empty() {
                    hit.text.as_str().into()
                } else {
                    format!("{}: {}", hit.who, hit.text).into()
                },
                time: hit.time.as_str().into(),
            }
        });
        w.set_hits(model(hits.collect()));
    }
    /// Arama kutusu değişti. Mesajlarda en az iki harfle aranır.
    pub fn search(&mut self, w: &Turna) {
        let query = w.get_query_heard().trim().to_owned();
        if query.chars().count() < 2 {
            self.hits.clear();
        } else if let Some(out) = &self.out {
            let _ = out.try_send(Cmd::Find(query));
        }
        self.show_lists(w);
    }
    pub fn found(&mut self, w: &Turna, query: &str, hits: Vec<Hit>) {
        // Yazmaya devam edildiyse eski sonuç gösterilmez.
        if w.get_query_heard().trim() == query {
            self.hits = hits;
            w.set_searched(true);
        }
    }
    /// Arama sonucundaki mesajı sohbetinde açar.
    pub fn open_hit(&mut self, w: &Turna, chat: &str, uid: i32) {
        self.select(w, chat);
        self.seek = Some((chat.into(), uid));
        let here = self.chats.iter().any(|c| c.id == chat && c.holds(uid));
        if !here {
            self.send(w, Cmd::Until(chat.into(), uid));
        }
        self.refresh(w);
    }
    /// Aranan mesaj yüklendiyse ona kaydırır. Bekleme, satırların yerleşmesi içindir.
    pub fn seek_to(&mut self, w: &Turna) {
        let active = w.get_active();
        let ready = self.seek.as_ref().is_some_and(|(chat, uid)| {
            *chat == active.as_str() && self.chats.iter().any(|c| c.id == *chat && c.holds(*uid))
        });
        if let Some((_, uid)) = self.seek.take_if(|_| ready) {
            let weak = w.as_weak();
            w.set_seek(0);
            slint::Timer::single_shot(std::time::Duration::from_millis(80), move || {
                if let Some(w) = weak.upgrade().filter(|w| w.get_active() == active) {
                    w.set_seek(uid);
                }
            });
        }
    }
    /// Saklanan mesajlar. Sohbet sırası sonda bir kez düzenlenir.
    pub fn past(&mut self, id: &str, lines: Vec<Line>, more: Option<bool>) {
        let c = self.chat(id);
        c.loading = false;
        c.kept = more == Some(true);
        c.more = more.filter(|more| !more);
        for line in lines {
            if !c.holds(line.uid) {
                let pos = c.lines.partition_point(|l| l.at <= line.at);
                c.lines.insert(pos, line);
            }
        }
        self.chats.sort_by_key(Chat::place);
    }
    /// Daha önce açılmış fotoğrafları cihazdan gösterir.
    pub fn recall_photos(&self, id: &str) {
        let Some(c) = self.chats.iter().find(|c| c.id == id) else {
            return;
        };
        let known = |url: &str| self.photos.iter().any(|(u, _)| u == url);
        let links = c.lines.iter().rev().map(|l| &l.link);
        let links = links.filter(|l| !l.is_empty() && photo::kind(l) == photo::Kind::Photo);
        let links = links.take(SHOWN).filter(|l| !known(l)).cloned();
        let links = links.collect::<Vec<_>>();
        if let Some(out) = self.out.as_ref().filter(|_| !links.is_empty()) {
            let _ = out.try_send(Cmd::Cached(links));
        }
    }
    pub fn show_person(&self, w: &Turna) {
        if let Some(c) = self.chats.iter().find(|c| c.id == w.get_active().as_str()) {
            w.set_listed(c.listed);
            w.set_asked(c.asked);
            w.set_waiting(c.waiting);
            w.set_blocked(c.blocked);
            w.set_pinned(c.pinned);
            w.set_person_initial(c.initial().into());
            w.set_person_face(image(&c.face));
            w.set_my_rank(c.rank as i32);
            // Sayfa kapalıyken uzun üye listesi yeniden kurulmaz.
            if c.group && w.get_page() == "person" {
                w.set_crew(model(c.crew.iter().map(|m| self.mate(m)).collect()));
            }
        }
    }
    fn mate(&self, m: &crate::net::Mate) -> Mate {
        let face = if m.me {
            &self.face
        } else {
            let known = self.chats.iter().find(|c| c.id == m.jid);
            known.map_or(&None, |c| &c.face)
        };
        let title = if m.me {
            format!("{} (sen)", m.name)
        } else {
            m.name.clone()
        };
        let role = tr(["Konuk", "Üye", "Yönetici", "Kurucu"][m.rank.min(3) as usize]);
        Mate {
            id: m.jid.as_str().into(),
            initial: initial(&m.name).into(),
            title: title.into(),
            detail: if m.jid.is_empty() {
                role.into()
            } else {
                format!("{role} · {}", m.jid).into()
            },
            rank: m.rank as i32,
            me: m.me,
            here: m.here,
            face: image(face),
        }
    }
    pub fn show_me(&self, w: &Turna) {
        w.set_my_face(image(&self.face));
        w.set_my_initial(initial(&self.account).into());
    }
    pub fn keeping(&self, w: &Turna, days: u32) {
        let step = TERMS.iter().position(|t| *t == days).unwrap_or(0);
        w.set_keep_step(step as i32);
    }
    /// Hazırlanan yedeği İndirilenler'e yazar.
    fn save_backup(&self, w: &Turna, data: Option<Vec<u8>>, app: &update::Platform) {
        let Some(data) = data else {
            w.set_backup_busy(false);
            w.set_info("Yedek hazırlanamadı.".into());
            return;
        };
        let name = format!("Turna-{}.yedek", chrono::Local::now().format("%Y-%m-%d"));
        let app = app.clone();
        std::thread::spawn(move || {
            let saved = system::save(&app, &name, &data).is_some();
            crate::shared::signal(crate::Signal::BackupSaved(saved.then_some(name)));
        });
    }
    pub fn backup_event(&mut self, w: &Turna, data: Option<Vec<u8>>) {
        if let Some(app) = self.voice.app.clone() {
            self.save_backup(w, data, &app);
        }
    }
    pub fn backup_saved(&self, w: &Turna, name: Option<String>) {
        w.set_backup_busy(false);
        let text = match &name {
            Some(name) => {
                w.set_page("settings".into());
                say!("Yedek İndirilenler klasöründe: {}", name)
            }
            None => "Yedek kaydedilemedi. Boş alanı kontrol et.".into(),
        };
        if name.is_some() {
            w.set_notice(text.as_str().into());
        }
        w.set_info(text.into());
    }
    /// Geri yüklenecek dosya seçildi, parolası sorulur.
    pub fn backup_picked(&mut self, w: &Turna, name: String, data: Vec<u8>) {
        self.backup = data;
        w.set_backup_name(name.into());
        w.set_backup_password("".into());
        w.set_info("".into());
        w.set_page("restore".into());
    }
    pub fn restored(&mut self, w: &Turna, result: Result<usize, String>) {
        w.set_backup_busy(false);
        match result {
            Ok(count) => {
                self.backup = vec![];
                w.set_page("settings".into());
                w.set_notice(match count {
                    0 => "Yedekteki bütün mesajlar zaten bu cihazda.".into(),
                    n => crate::words::count(n, "{} mesaj geri yüklendi.").into(),
                });
                w.set_info(w.get_notice());
                let active = w.get_active();
                self.recall_photos(&active);
            }
            Err(e) => w.set_info(e.into()),
        }
    }
    /// Otomatik yedeğin durumu. Boş başlayan cihazda hesaptaki yedek kendiliğinden önerilir.
    pub fn spare(&self, w: &Turna, s: crate::net::Shown) {
        let day = |at: i64| match chrono::DateTime::from_timestamp_millis(at) {
            Some(at) if at.timestamp() > 0 => {
                let at = at.with_timezone(&chrono::Local);
                at.format("%d.%m.%Y %H:%M").to_string()
            }
            _ => String::new(),
        };
        let offer = s.fresh && s.code.is_empty() && s.found != 0;
        if offer && w.get_spare_found().is_empty() && w.get_page().is_empty() {
            w.set_info("".into());
            w.set_page("spare".into());
        }
        w.set_spare_code(s.code.into());
        w.set_spare_when(day(s.at).into());
        w.set_spare_found(day(s.found).into());
        w.set_spare_busy(s.busy);
        w.set_spare_trouble(s.trouble);
    }
    pub fn spare_back(&self, w: &Turna, result: Result<usize, String>) {
        w.set_spare_returning(false);
        match result {
            Ok(count) => {
                w.set_spare_entry("".into());
                w.set_notice(crate::words::count(count, "{} mesaj geri yüklendi.").into());
                w.set_info(w.get_notice());
                let active = w.get_active();
                self.recall_photos(&active);
            }
            Err(e) => w.set_info(e.into()),
        }
    }
    pub fn clear_lines(&mut self, id: &str) {
        let c = self.chat(id);
        c.lines.clear();
        (c.kept, c.more) = (false, Some(false));
        self.hits.retain(|h| h.chat != id);
    }
}
impl Chat {
    fn holds(&self, uid: i32) -> bool {
        self.lines.iter().any(|l| l.uid == uid)
    }
}
pub const OFFLINE: &str = "Bağlantı yok. Bağlanınca tekrar dene.";
/// Açık sohbetle ilgili isteği bağlantı varsa gönderir.
fn command(w: &Turna, s: &State, cmd: impl FnOnce(tokio_xmpp::jid::BareJid) -> Cmd) {
    if !s.linked {
        w.set_info(OFFLINE.into());
    } else if let Some(jid) = address(&w.get_active()) {
        s.send(w, cmd(jid));
    }
}
/// Bu bölümün düğmelerini bağlar.
pub fn setup(w: &Turna, state: &std::rc::Rc<std::cell::RefCell<State>>, app: &update::Platform) {
    let bind = || {
        let (weak, state) = (w.as_weak(), state.clone());
        move || (weak.unwrap(), state.clone())
    };
    let ui = bind();
    w.on_filter(move || {
        let (w, s) = ui();
        // Kutuyu Turna'nın kendisi boşaltıyorsa liste zaten yenilenecek.
        if let Ok(s) = s.try_borrow() {
            s.show_lists(&w);
        }
    });
    let ui = bind();
    let wait = slint::Timer::default();
    w.on_search(move || {
        let (w, s) = ui();
        w.set_searched(false);
        let run = move || {
            if let Ok(mut s) = s.try_borrow_mut() {
                s.search(&w);
            }
        };
        let pause = std::time::Duration::from_millis(250);
        wait.start(slint::TimerMode::SingleShot, pause, run);
    });
    let ui = bind();
    w.on_open_hit(move |chat, uid| {
        let (w, s) = ui();
        s.borrow_mut().open_hit(&w, &chat, uid);
    });
    let ui = bind();
    w.on_add_person(move |who, name| {
        let (w, s) = ui();
        let s = s.borrow();
        let Some(jid) = address(&who) else {
            w.set_info("Adresi ad@sunucu.org biçiminde yaz.".into());
            return;
        };
        let new = !s.chats.iter().any(|c| c.listed && c.id == jid.to_string());
        if !s.linked {
            w.set_info(OFFLINE.into());
        } else if s.send(&w, Cmd::Person(jid, name.trim().into())) {
            w.set_notice(if new {
                "Ekleme isteği gönderildi.".into()
            } else {
                "Ad kaydedildi.".into()
            });
            w.set_info(w.get_notice());
            drop(s);
            w.set_target("".into());
            w.set_target_heard("".into());
        }
    });
    let ui = bind();
    w.on_remove_person(move || {
        let (w, s) = ui();
        let s = s.borrow();
        let Some(jid) = address(&w.get_active()) else {
            return;
        };
        if !s.linked {
            w.set_info(OFFLINE.into());
        } else if s.send(&w, Cmd::Unlist(jid)) {
            w.set_page("".into());
        }
    });
    let ui = bind();
    w.on_answer(move |who, yes| {
        let (w, s) = ui();
        let s = s.borrow();
        if !s.linked {
            w.set_info(OFFLINE.into());
        } else if let Some(jid) = address(&who) {
            s.send(&w, Cmd::Answer(jid, yes));
        }
    });
    let ui = bind();
    w.on_show_person(move || {
        let (w, s) = ui();
        let s = s.borrow();
        let active = w.get_active();
        let chat = s.chats.iter().find(|c| c.id == active.as_str());
        w.set_contact_name(chat.map(|c| c.name.as_str().into()).unwrap_or_default());
        w.set_info("".into());
        w.set_page("person".into());
        w.set_crew(Default::default());
        if let Some(c) = chat.filter(|c| c.group && c.joined && s.linked)
            && let Some(room) = address(&c.id)
        {
            s.send(&w, Cmd::Crew(room));
        }
        s.show_person(&w);
    });
    let ui = bind();
    w.on_block(move |on| {
        let (w, s) = ui();
        command(&w, &s.borrow(), |jid| Cmd::Block(jid, on));
    });
    let ui = bind();
    w.on_pin(move |on| {
        let (w, s) = ui();
        s.borrow().send(&w, Cmd::Pin(w.get_active().into(), on));
    });
    let ui = bind();
    w.on_set_rank(move |who, rank| {
        let (w, s) = ui();
        if let Some(who) = address(&who) {
            command(&w, &s.borrow(), |room| Cmd::Rank(room, who, rank as u8));
        }
    });
    let ui = bind();
    w.on_rename_group(move |name| {
        let (w, s) = ui();
        let name = name.trim().to_owned();
        if name.is_empty() {
            w.set_info("Gruba bir ad ver.".into());
        } else {
            command(&w, &s.borrow(), |room| Cmd::Rename(room, name));
        }
    });
    let ui = bind();
    w.on_drop_face(move || {
        let (w, s) = ui();
        let s = s.borrow();
        if !s.linked {
            w.set_info(OFFLINE.into());
        } else {
            s.send(&w, Cmd::Face(None));
        }
    });
    let ui = bind();
    let picker = app.clone();
    w.on_pick_face(move || {
        let (w, s) = ui();
        if !s.borrow().linked {
            w.set_info(OFFLINE.into());
            return;
        }
        w.set_info("".into());
        s.borrow_mut().photo_for = FACE.into();
        system::pick(&picker);
    });
    let ui = bind();
    w.on_clear_history(move || {
        let (w, s) = ui();
        if s.borrow().send(&w, Cmd::Clear(w.get_active().into())) {
            w.set_page("".into());
        }
    });
    let ui = bind();
    w.on_keep(move |step| {
        let (w, s) = ui();
        let days = TERMS[step.clamp(0, 2) as usize];
        s.borrow().send(&w, Cmd::Keep(days));
    });
    let ui = bind();
    w.on_backup(move || {
        let (w, s) = ui();
        let password = w.get_backup_password();
        if password.chars().count() < 10 {
            w.set_info("Yedek parolası en az 10 karakter olmalı.".into());
        } else if password != w.get_backup_again() {
            w.set_info("Parolalar aynı değil.".into());
        } else if s.borrow().send(&w, Cmd::Backup(password.into())) {
            w.set_backup_busy(true);
            w.set_backup_password("".into());
            w.set_backup_again("".into());
        }
    });
    let ui = bind();
    w.on_restore(move || {
        let (w, s) = ui();
        let password = w.get_backup_password();
        let s = s.borrow();
        if password.is_empty() {
            w.set_info("Yedeğin parolasını gir.".into());
        } else if s.send(&w, Cmd::Restore(s.backup.clone(), password.into())) {
            w.set_backup_busy(true);
            w.set_backup_password("".into());
        }
    });
    let ui = bind();
    w.on_spare_on(move || {
        let (w, s) = ui();
        s.borrow().send(&w, Cmd::SpareOn);
    });
    let ui = bind();
    w.on_spare_now(move || {
        let (w, s) = ui();
        s.borrow().send(&w, Cmd::SpareNow);
    });
    let ui = bind();
    w.on_spare_off(move || {
        let (w, s) = ui();
        s.borrow().send(&w, Cmd::SpareOff);
    });
    let ui = bind();
    w.on_spare_back(move || {
        let (w, s) = ui();
        let code = w.get_spare_entry();
        if code.is_empty() {
            w.set_info("Kurtarma kodunu yaz.".into());
        } else if s.borrow().send(&w, Cmd::SpareBack(code.into())) {
            w.set_info("".into());
            w.set_spare_returning(true);
        }
    });
    let ui = bind();
    let app = app.clone();
    w.on_pick_backup(move || {
        ui().1.borrow_mut().photo_for = BACKUP.into();
        system::pick_file(&app);
    });
}
