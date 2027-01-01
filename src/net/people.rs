//! Kişi listesi (roster), eklenme istekleri ve çevrimiçi bilgisi.
use super::*;
use tokio_xmpp::parsers::{
    blocking::{Block, BlocklistResult, Unblock},
    presence::Show,
    roster::{Ask as Pending, Group, Item, Subscription},
};

impl Session {
    fn roster(&self, jid: BareJid, name: String, subscription: Subscription) -> IqRequest {
        // Başka uygulamada verilmiş etiketler ad değişince kaybolmasın.
        let meta = self.metas.get(&jid.to_string());
        let groups = meta.map(|m| m.groups.clone()).unwrap_or_default();
        let item = Item {
            jid,
            name: (!name.is_empty()).then_some(name),
            subscription,
            ask: Pending::None,
            groups: groups.into_iter().map(Group).collect(),
            approved: None,
        };
        let roster = Roster {
            ver: None,
            items: vec![item],
        };
        IqRequest::Set(roster.into())
    }
    async fn subscription(&mut self, jid: &BareJid, type_: Type) {
        let presence = Presence::new(type_).with_to(Jid::from(jid.clone()));
        self.send(presence).await;
    }
    /// Kişiyi ekler veya adını değiştirir.
    pub(super) async fn save_person(&mut self, jid: BareJid, name: String) {
        let chat = jid.to_string();
        if jid == self.me {
            self.emit.failed("Kendi adresini ekleyemezsin.");
            return;
        }
        if self.is_group(&chat) {
            self.emit
                .failed("Bu bir grup adresi. Gruba katıl'ı kullan.");
            return;
        }
        let meta = self.metas.get(&chat).cloned().unwrap_or_default();
        let request = self.roster(jid.clone(), name, Subscription::None);
        self.ask(None, request, Ask::Person(chat)).await;
        if meta.asked {
            self.subscription(&jid, Type::Subscribed).await;
            self.asked(&jid, false);
        }
        if !meta.listed {
            self.subscription(&jid, Type::Subscribe).await;
        }
    }
    pub(super) async fn remove_person(&mut self, jid: BareJid) {
        let chat = jid.to_string();
        let request = self.roster(jid, String::new(), Subscription::Remove);
        self.ask(None, request, Ask::Person(chat)).await;
    }
    /// Eklenme isteğini yanıtlar. Kabul, kişiyi listeye de alır.
    pub(super) async fn answer(&mut self, jid: BareJid, yes: bool) {
        if yes {
            let meta = self.metas.get(&jid.to_string());
            let name = meta.map(|m| m.name.clone()).unwrap_or_default();
            self.save_person(jid, name).await;
        } else {
            self.subscription(&jid, Type::Unsubscribed).await;
            self.asked(&jid, false);
        }
    }
    fn asked(&mut self, jid: &BareJid, on: bool) {
        let chat = jid.to_string();
        if self.metas.get(&chat).is_some_and(|m| m.asked) != on {
            self.meta(&chat).asked = on;
            self.emit.emit(Update::Asked(chat, on));
        }
    }
    /// Sunucudaki listenin bir satırı.
    fn person(&mut self, item: Item) {
        let chat = item.jid.to_string();
        if item.subscription == Subscription::Remove {
            return self.unlisted(&chat);
        }
        let name = item.name.unwrap_or_default();
        let sees = matches!(item.subscription, Subscription::To | Subscription::Both);
        let seen = matches!(item.subscription, Subscription::From | Subscription::Both);
        self.names.insert(chat.clone(), name.clone());
        let groups = item.groups.into_iter().map(|g| g.0).collect::<Vec<_>>();
        let same =
            |m: &past::Meta| m.listed && m.name == name && m.waiting != sees && m.groups == groups;
        if !self.metas.get(&chat).is_some_and(same) {
            let meta = self.meta(&chat);
            meta.groups = groups;
            (meta.name, meta.listed, meta.waiting) = (name.clone(), true, !sees);
        }
        if seen {
            self.asked(&item.jid, false);
        }
        self.emit.emit(Update::Contact(chat, name, !sees));
    }
    fn unlisted(&mut self, chat: &str) {
        self.names.remove(chat);
        self.online.remove(chat);
        if self.metas.get(chat).is_some_and(|m| m.listed) {
            let meta = self.meta(chat);
            (meta.listed, meta.waiting) = (false, false);
            meta.name.clear();
        }
        self.drop_face(chat);
        self.emit.emit(Update::Unlisted(chat.into()));
    }
    pub(super) fn whole_roster(&mut self, roster: Roster) {
        let all = roster.items.iter().map(|i| i.jid.to_string());
        let all = all.collect::<HashSet<_>>();
        let gone = self
            .metas
            .iter()
            .filter(|(c, m)| m.listed && !all.contains(*c));
        for chat in gone.map(|(c, _)| c.clone()).collect::<Vec<_>>() {
            self.unlisted(&chat);
        }
        for item in roster.items {
            self.person(item);
        }
    }
    /// Listedeki değişiklik. Yalnız kendi sunucumuzdan kabul edilir.
    pub(super) async fn pushed(&mut self, from: Option<Jid>, id: String, payload: Element) {
        if from.as_ref().is_some_and(|f| f.to_bare() != self.me) {
            return;
        }
        if let Ok(roster) = Roster::try_from(payload) {
            for item in roster.items {
                self.person(item);
            }
        }
        let answer = Iq::Result {
            to: from,
            id,
            from: None,
            payload: None,
        };
        self.send(answer).await;
    }
    /// Kişiyi sunucuda engeller (XEP-0191). Hesabın bütün cihazlarında geçerlidir.
    pub(super) async fn block(&mut self, jid: BareJid, on: bool) {
        if !self.blocking {
            self.emit.failed("Sunucun kişi engellemeyi desteklemiyor.");
            return;
        }
        let chat = jid.to_string();
        if jid == self.me || self.is_group(&chat) {
            return;
        }
        let items = vec![jid.into()];
        let request = if on {
            IqRequest::Set(Block { items }.into())
        } else {
            IqRequest::Set(Unblock { items }.into())
        };
        self.ask(None, request, Ask::Block(chat, on)).await;
    }
    pub(super) fn mark_blocked(&mut self, chat: &str, on: bool) {
        if self.metas.get(chat).is_some_and(|m| m.blocked) == on {
            return;
        }
        self.meta(chat).blocked = on;
        if on {
            self.online.remove(chat);
            self.late.remove(chat);
            shared::clear(chat);
            if let Some(jid) = address(chat) {
                self.asked(&jid, false);
            }
        }
        self.emit.emit(Update::Blocked(chat.into(), on));
    }
    /// Sunucudaki engel listesinin tamamı.
    pub(super) fn blocklist(&mut self, payload: Option<Element>) {
        let Some(Ok(list)) = payload.map(BlocklistResult::try_from) else {
            return;
        };
        self.blocking = true;
        let all = list.items.iter().map(Jid::to_string);
        let all = all.filter(|j| address(j).is_some()).collect::<HashSet<_>>();
        self.unblock_others(&all);
        for chat in all {
            self.mark_blocked(&chat, true);
        }
    }
    fn unblock_others(&mut self, keep: &HashSet<String>) {
        let old = self.metas.iter().filter(|(_, m)| m.blocked);
        let old = old.map(|(c, _)| c.clone()).filter(|c| !keep.contains(c));
        for chat in old.collect::<Vec<_>>() {
            self.mark_blocked(&chat, false);
        }
    }
    /// Başka bir cihazda değişen engel. Yalnız kendi sunucumuzdan kabul edilir.
    pub(super) async fn blocks_pushed(&mut self, from: Option<Jid>, id: String, list: Element) {
        if from.as_ref().is_some_and(|f| f.to_bare() != self.me) {
            return;
        }
        let on = list.is("block", ns::BLOCKING);
        let items = if on {
            Block::try_from(list).map(|b| b.items)
        } else {
            Unblock::try_from(list).map(|u| u.items)
        };
        if let Ok(items) = items {
            // Boş kaldırma isteği bütün engelleri kaldırır.
            if !on && items.is_empty() {
                self.unblock_others(&HashSet::new());
            }
            for jid in items.iter().map(Jid::to_string) {
                if address(&jid).is_some() {
                    self.mark_blocked(&jid, on);
                }
            }
        }
        let answer = Iq::Result {
            to: from,
            id,
            from: None,
            payload: None,
        };
        self.send(answer).await;
    }
    /// Grup dışından gelen durum bilgisi.
    pub(super) async fn person_presence(&mut self, from: Jid, presence: Presence) {
        let jid = from.to_bare();
        let chat = jid.to_string();
        if jid == self.me || self.is_group(&chat) {
            return;
        }
        let listed = self.metas.get(&chat).is_some_and(|m| m.listed);
        let state = match presence.type_ {
            // Eklediğimiz kişi bizi de ekliyorsa yeniden sorulmaz.
            Type::Subscribe if listed => {
                return self.subscription(&jid, Type::Subscribed).await;
            }
            Type::Subscribe => {
                if self.metas.get(&chat).is_none_or(|m| !m.asked) {
                    let text = "Seni kişilerine eklemek istiyor.";
                    shared::notify(&chat, &self.title(&chat), text, false);
                }
                return self.asked(&jid, true);
            }
            Type::None => match presence.show {
                None | Some(Show::Chat) => 3,
                Some(Show::Away | Show::Xa) => 2,
                Some(Show::Dnd) => 1,
            },
            Type::Unavailable => 0,
            _ => return,
        };
        if !listed {
            return;
        }
        let place = from.resource().map(|r| r.as_str().to_owned());
        if state > 0 && self.online.get(&chat).is_none_or(HashMap::is_empty) {
            // Engel veya kopukluk yüzünden alınamayan anahtarlar yeniden denenir.
            self.broken.retain(|(who, _)| *who != chat);
            if self.devices.get(&chat).is_some_and(|d| d.ids.is_empty()) {
                self.devices.remove(&chat);
            }
        }
        let all = self.online.entry(chat.clone()).or_default();
        all.insert(place.unwrap_or_default(), state);
        all.retain(|_, state| *state > 0);
        let best = all.values().max().copied().unwrap_or_default();
        self.emit.emit(Update::Presence(chat, best));
    }
}
