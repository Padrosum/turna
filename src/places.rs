//! Açık grup araması ve sunucu yönetimi sayfaları.
use crate::net::{Cmd, Place, address};
use crate::words::tr;
use crate::{Member, Spot, State, Turna, model, people};
use slint::ComponentHandle;

#[derive(Default)]
pub struct Search {
    pub query: String,
    near: Vec<Place>,
    found: Vec<Place>,
    /// Sonraki sayfanın başı, yoksa boş.
    next: String,
}
impl State {
    fn spot(&self, p: &Place) -> Spot {
        let people = match p.people {
            _ if p.near => tr("Senin sunucunda").into(),
            Some(n) => crate::words::count(n as usize, "{} kişi"),
            None => String::new(),
        };
        let parts = [people, language(&p.language)];
        let parts = parts.into_iter().filter(|s| !s.is_empty());
        let detail = parts.collect::<Vec<_>>().join(" · ");
        Spot {
            id: p.jid.as_str().into(),
            title: p.name.as_str().into(),
            initial: people::initial(&p.name).into(),
            detail: if detail.is_empty() {
                p.jid.as_str().into()
            } else {
                detail.into()
            },
            about: p.about.as_str().into(),
            joined: self.chats.iter().any(|c| c.id == p.jid && c.joined),
        }
    }
    pub fn show_places(&self, w: &Turna) {
        let s = &self.search;
        let near = s.near.iter();
        let found = s.found.iter();
        let found = found.filter(|p| s.near.iter().all(|n| n.jid != p.jid));
        w.set_spots(model(near.chain(found).map(|p| self.spot(p)).collect()));
        w.set_spots_more(!s.next.is_empty());
    }
    fn seek(&mut self, w: &Turna, query: String, after: String) {
        if !self.linked {
            return w.set_info(people::OFFLINE.into());
        }
        if (1..3).contains(&query.chars().count()) {
            return w.set_info("En az üç harf yaz.".into());
        }
        if self.send(w, Cmd::Places(query.clone(), after.clone())) {
            w.set_info("".into());
            w.set_seeking(1);
            if after.is_empty() {
                self.search = Search {
                    query,
                    ..Default::default()
                };
                self.show_places(w);
            }
        }
    }
    pub fn near(&mut self, w: &Turna, query: &str, all: Vec<Place>) {
        if query == self.search.query {
            self.search.near = all;
            self.show_places(w);
        }
    }
    pub fn places(
        &mut self,
        w: &Turna,
        query: &str,
        found: Option<(Vec<Place>, String)>,
        more: bool,
    ) {
        if query != self.search.query {
            return;
        }
        w.set_seeking(2);
        let Some((mut all, next)) = found else {
            return w.set_info(
                "Açık grup dizini yanıt vermedi. Biraz sonra veya başka bir sözcükle dene.".into(),
            );
        };
        if !more {
            self.search.found.clear();
        }
        all.retain(|p| self.search.found.iter().all(|f| f.jid != p.jid));
        self.search.found.append(&mut all);
        self.search.next = next;
        self.show_places(w);
    }
    pub fn show_members(&self, w: &Turna) {
        let all = self.members.iter().map(|m| {
            let name = m.jid.split('@').next().unwrap_or_default();
            let state = if m.me {
                "Sen"
            } else if m.here {
                "Çevrimiçi"
            } else {
                "Çevrimdışı"
            };
            Member {
                id: m.jid.as_str().into(),
                title: name.into(),
                initial: people::initial(name).into(),
                detail: format!("{} · {}", tr(state), m.jid).into(),
                me: m.me,
                here: m.here,
            }
        });
        w.set_members(model(all.collect()));
    }
}
/// Dizindeki dil kodunun Türkçe adı, tanınmıyorsa boş.
fn language(code: &str) -> String {
    let code = code.to_lowercase();
    let name = match code.split(['-', '_']).next().unwrap_or_default() {
        "tr" | "turkish" | "türkçe" => "Türkçe",
        "en" | "english" => "İngilizce",
        "de" | "german" | "deutsch" => "Almanca",
        "fr" | "french" => "Fransızca",
        "es" | "spanish" => "İspanyolca",
        "it" | "italian" => "İtalyanca",
        "ru" | "russian" => "Rusça",
        "pl" => "Lehçe",
        "nl" => "Felemenkçe",
        "pt" => "Portekizce",
        "ar" => "Arapça",
        _ => "",
    };
    tr(name).into()
}
pub fn setup(w: &Turna, state: &std::rc::Rc<std::cell::RefCell<State>>) {
    let bind = || {
        let (weak, state) = (w.as_weak(), state.clone());
        move || (weak.unwrap(), state.clone())
    };
    let ui = bind();
    w.on_seek_places(move |query| {
        let (w, s) = ui();
        s.borrow_mut().seek(&w, query.trim().into(), String::new());
    });
    let ui = bind();
    w.on_more_places(move || {
        let (w, s) = ui();
        let mut s = s.borrow_mut();
        let (query, next) = (s.search.query.clone(), s.search.next.clone());
        if w.get_seeking() != 1 && !next.is_empty() {
            s.seek(&w, query, next);
        }
    });
    let ui = bind();
    w.on_join_place(move |id| {
        let (w, s) = ui();
        let s = s.borrow();
        if !s.linked {
            w.set_info(people::OFFLINE.into());
        } else if s.send(&w, Cmd::Join(id.into())) {
            w.set_notice("Gruba katılınıyor…".into());
            w.set_info("Gruba katılınıyor…".into());
        }
    });
    let desk = |cmd: fn() -> Cmd| {
        let ui = bind();
        move || {
            let (w, s) = ui();
            let s = s.borrow();
            if s.linked {
                s.send(&w, cmd());
            } else {
                w.set_info(people::OFFLINE.into());
            }
        }
    };
    w.on_open_desk(desk(|| Cmd::Desk));
    w.on_new_member(desk(|| Cmd::NewMember));
    let on = |cmd: fn(tokio_xmpp::jid::BareJid) -> Cmd| {
        let ui = bind();
        move |id: slint::SharedString| {
            let (w, s) = ui();
            let s = s.borrow();
            if !s.linked {
                w.set_info(people::OFFLINE.into());
            } else if let Some(who) = address(&id) {
                w.set_info("".into());
                s.send(&w, cmd(who));
            }
        }
    };
    w.on_reset_member(on(Cmd::Password));
    w.on_delete_member(on(Cmd::Delete));
}
