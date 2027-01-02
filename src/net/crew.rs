//! Grup yönetimi: üyeler, yetkiler ve grubun adı.
use super::*;
use crate::words::say;
use tokio_xmpp::parsers::muc::user::Affiliation;

const RANKS: [&str; 4] = ["none", "member", "admin", "owner"];

/// Grubun bir üyesi. Yetki: 0 konuk, 1 üye, 2 yönetici, 3 kurucu.
pub struct Mate {
    /// Gerçek adresi, grup gizliyorsa boş.
    pub jid: String,
    pub name: String,
    pub rank: u8,
    pub here: bool,
    pub me: bool,
}
pub(super) fn rank(affiliation: &Affiliation) -> u8 {
    match affiliation {
        Affiliation::Owner => 3,
        Affiliation::Admin => 2,
        Affiliation::Member => 1,
        _ => 0,
    }
}
impl Room {
    /// Gruptaki birinin yetkisi, sunucunun gönderdiği durumdan öğrenilir.
    pub(super) fn post(&mut self, nick: &str, user: &MucUser, here: bool) {
        let Some(item) = user.items.first() else {
            return;
        };
        let rank = rank(&item.affiliation);
        if here {
            self.posts.insert(nick.into(), rank);
        } else {
            self.posts.remove(nick);
        }
        if let Some(jid) = item.jid.as_ref().map(|j| j.to_bare().to_string()) {
            if rank > 0 {
                self.crew.insert(jid, rank);
            } else {
                self.crew.remove(&jid);
            }
        }
    }
}
impl Session {
    /// Üye listesini sunucudan ister. Sonra gelen değişiklikler de gösterilir.
    pub(super) async fn ask_crew(&mut self, room: BareJid) {
        let Some(state) = self.rooms.get_mut(&room).filter(|r| r.joined) else {
            return;
        };
        state.watched = true;
        self.show_crew(&room);
        for (rank, name) in RANKS.iter().enumerate().skip(1) {
            let item =
                Element::builder("item", ADMIN).attr("affiliation".try_into().unwrap(), *name);
            let query = Element::builder("query", ADMIN).append(item).build();
            let ask = Ask::Crew(room.clone(), rank as u8);
            self.ask(Some(room.clone().into()), IqRequest::Get(query), ask)
                .await;
        }
    }
    pub(super) fn crew_answer(&mut self, room: BareJid, rank: u8, payload: Option<Element>) {
        // Sunucu listeyi üyelere kapatmış olabilir, içeridekiler yine bilinir.
        let (Some(state), Some(list)) = (self.rooms.get_mut(&room), payload) else {
            return;
        };
        let all = list.children().filter_map(|i| address(i.attr("jid")?));
        let all = all.map(|j| j.to_string()).collect::<HashSet<_>>();
        state.crew.retain(|j, r| *r != rank || all.contains(j));
        state.crew.extend(all.into_iter().map(|j| (j, rank)));
        self.show_crew(&room);
    }
    pub(super) fn show_crew(&self, room: &BareJid) {
        let Some(state) = self.rooms.get(room).filter(|r| r.watched) else {
            return;
        };
        let me = self.me.to_string();
        let mut here = HashSet::new();
        let mut all = vec![];
        for (nick, rank) in &state.posts {
            match state.jids.get(nick) {
                Some(jid) => {
                    if here.insert(jid.clone()) && !state.crew.contains_key(jid) {
                        all.push((jid.clone(), nick.clone(), *rank));
                    }
                }
                None => all.push((String::new(), nick.clone(), *rank)),
            }
        }
        let crew = state.crew.iter();
        all.extend(crew.map(|(jid, rank)| (jid.clone(), self.title(jid), *rank)));
        let mine = state.posts.get(&state.nick).copied();
        let mine = mine.or_else(|| state.crew.get(&me).copied());
        let mut all = all
            .into_iter()
            .map(|(jid, name, rank)| Mate {
                here: jid.is_empty() || here.contains(&jid),
                me: jid == me || (jid.is_empty() && name == state.nick),
                jid,
                name,
                rank,
            })
            .collect::<Vec<_>>();
        all.sort_by_cached_key(|m| (std::cmp::Reverse(m.rank), fold(&m.name), m.jid.clone()));
        let update = Update::Crew(room.to_string(), mine.unwrap_or_default(), all);
        self.emit.emit(update);
    }
    /// Üyenin yetkisini değiştirir, 0 gruptan çıkarır.
    pub(super) async fn set_rank(&mut self, room: BareJid, who: BareJid, rank: u8) {
        let Some(name) = RANKS.get(rank as usize) else {
            return;
        };
        let item = Element::builder("item", ADMIN)
            .attr("affiliation".try_into().unwrap(), *name)
            .attr("jid".try_into().unwrap(), who.as_str());
        let query = Element::builder("query", ADMIN).append(item).build();
        let ask = Ask::Rank(room.clone(), who, rank);
        self.ask(Some(room.into()), IqRequest::Set(query), ask)
            .await;
    }
    pub(super) async fn ranked(&mut self, room: BareJid, who: BareJid, rank: u8, failed: bool) {
        if failed {
            self.emit
                .failed("Sunucu bu değişikliği kabul etmedi. Yetkin yetmiyor olabilir.");
            return;
        }
        let name = self.title(&who.to_string());
        let Some(state) = self.rooms.get_mut(&room) else {
            return;
        };
        let who = who.to_string();
        // Sonraki şifreli mesajdan önce üye listesi yenilenir.
        state.people_at = None;
        if rank > 0 {
            state.crew.insert(who.clone(), rank);
        } else {
            state.crew.remove(&who);
            state.people.remove(&who);
        }
        let inside = state.jids.iter().filter(|(_, jid)| **jid == who);
        let inside = inside.map(|(nick, _)| nick.clone());
        let inside = inside.filter(|nick| state.posts.contains_key(nick));
        let inside = inside.collect::<Vec<_>>();
        // Üyeye özel grupta yetkisi alınan zaten çıkar.
        if rank == 0 && state.private != Some(true) {
            for nick in inside {
                let item = Element::builder("item", ADMIN)
                    .attr("nick".try_into().unwrap(), nick.as_str())
                    .attr("role".try_into().unwrap(), "none");
                let query = Element::builder("query", ADMIN).append(item).build();
                let to = Some(room.clone().into());
                self.ask(to, IqRequest::Set(query), Ask::Ignore).await;
            }
        }
        self.show_crew(&room);
        self.emit.emit(Update::Notice(match rank {
            0 => say!("{} gruptan çıkarıldı.", name),
            1 => say!("{} artık yönetici değil.", name),
            2 => say!("{} artık yönetici.", name),
            _ => say!("{} artık kurucu.", name),
        }));
    }
    /// Ad, grubun diğer ayarları korunarak değiştirilir. Önce şimdiki ayarlar alınır.
    pub(super) async fn rename(&mut self, room: BareJid, name: String) {
        let query = Element::bare("query", OWNER);
        let to = Some(room.clone().into());
        self.ask(to, IqRequest::Get(query), Ask::Form(room, name))
            .await;
    }
    pub(super) async fn form(&mut self, room: BareJid, name: String, payload: Option<Element>) {
        const NAME: &str = "muc#roomconfig_roomname";
        let form = payload.as_ref().and_then(|p| {
            let form = p.children().find(|c| c.is("x", ns::DATA_FORMS))?;
            DataForm::try_from(form.clone()).ok()
        });
        let Some(mut form) = form else {
            return self.renamed(room, name, true).await;
        };
        form.type_ = DataFormType::Submit;
        (form.title, form.instructions) = (None, None);
        form.fields
            .retain(|f| f.var.as_deref().is_some_and(|v| v != NAME) && !f.values.is_empty());
        for field in &mut form.fields {
            field.options.clear();
            field.media.clear();
            (field.label, field.desc, field.required) = (None, None, false);
        }
        form.fields.push(Field::text_single(NAME, &name));
        let query = Element::builder("query", OWNER).append(Element::from(form));
        let to = Some(room.clone().into());
        let ask = Ask::Renamed(room, name);
        self.ask(to, IqRequest::Set(query.build()), ask).await;
    }
    pub(super) async fn renamed(&mut self, room: BareJid, name: String, failed: bool) {
        if failed {
            self.emit
                .failed("Grubun adı değiştirilemedi. Adı yalnız kurucu değiştirebilir.");
            return;
        }
        self.name(&room, Some(name));
        if let Some(nick) = self.rooms.get(&room).map(|r| r.nick.clone()) {
            self.save(&room, &nick).await;
        }
        self.emit
            .emit(Update::Notice("Grubun adı değiştirildi.".into()));
    }
    /// Çıkarıldığımız grup hesabın listesinden düşer, geçmişi bu cihazda kalır.
    pub(super) async fn expelled(&mut self, room: &BareJid) {
        let id = room.to_string();
        if self.metas.contains_key(&id) {
            self.meta(&id).kept = false;
        }
        self.unkeep(room).await;
    }
    /// Grubu hesabın yer imlerinden siler.
    pub(super) async fn unkeep(&mut self, room: &BareJid) {
        let retract = pubsub::PubSub::Retract(pubsub::Retract {
            node: NodeName(ns::BOOKMARKS2.into()),
            notify: true,
            items: vec![pubsub::Item {
                id: Some(ItemId(room.to_string())),
                publisher: None,
                payload: None,
            }],
        });
        self.ask(None, IqRequest::Set(retract.into()), Ask::Ignore)
            .await;
    }
}
