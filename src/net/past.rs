//! Cihazda saklanan geçmiş: açılış, kayıt, eski mesajlar, arama, silme ve yedek.
//! `seen` belleğin gördüğü bölümdür, gerisi `Store` içinde durur ve gerekince geri çağrılır.
use super::*;
use crate::store::{self, Store};
use serde::{Deserialize, Serialize};

/// Ekrana tek seferde verilen eski mesaj.
const STEP: usize = 50;
/// Açılışta bir sohbetin okunmamışları için en çok bu kadar mesaj verilir.
const UNREAD: usize = 500;
/// Arama sonucundan geriye en çok bu kadar mesaj açılır.
const REACH: usize = 1700;
/// Gösterilen en çok arama sonucu.
const HITS: usize = 100;
const DAY: i64 = 24 * 3600 * 1000;

/// Sohbetin mesaj dışında saklanan bilgileri.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Meta {
    pub name: String,
    pub group: bool,
    /// Grup hesabın yer imlerinde duruyordu.
    pub kept: bool,
    /// Kişi listesinde.
    pub listed: bool,
    /// Kişi isteğimizi henüz onaylamadı.
    pub waiting: bool,
    /// Kişi bizi eklemek istiyor.
    pub asked: bool,
    /// Kullanıcı kişiyi engelledi.
    pub blocked: bool,
    /// Listenin başında durur.
    pub pinned: bool,
    /// Grup herkese açık, yalnız adımız geçince haber verir.
    pub open: bool,
    /// Profil fotoğrafının kimliği.
    pub face: String,
    /// Kişinin başka uygulamalarda verilmiş etiketleri.
    pub groups: Vec<String>,
    pub read: i64,
    /// Kullanıcı bu ana kadarki geçmişi sildi.
    pub cleared: i64,
    /// Sunucuda daha eski mesaj yok.
    pub start: bool,
}
/// Yedeğin satırları.
#[derive(Serialize, Deserialize)]
enum Item {
    Head {
        account: String,
        cursors: HashMap<String, (i64, String)>,
    },
    Chat(String, Meta),
    Row(String, Box<Seen>),
}
/// Arama sonucu.
pub struct Hit {
    pub chat: String,
    pub uid: i32,
    pub who: String,
    pub text: String,
    pub time: String,
}
/// Aramada büyük küçük harf ve Türkçe ı/i ayrımı yapılmaz.
pub fn fold(text: &str) -> String {
    let small = text.chars().flat_map(char::to_lowercase);
    let small = small.filter(|c| *c != '\u{307}');
    small.map(|c| if c == 'ı' { 'i' } else { c }).collect()
}
/// Eşleşen yeri içeren kısa parça.
fn excerpt(text: &str, query: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let at = fold(&line).find(query).unwrap_or(0);
    let at = fold(&line)[..at].chars().count().saturating_sub(24);
    let cut = line.chars().skip(at).take(160).collect::<String>();
    if at > 0 { format!("…{cut}") } else { cut }
}

impl Seen {
    pub(super) fn line(&self, chat: &str) -> Line {
        let show = |text: &str| if self.gone { "" } else { text }.to_owned();
        let mine = self.reactions.iter().find(|r| r.0.0);
        let time = chrono::DateTime::from_timestamp_millis(self.at).unwrap_or_default();
        Line {
            uid: self.uid,
            gone: self.gone,
            chat: chat.into(),
            sender: self.sender.clone(),
            text: show(&self.body),
            link: show(&self.link),
            own: self.own,
            unread: self.unread && !self.gone,
            secure: self.secure,
            at: self.at,
            time: clock(time.with_timezone(&chrono::Local)),
            quote: self.quote.clone().filter(|_| !self.gone),
            edited: self.patched || self.edited > i64::MIN,
            call: self.call,
            tick: self.tick,
            reactions: about::counts(&self.reactions),
            mine: mine.and_then(|r| r.2.first().cloned()).unwrap_or_default(),
        }
    }
    pub(super) fn now(&self) -> String {
        about::shown(&self.body, &self.link)
    }
}
fn load(kept: store::Kept) -> Option<Seen> {
    let seen = serde_json::from_slice::<Seen>(&kept.body?);
    let seen = seen.inspect_err(|e| eprintln!("Turna: kayıt okunamadı: {e}"));
    Some(Seen {
        uid: kept.id,
        at: kept.at,
        ..seen.ok()?
    })
}

impl Session {
    /// Kasayı ve geçmişi açar. Geçmişte gösterilecek bir şey varsa `true`.
    pub(super) fn unlock_vault(&mut self, dir: &std::path::Path, key: &[u8; 32]) -> bool {
        let vault = match Vault::open(dir, &self.me.to_string(), key) {
            Ok(vault) => vault,
            Err(e) => {
                eprintln!("Turna: şifreleme kasası: {e}");
                self.emit
                    .failed("Şifreleme anahtarları açılamadı. Mesajların şifrelenmez.");
                return false;
            }
        };
        for (chat, on) in vault.modes() {
            self.emit.emit(Update::Secure(chat, on));
        }
        let store = Store::open(vault.place(), key);
        self.vault = Some(vault);
        let opened = store.and_then(|store| {
            self.shelf = Some(store.shelf());
            self.boot(store)
        });
        opened.unwrap_or_else(|e| {
            eprintln!("Turna: geçmiş açılamadı: {e}");
            self.store = None;
            self.emit
                .failed("Saklanan sohbet geçmişi açılamadı. Yeni mesajlar saklanmıyor.");
            false
        })
    }
    fn boot(&mut self, store: Store) -> store::Result<bool> {
        self.uid = store.last()?;
        for data in store.chats()? {
            let (chat, meta) = serde_json::from_slice::<(String, Meta)>(&data)?;
            if meta.listed || !meta.name.is_empty() {
                self.names.insert(chat.clone(), meta.name.clone());
            }
            self.metas.insert(chat, meta);
        }
        let note = |name| store.note(name);
        if let Some(saved) = note("yer").and_then(|n| serde_json::from_slice(&n).ok()) {
            self.newest = saved;
            self.saved = self.newest.clone();
        }
        if let Some(days) = note("sure").and_then(|n| serde_json::from_slice(&n).ok()) {
            self.days = days;
        }
        let spare = note("yedek");
        self.store = Some(store);
        self.boot_spare(spare);
        self.emit.emit(Update::Keeping(self.days));
        self.prune();
        self.show_all()
    }
    /// Saklanan bütün sohbetleri ekrana verir.
    fn show_all(&mut self) -> store::Result<bool> {
        let mut any = false;
        for (chat, meta) in self.metas.clone() {
            if meta.group {
                let name = (!meta.name.is_empty()).then_some(meta.name);
                self.emit.emit(Update::Group(chat.clone(), name, None));
            } else if meta.listed {
                let update = Update::Contact(chat.clone(), meta.name, meta.waiting);
                self.emit.emit(update);
            }
            if meta.asked {
                self.emit.emit(Update::Asked(chat.clone(), true));
            }
            if meta.blocked {
                self.emit.emit(Update::Blocked(chat.clone(), true));
            }
            if meta.pinned {
                self.emit.emit(Update::Pinned(chat.clone(), true));
            }
            if !meta.face.is_empty() {
                self.recall_face(&chat, &meta.face);
            }
            self.emit.emit(Update::Read(chat.clone(), meta.read));
            let Some(store) = &self.store else { break };
            let mut most = STEP;
            let mut rows = store.before(&chat, None, STEP + 1)?;
            if rows.len() > STEP && rows.last().is_some_and(|r| r.at > meta.read) {
                rows = store.before(&chat, None, UNREAD + 1)?;
                let unread = rows.iter().take_while(|r| r.at > meta.read).count();
                most = unread.clamp(STEP, UNREAD);
            }
            let more = rows.len() > most;
            rows.truncate(most);
            any |= meta.group || meta.listed || !rows.is_empty();
            self.show(&chat, rows, more);
        }
        Ok(any)
    }
    /// Saklanan mesajları belleğe ve ekrana alır.
    fn show(&mut self, chat: &str, rows: Vec<store::Kept>, more: bool) {
        if let Some(last) = rows.last() {
            self.edge.insert(chat.into(), (last.at, last.id));
        }
        let seen = self.seen.entry(chat.into()).or_default();
        let mut lines = vec![];
        for row in rows {
            let old = match seen.iter().find(|s| s.uid == row.id) {
                Some(s) => s,
                None => {
                    let Some(s) = load(row) else { continue };
                    seen.push_front(s);
                    &seen[0]
                }
            };
            lines.push(old.line(chat));
        }
        lines.reverse();
        let start = self.metas.get(chat).is_some_and(|m| m.start);
        let more = match (more, start || self.floored.contains(chat)) {
            (true, _) => Some(true),
            (false, true) => Some(false),
            // Gerisini sunucu bilir.
            (false, false) => None,
        };
        self.emit.emit(Update::Past(chat.into(), lines, more));
    }
    /// Yeni mesajın ekrandaki en eski yeri.
    pub(super) fn reach(&mut self, chat: &str, at: i64, uid: i32) {
        let edge = self.edge.entry(chat.into()).or_insert((at, uid));
        *edge = (*edge).min((at, uid));
    }
    pub(super) fn meta(&mut self, chat: &str) -> &mut Meta {
        self.fresh.insert(chat.into());
        self.metas.entry(chat.into()).or_default()
    }
    pub(super) fn is_group(&self, chat: &str) -> bool {
        address(chat).is_some_and(|j| self.rooms.contains_key(&j))
            || self.metas.get(chat).is_some_and(|m| m.group)
    }
    pub(super) fn note_read(&mut self, chat: &str, at: i64) {
        if self.metas.get(chat).is_none_or(|m| m.read < at) {
            self.meta(chat).read = at;
        }
    }
    pub(super) fn touch(&mut self, chat: &str, uid: i32) {
        self.dirty.insert((chat.into(), uid));
    }
    /// Değişenleri diske yazar. Her olaydan sonra çağrılır.
    pub(super) fn commit(&mut self) {
        let Some(store) = &mut self.store else {
            self.dirty.clear();
            self.fresh.clear();
            return;
        };
        // Arşiv yarım işlendiyse kalınan yer yazılmaz, kapanınca kaçan mesaj kaybolur.
        let settled = self.ready && self.held.is_empty();
        let moved = self.newest.iter().filter(|(archive, last)| {
            settled
                && !self.catching.contains_key(*archive)
                && self.saved.get(*archive) != Some(last)
        });
        let moved = moved.map(|(a, l)| (a.clone(), l.clone()));
        let moved = moved.collect::<Vec<_>>();
        if self.dirty.is_empty() && self.fresh.is_empty() && moved.is_empty() {
            return;
        }
        let mut rows = vec![];
        for (chat, uid) in &self.dirty {
            let all = self.seen.get(chat).into_iter().flatten();
            let Some(s) = all.rev().find(|s| s.uid == *uid && !s.hidden) else {
                continue;
            };
            if !self.metas.contains_key(chat) {
                self.metas.insert(chat.clone(), Meta::default());
                self.fresh.insert(chat.clone());
            }
            rows.push(store::Row {
                chat: chat.clone(),
                id: s.uid,
                at: s.at,
                stanza: s.stanza.clone(),
                archive: s.archive.clone(),
                body: serde_json::to_vec(s).unwrap_or_default(),
            });
        }
        let grown = !rows.is_empty();
        let chats = self.fresh.iter().filter_map(|chat| {
            let data = serde_json::to_vec(&(chat, self.metas.get(chat)?)).ok()?;
            Some((chat.clone(), data))
        });
        let chats = chats.collect::<Vec<_>>();
        let mut saved = self.saved.clone();
        saved.extend(moved);
        let place = serde_json::to_vec(&saved).unwrap_or_default();
        match store.write(&rows, &chats, &[("yer", place)]) {
            Ok(()) => {
                self.saved = saved;
                self.dirty.clear();
                self.fresh.clear();
                self.unsaved = false;
                if grown {
                    self.spare_changed();
                }
            }
            Err(e) => {
                eprintln!("Turna: geçmiş yazılamadı: {e}");
                // Değişiklikler durur, sonraki olayda yeniden denenir.
                if !std::mem::replace(&mut self.unsaved, true) {
                    self.emit
                        .failed("Mesajlar bu cihaza kaydedilemiyor. Boş alanı kontrol et.");
                }
            }
        }
    }
    /// Saklanan mesajı belleğe geri çağırır. Yalnız izi kaldıysa `true` döner.
    pub(super) fn recall(&mut self, chat: &str, id: &str) -> bool {
        let known = |s: &Seen| s.stanza == id || s.archive == id;
        let seen = self.seen.get(chat);
        if id.is_empty() || seen.is_some_and(|all| all.iter().any(known)) {
            return false;
        }
        let Some(store) = &self.store else {
            return false;
        };
        let rows = store.find(chat, id).unwrap_or_else(|e| {
            eprintln!("Turna: geçmişte aranamadı: {e}");
            vec![]
        });
        let mut erased = false;
        for row in rows {
            if row.body.is_none() {
                erased = true;
            } else if let Some(s) = load(row) {
                let seen = self.seen.entry(chat.into()).or_default();
                if !seen.iter().any(|k| k.uid == s.uid) {
                    seen.push_front(s);
                }
            }
        }
        erased
    }
    /// Silinen veya saklama süresini aşan eski mesaj yeniden gösterilmez.
    pub(super) fn skips(&mut self, a: &Arrival, at: i64) -> bool {
        if a.old && at <= self.floor(&a.chat) {
            self.floored.insert(a.chat.clone());
            return true;
        }
        let (id, archive) = (a.id.clone(), a.archive.clone());
        let erased = self.recall(&a.chat, &id);
        self.recall(&a.chat, &archive) || erased
    }
    fn floor(&self, chat: &str) -> i64 {
        let cleared = self.metas.get(chat).map_or(0, |m| m.cleared);
        cleared.max(self.cutoff())
    }
    fn cutoff(&self) -> i64 {
        match self.days {
            0 => 0,
            days => chrono::Local::now().timestamp_millis() - days as i64 * DAY,
        }
    }
    /// Silinen mesajların çözülmüş metnini ve saklanan dosyalarını da kaldırır.
    fn discard(&mut self, bodies: Vec<Vec<u8>>) {
        if !bodies.is_empty() {
            self.spare_changed();
        }
        let mut secrets = vec![];
        for body in bodies {
            if let Ok(s) = serde_json::from_slice::<Seen>(&body) {
                if let Some(shelf) = self.shelf.as_ref().filter(|_| !s.link.is_empty()) {
                    shelf.remove(&s.link);
                }
                secrets.extend(s.secrets);
            }
        }
        self.wipe_texts(&secrets);
    }
    /// Saklama süresi dolanları siler.
    pub(super) fn prune(&mut self) {
        self.pruned = Instant::now();
        let until = self.cutoff();
        let Some(store) = self.store.as_mut().filter(|_| until > 0) else {
            return;
        };
        match store.prune(until) {
            Ok(gone) if gone.is_empty() => {}
            Ok(gone) => {
                self.discard(gone);
                for seen in self.seen.values_mut() {
                    seen.retain(|s| s.at >= until);
                }
                self.dirty.retain(|(chat, uid)| {
                    let seen = self.seen.get(chat).into_iter().flatten();
                    seen.clone().any(|s| s.uid == *uid)
                });
                self.emit.emit(Update::Pruned(until));
            }
            Err(e) => eprintln!("Turna: eski mesajlar silinemedi: {e}"),
        }
    }
    pub(super) fn keep_for(&mut self, days: u32) {
        let Some(store) = &mut self.store else {
            self.emit.failed("Bu cihazda geçmiş saklanamıyor.");
            return;
        };
        let note = serde_json::to_vec(&days).unwrap_or_default();
        if let Err(e) = store.write(&[], &[], &[("sure", note)]) {
            eprintln!("Turna: saklama süresi: {e}");
            self.emit.failed("Ayar kaydedilemedi.");
            return;
        }
        self.days = days;
        self.floored.clear();
        self.emit.emit(Update::Keeping(days));
        self.prune();
    }
    /// Sohbetin geçmişini bu cihazdan siler.
    pub(super) fn clear_chat(&mut self, chat: &str) {
        self.commit();
        let last = self.seen.get(chat).into_iter().flatten();
        let last = last.map(|s| s.at).max().unwrap_or_default();
        if let Some(store) = &mut self.store {
            match store.clear(chat) {
                Ok(gone) => self.discard(gone),
                Err(e) => {
                    eprintln!("Turna: geçmiş silinemedi: {e}");
                    self.emit.failed("Geçmiş silinemedi. Tekrar dene.");
                    return;
                }
            }
        }
        self.drop_memory(chat);
        self.oldest.remove(chat);
        let meta = self.meta(chat);
        meta.cleared = meta.cleared.max(last);
        meta.read = meta.read.max(last);
        meta.start = true;
        self.late.remove(chat);
        shared::clear(chat);
        self.emit.emit(Update::Cleared(chat.into()));
    }
    fn drop_memory(&mut self, chat: &str) {
        self.seen.remove(chat);
        self.edge.remove(chat);
        self.later.remove(chat);
        self.dirty.retain(|(c, _)| c != chat);
    }
    /// Ayrılınan grup bu cihazda iz bırakmaz.
    pub(super) fn forget_chat(&mut self, chat: &str) {
        self.drop_memory(chat);
        self.metas.remove(chat);
        self.fresh.remove(chat);
        self.saved.remove(chat);
        if let Some(store) = &mut self.store {
            match store.remove(chat) {
                Ok(gone) => self.discard(gone),
                Err(e) => eprintln!("Turna: grup geçmişi silinemedi: {e}"),
            }
        }
    }
    /// Cihazda duran eski mesajları gösterir. Kalmadıysa `false`.
    pub(super) fn older_kept(&mut self, chat: &str) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let edge = self.edge.get(chat).copied();
        let mut rows = store.before(chat, edge, STEP + 1).unwrap_or_default();
        if rows.is_empty() {
            return false;
        }
        let more = rows.len() > STEP;
        rows.truncate(STEP);
        self.show(chat, rows, more);
        true
    }
    /// Arşivde bu sohbetin bilinen en eski mesajı.
    pub(super) fn first_known(&self, chat: &str) -> Option<String> {
        let kept = self.store.as_ref().and_then(|s| s.first(chat).ok()?);
        if let Some(seen) = kept.and_then(load) {
            return Some(seen.archive);
        }
        let seen = self.seen.get(chat)?.iter();
        let first = seen.filter(|s| !s.archive.is_empty()).min_by_key(|s| s.at);
        Some(first?.archive.clone())
    }
    /// Arama sonucuna kadar olan mesajları açar.
    pub(super) fn open_until(&mut self, chat: &str, uid: i32) {
        let edge = self.edge.get(chat).copied();
        let edge = edge.unwrap_or((i64::MAX, i32::MAX));
        let found = self
            .store
            .as_ref()
            .and_then(|s| s.distance(chat, uid, edge).ok()?);
        match found {
            Some(0) => {}
            Some(count) if count <= REACH => {
                let store = self.store.as_ref().unwrap();
                let most = count + STEP / 2;
                let mut rows = store.before(chat, Some(edge), most + 1).unwrap_or_default();
                let more = rows.len() > most;
                rows.truncate(most);
                self.show(chat, rows, more);
            }
            Some(_) => self.emit.emit(Update::Notice(
                "Bu mesaj çok geride kaldı, sohbette açılamıyor.".into(),
            )),
            None => self.emit.failed("Bu mesaj artık yok."),
        }
    }
    /// Arama ayrı bağlantıyla yapılır, mesaj alışverişi durmaz.
    pub(super) fn find(&self, query: String) {
        let Some(Ok(store)) = self.store.as_ref().map(Store::twin) else {
            self.emit.emit(Update::Found(query, vec![]));
            return;
        };
        let chats = self.metas.keys().cloned().collect::<Vec<_>>();
        let emit = self.emit.clone();
        tokio::task::spawn_blocking(move || {
            let mut hits = vec![];
            let want = fold(query.trim());
            let result = store.walk(&chats, |chat, id, body| {
                let Ok(s) = serde_json::from_slice::<Seen>(&body) else {
                    return true;
                };
                let text = match s.link.as_str() {
                    "" => s.body.clone(),
                    link => format!("{} · {}", photo::label(link), photo::name(link)),
                };
                if !s.gone && !s.locked && fold(&text).contains(&want) {
                    hits.push(Hit {
                        chat: chat.into(),
                        uid: id,
                        who: if s.own {
                            "Sen".into()
                        } else {
                            s.sender.clone()
                        },
                        text: excerpt(&text, &want),
                        time: s.line(chat).time,
                    });
                }
                hits.len() < HITS
            });
            if let Err(e) = result {
                eprintln!("Turna: arama: {e}");
            }
            emit.emit(Update::Found(query, hits));
        });
    }
    /// Geçmişin parolalı yedeğini hazırlar. Anahtarlar ve hesap parolası yedeğe girmez.
    pub(super) fn backup(&mut self, password: String) {
        let emit = self.emit.clone();
        self.packed(password, move |data| emit.emit(Update::Backup(data)));
    }
    pub(super) fn packed(
        &mut self,
        password: String,
        done: impl FnOnce(Option<Vec<u8>>) + Send + 'static,
    ) {
        self.commit();
        let Some(Ok(store)) = self.store.as_ref().map(Store::twin) else {
            return done(None);
        };
        let metas = self.metas.clone();
        let head = Item::Head {
            account: self.me.to_string(),
            cursors: self.saved.clone(),
        };
        tokio::task::spawn_blocking(move || {
            let data = store::pack(&password, |out| {
                let mut put = |item: &Item| -> store::Result<()> {
                    serde_json::to_writer(&mut *out, item)?;
                    Ok(out.write_all(b"\n")?)
                };
                put(&head)?;
                let chats = metas.keys().cloned().collect::<Vec<_>>();
                for (chat, meta) in metas {
                    put(&Item::Chat(chat, meta))?;
                }
                let mut result = Ok(());
                store.walk(&chats, |chat, _, body| {
                    let Ok(mut s) = serde_json::from_slice::<Seen>(&body) else {
                        return true;
                    };
                    s.secrets.clear();
                    result = put(&Item::Row(chat.into(), Box::new(s)));
                    result.is_ok()
                })?;
                result
            });
            let data = data.inspect_err(|e| eprintln!("Turna: yedek: {e}"));
            done(data.ok());
        });
    }
    pub(super) fn restore(&self, data: Vec<u8>, password: String) {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let plain = store::unpack(&password, &data);
            let _ = inner.send(Inner::Restored(plain));
        });
    }
    /// Yedeği geçmişe katar. Var olan mesaj yinelenmez, okunamayanın yerine yedekteki geçer.
    pub(super) async fn restored(&mut self, plain: Result<Vec<u8>, &'static str>) {
        let done = match plain {
            Ok(data) => self.restore_all(vec![data]).await,
            Err(e) => Err(e),
        };
        let done = done.map_err(Into::into);
        self.emit.emit(Update::Restored(done));
    }
    /// Açılmış yedekleri geçmişe katar, eklenen mesaj sayısını verir.
    pub(super) async fn restore_all(&mut self, all: Vec<Vec<u8>>) -> Result<usize, &'static str> {
        let mut count = 0;
        let mut cursors = HashMap::<String, (i64, String)>::new();
        for data in all {
            let (more, places) = self.merge(&data)?;
            count += more;
            for (archive, place) in places {
                // Boşluk en yeni yedekten sonra başlar.
                let last = cursors.entry(archive).or_insert_with(|| place.clone());
                if last.0 < place.0 {
                    *last = place;
                }
            }
        }
        self.emit.emit(Update::Reset);
        self.seen.clear();
        self.edge.clear();
        if let Err(e) = self.show_all() {
            eprintln!("Turna: geçmiş gösterilemedi: {e}");
        }
        // Yedek ile bugün arasında kalan boşluk arşivden doldurulur.
        for (archive, (_, id)) in cursors {
            let room = address(&archive);
            if archive.is_empty() || room.as_ref().is_some_and(|r| self.rooms.contains_key(r)) {
                self.history(room, Page::Fill(id, 1000)).await;
            }
        }
        Ok(count)
    }
    #[allow(clippy::type_complexity)]
    fn merge(
        &mut self,
        data: &[u8],
    ) -> Result<(usize, HashMap<String, (i64, String)>), &'static str> {
        const BAD: &str = "Yedek okunamadı. Daha yeni bir Turna sürümüyle alınmış olabilir.";
        const FULL: &str = "Yedek kaydedilemedi. Boş alanı kontrol et.";
        self.commit();
        let mut items = serde_json::Deserializer::from_slice(data).into_iter::<Item>();
        let Some(Ok(Item::Head { account, cursors })) = items.next() else {
            return Err(BAD);
        };
        if account != self.me.to_string() {
            return Err("Bu yedek başka bir hesaba ait.");
        }
        let items = items.collect::<Result<Vec<_>, _>>().map_err(|_| BAD)?;
        let cutoff = self.cutoff();
        let Some(store) = &mut self.store else {
            return Err("Bu cihazda geçmiş saklanamıyor.");
        };
        let (mut rows, mut metas, mut next) = (vec![], self.metas.clone(), self.uid);
        for item in items {
            match item {
                Item::Head { .. } => return Err(BAD),
                Item::Chat(chat, old) => {
                    let meta = metas.entry(chat).or_insert_with(|| Meta {
                        name: old.name,
                        group: old.group,
                        ..Meta::default()
                    });
                    meta.read = meta.read.max(old.read);
                    // Yedekten bilerek geri getirilen geçmiş, eski silmeye takılmaz.
                    meta.cleared = 0;
                    meta.start = old.start;
                }
                Item::Row(_, s) if s.at < cutoff => {}
                // Kullanıcının tek tek sildiği mesaj geri gelmez.
                Item::Row(chat, s)
                    if self
                        .vault
                        .as_ref()
                        .is_some_and(|v| v.hides(&format!("{chat}/{}", s.id))) => {}
                Item::Row(chat, mut s) => {
                    let mut twins = vec![];
                    for id in [&s.archive, &s.stanza] {
                        if !id.is_empty() {
                            twins.extend(store.find(&chat, id).map_err(|_| FULL)?);
                        }
                    }
                    let mut id = None;
                    let mut better = true;
                    for twin in twins {
                        let found = twin.id;
                        match load(twin) {
                            Some(t) if t.own != s.own || t.sender != s.sender => continue,
                            Some(t) => better = t.locked && !s.locked,
                            // Silinmiş mesajın yalnız izi duruyor.
                            None => {}
                        }
                        id = Some(found);
                        break;
                    }
                    if !better {
                        continue;
                    }
                    let id = id.unwrap_or_else(|| {
                        next += 1;
                        next
                    });
                    s.uid = id;
                    rows.push(store::Row {
                        chat,
                        id,
                        at: s.at,
                        stanza: s.stanza.clone(),
                        archive: s.archive.clone(),
                        body: serde_json::to_vec(&s).map_err(|_| BAD)?,
                    });
                }
            }
        }
        let chats = metas.iter().filter_map(|(chat, meta)| {
            Some((chat.clone(), serde_json::to_vec(&(chat, meta)).ok()?))
        });
        let chats = chats.collect::<Vec<_>>();
        store.write(&rows, &chats, &[]).map_err(|_| FULL)?;
        (self.metas, self.uid) = (metas, next);
        for (chat, meta) in &self.metas {
            if !meta.name.is_empty() {
                self.names.entry(chat.clone()).or_insert(meta.name.clone());
            }
        }
        Ok((rows.len(), cursors))
    }
    /// Fotoğraf veya ses. Cihazda duruyorsa internete çıkılmaz.
    pub(super) fn fetch(&self, url: String) {
        let (emit, shelf) = (self.emit.clone(), self.shelf.clone());
        tokio::task::spawn_blocking(move || {
            let kept = shelf.as_ref().and_then(|s| s.get(&url));
            let data = kept.or_else(|| {
                let data = photo::download(&url).ok()?;
                if let Some(shelf) = &shelf {
                    shelf.put(&url, &data);
                }
                Some(data)
            });
            emit.emit(if photo::kind(&url) == photo::Kind::Voice {
                Update::Voice(url, data.map(Sound::new))
            } else {
                let pixels = data.and_then(|d| photo::view(&d).ok());
                Update::Photo(url, pixels)
            });
        });
    }
    /// Sohbet açılınca daha önce açılmış fotoğraflar kendiliğinden görünür.
    pub(super) fn cached(&self, urls: Vec<String>) {
        let (emit, shelf) = (self.emit.clone(), self.shelf.clone());
        tokio::task::spawn_blocking(move || {
            for url in urls {
                let data = shelf.as_ref().and_then(|s| s.get(&url));
                if let Some(pixels) = data.and_then(|d| photo::view(&d).ok()) {
                    emit.emit(Update::Photo(url, Some(pixels)));
                }
            }
        });
    }
    /// Bağlantı yokken yapılabilenler. Gerisi bağlanınca sırayla yapılır.
    pub(super) fn offline(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Older(chat) => {
                if !self.older_kept(&chat) {
                    let start = self.metas.get(&chat).is_some_and(|m| m.start);
                    self.emit.emit(Update::Older(chat, !start));
                }
            }
            Cmd::Read(chat, tell) => {
                self.read_here(&chat);
                self.stash.push(Cmd::Read(chat, tell));
            }
            Cmd::Find(query) => self.find(query),
            Cmd::Until(chat, uid) => self.open_until(&chat, uid),
            Cmd::Cached(urls) => self.cached(urls),
            Cmd::Pin(chat, on) => self.pin(chat, on),
            Cmd::Fetch(url) => self.fetch(url),
            Cmd::Clear(chat) => self.clear_chat(&chat),
            Cmd::Keep(days) => self.keep_for(days),
            Cmd::Backup(password) => self.backup(password),
            Cmd::Restore(data, password) => self.restore(data, password),
            Cmd::SpareNow => {}
            // Kopukken başlatılan arama, bağlantı gelince kendiliğinden çalmasın.
            Cmd::Call(_) | Cmd::Watch(_) | Cmd::PickUp | Cmd::Hang => {}
            Cmd::Mute(_) | Cmd::Camera(_) | Cmd::Flip => {}
            other => self.stash.push(other),
        }
    }
    pub(super) fn pin(&mut self, chat: String, on: bool) {
        self.meta(&chat).pinned = on;
        self.emit.emit(Update::Pinned(chat, on));
    }
    pub(super) fn read_here(&mut self, chat: &str) {
        let last = self.seen.get(chat).into_iter().flatten().map(|s| s.at);
        if let Some(last) = last.max() {
            self.note_read(chat, last);
        }
    }
}

#[test]
fn search_ignores_turkish_case() {
    assert!(fold("IĞDIR İli").contains(&fold("ığdır ili")));
    assert!(fold("Işık").contains(&fold("isik").replace('s', "ş")));
    let long = format!("{} Turna geldi", "uzun ".repeat(30));
    let cut = excerpt(&long, &fold("turna"));
    assert!(cut.starts_with('…') && cut.contains("Turna geldi"));
    assert_eq!(excerpt("Göl\nkenarı", "göl"), "Göl kenarı");
}
