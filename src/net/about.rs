//! Var olan bir mesaja bağlı olanlar: yanıt, düzenleme, tepki, iletildi, okundu ve yazıyor.
use super::*;
use crate::words::tr;

pub(super) const REPLY: &str = "urn:xmpp:reply:0";
pub(super) const MARKERS: &str = "urn:xmpp:chat-markers:0";
const FALLBACKS: &str = "urn:xmpp:fallback:0";
/// Kullanıcının yazmadığı iletilerin kimliği. Bunların hatası gösterilmez.
pub(super) const SIDE: &str = "turna-ek-";
/// Hedefi henüz gelmemiş en çok değişiklik, sohbet başına.
const LATER: usize = 1000;

/// Gönderilen metnin bağlandığı mesaj.
pub(super) enum About {
    Reply {
        id: String,
        to: String,
        quote: String,
        secure: bool,
    },
    Edit {
        id: String,
        secure: bool,
    },
}
impl About {
    /// Gönderilecek metin ve ek bilgiler. Şifreli mesaj şifresiz yazılana sızmaz.
    pub(super) fn wrap(&self, text: &str, sealed: bool) -> Option<(String, Vec<Element>)> {
        match self {
            About::Edit { secure: true, .. } if !sealed => None,
            About::Edit { id, .. } => Some((
                text.into(),
                vec![element("replace", ns::MESSAGE_CORRECT, &[("id", id)])],
            )),
            About::Reply {
                id,
                to,
                quote,
                secure,
            } => {
                let mut list = vec![element("reply", REPLY, &[("to", to), ("id", id)])];
                if *secure && !sealed {
                    return Some((text.into(), list));
                }
                // Yanıtı bilmeyen uygulamalar alıntıyı metin olarak görür.
                let quote = quote
                    .lines()
                    .map(|l| format!("> {l}\n"))
                    .collect::<String>();
                let end = quote.chars().count().to_string();
                let range = element("body", FALLBACKS, &[("start", "0"), ("end", &end)]);
                let mut mark = element("fallback", FALLBACKS, &[("for", REPLY)]);
                mark.append_child(range);
                list.push(mark);
                Some((quote + text, list))
            }
        }
    }
    pub(super) fn target(&self) -> (Option<String>, Option<Link>) {
        match self {
            About::Edit { id, .. } => (Some(id.clone()), None),
            About::Reply { id, .. } => (None, Some((id.clone(), None))),
        }
    }
}
/// Yanıtlanan mesajın kimliği ve metindeki alıntının yeri.
pub(super) type Link = (String, Option<(usize, usize)>);
pub(super) enum Act {
    Edit {
        text: String,
        file: bool,
        secure: bool,
        secret: String,
    },
    React(Vec<String>),
    Delivered,
    Read,
}
pub(super) struct Change {
    pub own: bool,
    pub sender: String,
    pub who: Option<String>,
    pub id: String,
    pub group: bool,
    /// Şimdi oldu. Geçmişten gelen değişiklik bunun üzerine yazamaz.
    pub live: bool,
    pub at: i64,
    pub act: Act,
}
impl Change {
    fn fits(&self, s: &Seen) -> bool {
        if self.id.is_empty() {
            return false;
        }
        match &self.act {
            // Yalnız yazan düzenler, şifreli mesaj şifresiz istekle değişmez.
            Act::Edit { secure, .. } => {
                let author = match (&self.who, &s.who) {
                    (Some(a), Some(b)) => a == b && (self.group || self.sender == s.sender),
                    _ => self.sender == s.sender,
                };
                s.stanza == self.id && s.own == self.own && author && (*secure || !s.secure)
            }
            Act::React(_) if self.group => s.archive == self.id,
            Act::React(_) => s.stanza == self.id,
            Act::Delivered | Act::Read => s.own && !self.own && s.stanza == self.id,
        }
    }
    /// Daha yeni bir değişiklik uygulanmadıysa zamanını yazar.
    fn newer(&self, last: &mut i64) -> bool {
        let newer = self.live || self.at >= *last;
        if newer {
            *last = if self.live { i64::MAX } else { self.at };
        }
        newer
    }
}
pub(super) fn element(name: &str, ns: &str, attrs: &[(&str, &str)]) -> Element {
    let start = Element::builder(name, ns);
    let add = |b: tokio_xmpp::minidom::ElementBuilder, (key, value): &(&str, &str)| {
        b.attr((*key).try_into().unwrap(), *value)
    };
    attrs.iter().fold(start, add).build()
}
pub(super) fn replaces(msg: &Message) -> Option<String> {
    let found = msg.payloads.iter();
    let mut found = found.filter(|p| p.is("replace", ns::MESSAGE_CORRECT));
    Some(found.next()?.attr("id")?.to_owned())
}
pub(super) fn replies(msg: &Message) -> Option<Link> {
    let reply = msg.payloads.iter().find(|p| p.is("reply", REPLY))?;
    let range = || {
        let mut marks = msg.payloads.iter().filter(|p| p.is("fallback", FALLBACKS));
        let mark = marks.find(|p| p.attr("for") == Some(REPLY))?;
        let body = mark.children().find(|c| c.name() == "body")?;
        let number = |key| body.attr(key)?.parse::<usize>().ok();
        Some((number("start")?, number("end")?))
    };
    Some((reply.attr("id")?.to_owned(), range()))
}
pub(super) fn asks(msg: &Message, name: &str, ns: &str) -> bool {
    msg.payloads.iter().any(|p| p.is(name, ns))
}
/// Alıntıyı metinden çıkarır. Aralık karakterle sayılır.
fn cut(text: &mut String, (start, end): (usize, usize)) -> Option<String> {
    let byte = |n: usize| {
        let mut all = text.char_indices().map(|(at, _)| at);
        all.nth(n)
            .or_else(|| (n == text.chars().count()).then_some(text.len()))
    };
    let (start, end) = (byte(start)?, byte(end)?);
    if start >= end {
        return None;
    }
    let quote = text.drain(start..end).collect::<String>();
    let lines = quote.lines().map(|l| {
        let l = l.strip_prefix('>').unwrap_or(l);
        l.strip_prefix(' ').unwrap_or(l)
    });
    Some(lines.collect::<Vec<_>>().join("\n").trim().to_owned())
}
fn short(text: &str) -> String {
    let mut out = text.chars().take(200).collect::<String>();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

impl Session {
    /// Yanıt veya düzenleme. Hedef bulunamazsa metin taslağa döner.
    pub(super) async fn about(&mut self, to: BareJid, text: String, uid: i32, edit: bool) {
        let group = self.rooms.contains_key(&to);
        let chat = to.to_string();
        let target = self.seen.get(&chat).into_iter().flatten();
        let target = target.clone().find(|s| s.uid == uid && !s.gone);
        let about = target.and_then(|s| {
            let secure = s.secure;
            if edit {
                let id = s.stanza.clone();
                return (s.own && !id.is_empty()).then_some(About::Edit { id, secure });
            }
            let id = if group { &s.archive } else { &s.stanza };
            let to = match (group, s.own) {
                (true, _) => format!("{chat}/{}", s.sender),
                (_, true) => self.me.to_string(),
                _ => chat.clone(),
            };
            (!id.is_empty()).then(|| About::Reply {
                id: id.clone(),
                to,
                quote: short(&s.now()),
                secure,
            })
        });
        let Some(about) = about else {
            self.emit.emit(Update::Unsent(chat, text));
            self.emit.failed(if edit {
                "Bu mesaj artık düzenlenemiyor."
            } else {
                "Bu mesaj artık yanıtlanamıyor."
            });
            return;
        };
        self.outbox.push_back(Out {
            to,
            text,
            file: None,
            link: None,
            about: Some(about),
        });
        self.pump().await;
    }
    fn side(&self, to: &BareJid, payloads: Vec<Element>, store: bool) -> Message {
        let to = Some(to.clone());
        let mut msg = match to.as_ref().is_some_and(|t| self.rooms.contains_key(t)) {
            true => Message::groupchat(to.map(Into::into)),
            false => Message::chat(to.map(Into::into)),
        };
        msg.id = Some(Id(format!("{SIDE}{}", random())));
        msg.payloads = payloads;
        let hint = if store { "store" } else { "no-store" };
        msg.payloads.push(Element::bare(hint, HINTS));
        msg
    }
    /// Aynı tepki ikinci kez seçilirse geri alınır.
    pub(super) async fn react(&mut self, chat: String, uid: i32, emoji: String) {
        let Some(to) = address(&chat) else { return };
        let group = self.rooms.contains_key(&to);
        let target = self.seen.get(&chat).into_iter().flatten();
        let target = target.clone().find(|s| s.uid == uid && !s.gone);
        let found = target.map(|s| {
            let mine = s.reactions.iter().find(|r| r.0.0).map(|r| &r.2);
            let again = mine.is_some_and(|m| m.contains(&emoji));
            let id = if group { &s.archive } else { &s.stanza };
            (id.clone(), again)
        });
        let Some((id, again)) = found.filter(|f| !f.0.is_empty()) else {
            self.emit.failed("Bu mesaja tepki verilemiyor.");
            return;
        };
        let list = if again { vec![] } else { vec![emoji] };
        let mut reactions = element("reactions", ns::REACTIONS, &[("id", &id)]);
        for emoji in &list {
            let one = Element::builder("reaction", ns::REACTIONS).append(emoji.as_str());
            reactions.append_child(one.build());
        }
        let msg = self.side(&to, vec![reactions], true);
        if !self.send(msg).await {
            self.emit
                .failed("Bağlantı zayıf. Tepki, bağlantı geri gelince gönderilecek.");
        }
        // Grubun yansıttığı tepki de buradan geçer.
        if !group {
            let change = Change {
                own: true,
                sender: String::new(),
                who: None,
                id,
                group,
                live: true,
                at: 0,
                act: Act::React(list),
            };
            self.change(&chat, change);
        }
    }
    /// Yabancıya çevrimiçi olduğumuz söylenmez: kişi listede olmalı veya ona yazmış olmalıyız.
    pub(super) fn knows(&self, chat: &str) -> bool {
        self.names.contains_key(chat)
            || self.is_group(chat)
            || self.seen.get(chat).is_some_and(|s| s.iter().any(|s| s.own))
    }
    pub(super) async fn typing(&mut self, to: BareJid, on: bool) {
        if self.knows(&to.to_string()) {
            let name = if on { "composing" } else { "paused" };
            let msg = self.side(&to, vec![Element::bare(name, ns::CHATSTATES)], false);
            self.send(msg).await;
        }
    }
    pub(super) async fn received(&mut self, to: BareJid, id: &str) {
        if self.knows(&to.to_string()) {
            let payload = element("received", ns::RECEIPTS, &[("id", id)]);
            let msg = self.side(&to, vec![payload], true);
            self.send(msg).await;
        }
    }
    /// Kişi sohbetinde okunan son mesajı karşı tarafa bildirir.
    pub(super) async fn tell_read(&mut self, chat: &str) {
        let Some(to) = address(chat).filter(|j| !self.rooms.contains_key(j)) else {
            return;
        };
        let last = self.seen.get(chat).into_iter().flatten();
        let last = last.clone().filter(|s| !s.own && s.markable);
        let Some(id) = last.max_by_key(|s| s.at).map(|s| s.stanza.clone()) else {
            return;
        };
        if self.knows(chat) && self.told_read.insert(chat.into(), id.clone()) != Some(id.clone()) {
            let payload = element("displayed", MARKERS, &[("id", &id)]);
            let msg = self.side(&to, vec![payload], true);
            self.send(msg).await;
        }
    }
    /// Değişikliği uygular. Hedefi bulunamazsa geri verir.
    pub(super) fn change(&mut self, chat: &str, change: Change) -> Option<Change> {
        self.recall(chat, &change.id);
        let seen = self.seen.entry(chat.into()).or_default();
        let Some(at) = seen.iter().position(|s| change.fits(s)) else {
            return Some(change);
        };
        self.dirty.insert((chat.into(), seen[at].uid));
        let target = &mut seen[at];
        let (uid, gone) = (target.uid, target.gone);
        match &change.act {
            Act::Edit {
                text, file, secret, ..
            } => {
                if gone {
                    let secret = secret.clone();
                    self.wipe_texts(&[secret]);
                    return None;
                }
                if !secret.is_empty() && !target.secrets.contains(secret) {
                    target.secrets.push(secret.clone());
                }
                if change.newer(&mut target.edited) {
                    let link = photo::link(text, *file).unwrap_or_default();
                    target.body = text.clone();
                    target.link = link.clone();
                    self.emit
                        .emit(Update::Edited(chat.into(), uid, text.clone(), link));
                }
            }
            Act::React(_) if gone => {}
            Act::React(list) => {
                let who = (change.own, change.sender.clone());
                let all = &mut target.reactions;
                let at = all.iter().position(|r| r.0 == who).unwrap_or_else(|| {
                    all.push((who, i64::MIN, vec![]));
                    all.len() - 1
                });
                if change.newer(&mut all[at].1) {
                    all[at].2 = list.clone();
                    let counts = counts(all);
                    let mine = all.iter().find(|r| r.0.0);
                    let mine = mine.and_then(|r| r.2.first().cloned()).unwrap_or_default();
                    self.emit
                        .emit(Update::Reacted(chat.into(), uid, counts, mine));
                }
            }
            Act::Delivered => {
                if target.tick < 1 {
                    target.tick = 1;
                    self.emit.emit(Update::Ticked(chat.into(), uid, 1));
                }
            }
            Act::Read => {
                // Okunan mesajdan öncekiler de okunmuştur.
                let until = target.at;
                let last = self.read_to.entry(chat.into()).or_insert(until);
                *last = until.max(*last);
                for s in seen.iter_mut().filter(|s| s.own && s.at <= until) {
                    if s.tick < 2 {
                        s.tick = 2;
                        self.dirty.insert((chat.into(), s.uid));
                        self.emit.emit(Update::Ticked(chat.into(), s.uid, 2));
                    }
                }
            }
        }
        None
    }
    /// Arşiv sondan başa gelir, değişiklik hedefinden önce çıkabilir.
    pub(super) fn defer(&mut self, chat: &str, change: Change) {
        let later = self.later.entry(chat.into()).or_default();
        if later.len() >= LATER {
            later.remove(0);
        }
        later.push(change);
    }
    /// Yeni gelen mesajı bekleyen değişiklikleri uygular.
    pub(super) fn settle(&mut self, chat: &str) {
        let Some(s) = self.seen.get(chat).and_then(|s| s.back()) else {
            return;
        };
        let (uid, own, at) = (s.uid, s.own, s.at);
        let Some(later) = self.later.get_mut(chat) else {
            return self.settle_read(chat, uid, own, at);
        };
        let ready = later.extract_if(.., |c| c.fits(s)).collect::<Vec<_>>();
        for change in ready {
            self.change(chat, change);
        }
        self.settle_read(chat, uid, own, at);
    }
    fn settle_read(&mut self, chat: &str, uid: i32, own: bool, at: i64) {
        if own && self.read_to.get(chat).is_some_and(|last| at <= *last) {
            let seen = self.seen.get_mut(chat).into_iter().flatten();
            for s in seen.filter(|s| s.uid == uid) {
                s.tick = 2;
            }
            self.touch(chat, uid);
            self.emit.emit(Update::Ticked(chat.into(), uid, 2));
        }
    }
    /// Alıntıyı metinden ayırır. Yanıtlanan mesaj biliniyorsa kendi metni gösterilir.
    pub(super) fn quote(&self, a: &mut Arrival) -> Option<(String, String)> {
        let (id, range) = a.reply.take()?;
        let said = range.and_then(|r| cut(&mut a.text, r)).unwrap_or_default();
        let mut seen = self.seen.get(&a.chat).into_iter().flatten();
        let target = seen.find(|s| !id.is_empty() && (s.archive == id || s.stanza == id));
        let Some(s) = target else {
            let said = if said.is_empty() {
                tr("Eski bir mesaj").into()
            } else {
                short(&said)
            };
            return Some((String::new(), said));
        };
        let who = if s.own {
            tr("Sen").into()
        } else if s.sender.is_empty() {
            self.title(&a.chat)
        } else {
            s.sender.clone()
        };
        let text = if s.gone {
            tr("Silinen mesaj").into()
        } else {
            short(&s.now())
        };
        Some((who, text))
    }
    /// Gövdesiz bilgileri işler. İleti yalnız bundan ibaretse `true` döner.
    pub(super) fn noted(
        &mut self,
        msg: &Message,
        chat: &str,
        by: &Gone,
        live: bool,
        at: i64,
    ) -> bool {
        let id = |p: &Element| p.attr("id").unwrap_or_default().to_owned();
        let act = msg.payloads.iter().find_map(|p| {
            if p.is("reactions", ns::REACTIONS) {
                let list = p.children().filter(|c| c.name() == "reaction");
                let list = list.map(|c| c.text().trim().to_owned());
                // Tepki yerine uzun metin gönderilemesin.
                let list = list.filter(|t| crate::only_emoji(t) && t.chars().count() <= 12);
                return Some((id(p), Act::React(list.take(10).collect())));
            }
            let person = !by.group && by.sender.is_empty();
            if person && p.is("received", ns::RECEIPTS) {
                Some((id(p), Act::Delivered))
            } else if person && p.is("displayed", MARKERS) {
                Some((id(p), Act::Read))
            } else {
                None
            }
        });
        let Some((id, act)) = act else { return false };
        let change = Change {
            own: by.own,
            sender: by.sender.clone(),
            who: by.who.clone(),
            id,
            group: by.group,
            live,
            at,
            act,
        };
        if let Some(change) = self.change(chat, change) {
            self.defer(chat, change);
        }
        true
    }
}
/// Her tepkiden kaç tane var.
pub(super) fn counts(all: &[Reacted]) -> Vec<(String, usize)> {
    let mut counts = Vec::<(String, usize)>::new();
    for emoji in all.iter().flat_map(|r| &r.2) {
        match counts.iter_mut().find(|c| c.0 == *emoji) {
            Some(c) => c.1 += 1,
            None => counts.push((emoji.clone(), 1)),
        }
    }
    counts
}
/// Alıntıda ve bildirimde görünen metin.
pub(super) fn shown(text: &str, link: &str) -> String {
    if link.is_empty() {
        text.into()
    } else {
        photo::label(link).into()
    }
}

#[test]
fn quotes_are_cut() {
    let about = About::Reply {
        id: "1".into(),
        to: "a@x".into(),
        quote: "Göl 🦩\niki".into(),
        secure: true,
    };
    let (mut text, list) = about.wrap("tamam", true).unwrap();
    assert_eq!(text, "> Göl 🦩\n> iki\ntamam");
    let mut msg = Message::chat(None);
    msg.payloads = list;
    let (id, range) = replies(&msg).unwrap();
    assert_eq!(id, "1");
    assert_eq!(cut(&mut text, range.unwrap()).unwrap(), "Göl 🦩\niki");
    assert_eq!(text, "tamam");
    for bad in [(0, 99), (3, 3), (4, 2)] {
        assert!(cut(&mut text, bad).is_none() && text == "tamam");
    }
    // Şifreli mesajın metni şifresiz yanıta girmez, düzenlemesi şifresiz gitmez.
    assert_eq!(about.wrap("tamam", false).unwrap().0, "tamam");
    let edit = About::Edit {
        id: "1".into(),
        secure: true,
    };
    assert!(edit.wrap("x", false).is_none() && edit.wrap("x", true).is_some());
}
#[test]
fn only_authors_edit() {
    let seen = Seen {
        who: Some("ada@x".into()),
        stanza: "1".into(),
        secure: true,
        ..Default::default()
    };
    let change = |who: &str, own, secure| Change {
        own,
        sender: String::new(),
        who: Some(who.into()),
        id: "1".into(),
        group: false,
        live: true,
        at: 0,
        act: Act::Edit {
            text: "yeni".into(),
            file: false,
            secure,
            secret: String::new(),
        },
    };
    assert!(change("ada@x", false, true).fits(&seen));
    assert!(!change("efe@x", false, true).fits(&seen));
    assert!(!change("ada@x", true, true).fits(&seen));
    assert!(!change("ada@x", false, false).fits(&seen));
}
