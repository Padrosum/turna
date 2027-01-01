//! Kalıcı sohbet geçmişi, açılmış fotoğraflar ve parolalı yedek.
//! Mesajlar SQLite'ta durur. İçerik, adresler ve kimlikler şifreli veya anahtarlı özettir,
//! açıkta yalnız zaman ve sıra vardır.
use crate::omemo::{bytes, cipher, hex, seal, unseal};
use crate::shared::{private_dir, private_file};
use ring::{
    aead::{AES_256_GCM, LessSafeKey},
    hkdf, hmac, pbkdf2,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Tag = Vec<u8>;
/// Saklanan fotoğraf ve seslerin toplam sınırı.
const SHELF: u64 = 500 << 20;
/// Silinen geçmişten izi kalan mesaj sayısı. Sunucu aynı mesajı yeniden verirse tanınır.
const TOMBS: u32 = 200;
const MAGIC: &[u8] = b"TURNA-YEDEK-1\n";
const ROUNDS: u32 = 600_000;
const CHUNK: usize = 1 << 20;
/// Açılmış yedeğin en büyük boyutu.
const LARGEST: u64 = 1 << 30;

/// Kasa anahtarından türetilen, yalnız geçmişte kullanılan anahtarlar.
#[derive(Clone)]
struct Lock {
    key: LessSafeKey,
    tag: hmac::Key,
}
impl Lock {
    fn new(secret: &[u8; 32]) -> Result<Self> {
        let root = hkdf::Salt::new(hkdf::HKDF_SHA256, b"turna gecmis").extract(secret);
        let derive = |label: &[u8]| -> Result<[u8; 32]> {
            let mut out = [0; 32];
            root.expand(&[label], hkdf::HKDF_SHA256)
                .and_then(|okm| okm.fill(&mut out))
                .map_err(|_| "Anahtar türetilemedi")?;
            Ok(out)
        };
        Ok(Self {
            key: cipher(&AES_256_GCM, &derive(b"icerik")?)?,
            tag: hmac::Key::new(hmac::HMAC_SHA256, &derive(b"etiket")?),
        })
    }
    fn tag(&self, kind: &str, text: &str) -> Tag {
        let all = format!("{kind}\0{text}");
        hmac::sign(&self.tag, all.as_bytes()).as_ref()[..16].to_vec()
    }
    fn seal(&self, aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
        let nonce = bytes::<12>();
        Ok([&nonce[..], &seal(&self.key, nonce, aad, data)?].concat())
    }
    fn open(&self, aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
        let (nonce, body) = data.split_at_checked(12).ok_or("Kayıt kısa")?;
        unseal(&self.key, nonce, aad, body)
    }
}
/// Yazılacak mesaj. Kimlikler yalnız özet olarak saklanır.
pub struct Row {
    pub chat: String,
    pub id: i32,
    pub at: i64,
    pub stanza: String,
    pub archive: String,
    pub body: Vec<u8>,
}
/// Saklanan mesaj. Silinenin içeriği yoktur, yalnız izi kalır.
pub struct Kept {
    pub id: i32,
    pub at: i64,
    pub body: Option<Vec<u8>>,
}
pub struct Store {
    db: Connection,
    path: PathBuf,
    lock: Lock,
}
fn aad(chat: &[u8], id: i32) -> Vec<u8> {
    [chat, &id.to_be_bytes()].concat()
}
/// Geçmiş dosyalarını siler. `base`, hesabın kasa dosyasıdır.
pub fn wipe(base: &Path) {
    wipe_now(base);
    // Windows açık dosyayı silmez. Oturum kapanırken birkaç saniye daha denenir.
    #[cfg(windows)]
    if base.with_extension("db").exists() {
        let base = base.to_owned();
        std::thread::spawn(move || {
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(500));
                wipe_now(&base);
                if !base.with_extension("db").exists() {
                    return;
                }
            }
        });
    }
}
fn wipe_now(base: &Path) {
    for end in ["db", "db-wal", "db-shm", "db-bozuk"] {
        let _ = std::fs::remove_file(base.with_extension(end));
    }
    let _ = std::fs::remove_dir_all(base.with_extension("media"));
}

impl Store {
    pub fn open(base: &Path, secret: &[u8; 32]) -> Result<Self> {
        match Self::connect(base, Lock::new(secret)?) {
            Ok(store) if store.readable()? => Ok(store),
            // Kasa anahtarı değişmiş, bu kayıtlar bir daha açılamaz.
            Ok(store) => {
                drop(store);
                wipe(base);
                Self::connect(base, Lock::new(secret)?)?.marked()
            }
            Err(e) if broken(&*e) => {
                // Bozuk dosya silinmez, kenara alınır.
                let path = base.with_extension("db");
                std::fs::rename(&path, base.with_extension("db-bozuk"))?;
                for end in ["db-wal", "db-shm"] {
                    let _ = std::fs::remove_file(base.with_extension(end));
                }
                eprintln!("Turna: bozuk geçmiş kenara alındı: {e}");
                Self::connect(base, Lock::new(secret)?)?.marked()
            }
            Err(e) => Err(e),
        }
    }
    fn connect(base: &Path, lock: Lock) -> Result<Self> {
        let path = base.with_extension("db");
        // SQLite ek dosyalarını da bu izinle açar.
        private_file(&path)?;
        let db = Connection::open(&path)?;
        db.busy_timeout(Duration::from_secs(10))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA secure_delete=ON;
             PRAGMA temp_store=MEMORY;
             CREATE TABLE IF NOT EXISTS messages(
                id INTEGER PRIMARY KEY, chat BLOB NOT NULL, at INTEGER NOT NULL,
                stanza BLOB, archive BLOB, body BLOB);
             CREATE INDEX IF NOT EXISTS by_time ON messages(chat, at, id);
             CREATE INDEX IF NOT EXISTS by_stanza ON messages(chat, stanza);
             CREATE INDEX IF NOT EXISTS by_archive ON messages(chat, archive);
             CREATE INDEX IF NOT EXISTS by_age ON messages(at);
             CREATE TABLE IF NOT EXISTS chats(chat BLOB PRIMARY KEY, body BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS notes(name TEXT PRIMARY KEY, body BLOB NOT NULL);",
        )?;
        Ok(Self { db, path, lock })
    }
    /// Aynı dosyaya ikinci bağlantı. Arama ve yedek, ağı durdurmadan okur.
    pub fn twin(&self) -> Result<Self> {
        Self::connect(&self.path, self.lock.clone())
    }
    fn readable(&self) -> Result<bool> {
        let body = self.raw_note("anahtar")?;
        match body {
            Some(body) => Ok(self.lock.open(b"anahtar", &body).is_ok()),
            None => {
                self.mark()?;
                Ok(true)
            }
        }
    }
    fn mark(&self) -> Result<()> {
        put_note(&self.db, &self.lock, "anahtar", b"1")
    }
    fn marked(self) -> Result<Self> {
        self.mark()?;
        Ok(self)
    }
    fn raw_note(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let sql = "SELECT body FROM notes WHERE name=?";
        Ok(self.db.query_row(sql, [name], |r| r.get(0)).optional()?)
    }
    pub fn note(&self, name: &str) -> Option<Vec<u8>> {
        let body = self.raw_note(name).ok()??;
        self.lock.open(name.as_bytes(), &body).ok()
    }
    pub fn last(&self) -> Result<i32> {
        let sql = "SELECT coalesce(max(id), 0) FROM messages";
        Ok(self.db.query_row(sql, [], |r| r.get(0))?)
    }
    pub fn chats(&self) -> Result<Vec<Vec<u8>>> {
        let mut all = self.db.prepare("SELECT chat, body FROM chats")?;
        let rows = all.query_map([], |r| Ok((r.get::<_, Tag>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        let mut out = vec![];
        for row in rows {
            let (chat, body) = row?;
            out.push(self.lock.open(&chat, &body)?);
        }
        Ok(out)
    }
    /// Hepsi birlikte yazılır: arşivde kalınan yer, mesajlarından önce ilerleyemez.
    pub fn write(
        &mut self,
        rows: &[Row],
        chats: &[(String, Vec<u8>)],
        notes: &[(&str, Vec<u8>)],
    ) -> Result<()> {
        let lock = &self.lock;
        let tx = self.db.transaction()?;
        {
            let mut put = tx.prepare_cached(
                "INSERT INTO messages(id, chat, at, stanza, archive, body) VALUES(?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET stanza=excluded.stanza, archive=excluded.archive,
                 body=excluded.body",
            )?;
            let named = |id: &str| (!id.is_empty()).then(|| lock.tag("kimlik", id));
            for row in rows {
                let chat = lock.tag("sohbet", &row.chat);
                let body = lock.seal(&aad(&chat, row.id), &row.body)?;
                let (stanza, archive) = (named(&row.stanza), named(&row.archive));
                put.execute(params![row.id, chat, row.at, stanza, archive, body])?;
            }
            let mut put = tx.prepare_cached("INSERT OR REPLACE INTO chats VALUES(?,?)")?;
            for (chat, body) in chats {
                let chat = lock.tag("sohbet", chat);
                put.execute(params![chat, lock.seal(&chat, body)?])?;
            }
            for (name, body) in notes {
                put_note(&tx, lock, name, body)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    fn kept(&self, chat: &[u8], id: i32, at: i64, body: Option<Vec<u8>>) -> Result<Kept> {
        let body = body
            .map(|b| self.lock.open(&aad(chat, id), &b))
            .transpose()?;
        Ok(Kept { id, at, body })
    }
    fn select(&self, chat: &[u8], sql: &str, with: impl rusqlite::Params) -> Result<Vec<Kept>> {
        let mut all = self.db.prepare_cached(sql)?;
        let rows = all.query_map(with, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let mut out = vec![];
        for row in rows {
            let (id, at, body) = row?;
            match self.kept(chat, id, at, body) {
                Ok(row) => out.push(row),
                // Tek bozuk kayıt geri kalan geçmişi kapatmasın.
                Err(e) => eprintln!("Turna: kayıt {id} açılamadı: {e}"),
            }
        }
        Ok(out)
    }
    /// Mesajı kendi veya arşiv kimliğiyle bulur.
    pub fn find(&self, chat: &str, id: &str) -> Result<Vec<Kept>> {
        let (chat, id) = (self.lock.tag("sohbet", chat), self.lock.tag("kimlik", id));
        let sql = "SELECT id, at, body FROM messages WHERE chat=?1 AND stanza=?2
                   UNION SELECT id, at, body FROM messages WHERE chat=?1 AND archive=?2";
        self.select(&chat, sql, params![chat, id])
    }
    /// Verilen yerden önceki mesajlar, yeniden eskiye.
    pub fn before(&self, chat: &str, edge: Option<(i64, i32)>, most: usize) -> Result<Vec<Kept>> {
        let chat = self.lock.tag("sohbet", chat);
        let (at, id) = edge.unwrap_or((i64::MAX, i32::MAX));
        let sql = "SELECT id, at, body FROM messages WHERE chat=? AND (at, id) < (?, ?)
                   AND body IS NOT NULL ORDER BY at DESC, id DESC LIMIT ?";
        self.select(&chat, sql, params![chat, at, id, most as i64])
    }
    /// Verilen mesajdan `edge`e kadar kaç mesaj var. Mesaj yoksa boş.
    pub fn distance(&self, chat: &str, id: i32, edge: (i64, i32)) -> Result<Option<usize>> {
        let chat = self.lock.tag("sohbet", chat);
        let sql = "SELECT at FROM messages WHERE chat=? AND id=? AND body IS NOT NULL";
        let at = self
            .db
            .query_row(sql, params![chat, id], |r| r.get::<_, i64>(0));
        let Some(at) = at.optional()? else {
            return Ok(None);
        };
        let sql = "SELECT count(*) FROM messages WHERE chat=?1 AND body IS NOT NULL
                   AND (at, id) >= (?2, ?3) AND (at, id) < (?4, ?5)";
        let with = params![chat, at, id, edge.0, edge.1];
        let count = self.db.query_row(sql, with, |r| r.get::<_, i64>(0))?;
        Ok(Some(count as usize))
    }
    /// Sunucuda da duran en eski mesaj.
    pub fn first(&self, chat: &str) -> Result<Option<Kept>> {
        let chat = self.lock.tag("sohbet", chat);
        let sql = "SELECT id, at, body FROM messages WHERE chat=? AND archive IS NOT NULL
                   AND body IS NOT NULL ORDER BY at, id LIMIT 1";
        Ok(self.select(&chat, sql, params![chat])?.pop())
    }
    /// Mesajın içeriğini siler, izi kalır.
    pub fn erase(&self, id: i32) -> Result<()> {
        let sql = "UPDATE messages SET body=NULL WHERE id=?";
        self.db.execute(sql, [id])?;
        self.settle()
    }
    /// Sohbetin bütün mesajlarını siler. Silinenlerin içeriği döner.
    pub fn clear(&mut self, chat: &str) -> Result<Vec<Vec<u8>>> {
        let tag = self.lock.tag("sohbet", chat);
        let sql = "SELECT id, at, body FROM messages WHERE chat=? AND body IS NOT NULL";
        let gone = self.select(&tag, sql, params![tag])?;
        let tx = self.db.transaction()?;
        tx.execute("UPDATE messages SET body=NULL WHERE chat=?", [&tag])?;
        tx.execute(
            "DELETE FROM messages WHERE chat=?1 AND id NOT IN
             (SELECT id FROM messages WHERE chat=?1 ORDER BY at DESC, id DESC LIMIT ?2)",
            params![tag, TOMBS],
        )?;
        tx.commit()?;
        self.settle()?;
        Ok(gone.into_iter().filter_map(|k| k.body).collect())
    }
    /// Sohbeti izleriyle birlikte kaldırır.
    pub fn remove(&mut self, chat: &str) -> Result<Vec<Vec<u8>>> {
        let gone = self.clear(chat)?;
        let tag = self.lock.tag("sohbet", chat);
        self.db
            .execute("DELETE FROM messages WHERE chat=?", [&tag])?;
        self.db.execute("DELETE FROM chats WHERE chat=?", [&tag])?;
        self.settle()?;
        Ok(gone)
    }
    /// Verilen zamandan eski mesajları siler.
    pub fn prune(&mut self, until: i64) -> Result<Vec<Vec<u8>>> {
        let mut gone = vec![];
        self.each("WHERE at<?1", [until], |_, _, body| {
            gone.push(body);
            true
        })?;
        let count = self
            .db
            .execute("DELETE FROM messages WHERE at<?", [until])?;
        if count > 0 {
            self.settle()?;
        }
        Ok(gone)
    }
    /// Silinen içerik günlük dosyasında da kalmasın.
    fn settle(&self) -> Result<()> {
        let sql = "PRAGMA wal_checkpoint(TRUNCATE)";
        self.db.query_row(sql, [], |_| Ok(()))?;
        Ok(())
    }
    /// Mesajları gezer, `false` dönünce durur. Sohbet özet olarak verilir.
    fn each(
        &self,
        rest: &str,
        with: impl rusqlite::Params,
        mut take: impl FnMut(&[u8], i32, Vec<u8>) -> bool,
    ) -> Result<()> {
        let rest = format!("SELECT chat, id, body FROM messages {rest}");
        let mut all = self.db.prepare(&rest)?;
        let mut rows = all.query(with)?;
        while let Some(row) = rows.next()? {
            let (chat, id): (Tag, i32) = (row.get(0)?, row.get(1)?);
            let Some(body) = row.get::<_, Option<Vec<u8>>>(2)? else {
                continue;
            };
            if let Ok(body) = self.lock.open(&aad(&chat, id), &body)
                && !take(&chat, id, body)
            {
                break;
            }
        }
        Ok(())
    }
    /// Bilinen sohbetlerin mesajlarını yeniden eskiye gezer.
    pub fn walk(
        &self,
        chats: &[String],
        mut take: impl FnMut(&str, i32, Vec<u8>) -> bool,
    ) -> Result<()> {
        let names = chats.iter().map(|c| (self.lock.tag("sohbet", c), c));
        let names = names.collect::<std::collections::HashMap<_, _>>();
        self.each("ORDER BY at DESC, id DESC", [], |chat, id, body| {
            names.get(chat).is_none_or(|name| take(name, id, body))
        })
    }
    pub fn shelf(&self) -> Shelf {
        Shelf {
            dir: self.path.with_extension("media"),
            lock: self.lock.clone(),
        }
    }
}
fn put_note(db: &Connection, lock: &Lock, name: &str, body: &[u8]) -> Result<()> {
    let body = lock.seal(name.as_bytes(), body)?;
    db.execute(
        "INSERT OR REPLACE INTO notes VALUES(?,?)",
        params![name, body],
    )?;
    Ok(())
}
fn broken(e: &(dyn std::error::Error + 'static)) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    e.downcast_ref::<rusqlite::Error>()
        .and_then(|e| e.sqlite_error_code())
        .is_some_and(|c| matches!(c, DatabaseCorrupt | NotADatabase))
}

/// Açılmış fotoğraf ve sesler. En uzun süredir bakılmayan önce silinir.
#[derive(Clone)]
pub struct Shelf {
    dir: PathBuf,
    lock: Lock,
}
impl Shelf {
    fn file(&self, url: &str) -> PathBuf {
        self.dir.join(hex(&self.lock.tag("dosya", url)))
    }
    pub fn get(&self, url: &str) -> Option<Vec<u8>> {
        let path = self.file(url);
        let data = self.lock.open(b"dosya", &std::fs::read(&path).ok()?).ok()?;
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(std::time::SystemTime::now());
        }
        Some(data)
    }
    pub fn put(&self, url: &str, data: &[u8]) {
        if let Err(e) = self.try_put(url, data, SHELF) {
            eprintln!("Turna: dosya saklanamadı: {e}");
        }
    }
    fn try_put(&self, url: &str, data: &[u8], most: u64) -> Result<()> {
        // Çıkışta kasa silindiyse klasör yeniden kurulmaz.
        if !self.dir.with_extension("db").exists() {
            return Ok(());
        }
        private_dir(&self.dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(&self.lock.seal(b"dosya", data)?)?;
        tmp.persist(self.file(url))?;
        let files = std::fs::read_dir(&self.dir)?.flatten();
        let mut files = files
            .filter_map(|f| {
                let meta = f.metadata().ok()?;
                Some((meta.modified().ok()?, meta.len(), f.path()))
            })
            .collect::<Vec<_>>();
        files.sort();
        let mut total = files.iter().map(|f| f.1).sum::<u64>();
        for (_, size, path) in files {
            if total <= most {
                break;
            }
            std::fs::remove_file(path)?;
            total -= size;
        }
        Ok(())
    }
    pub fn remove(&self, url: &str) {
        let _ = std::fs::remove_file(self.file(url));
    }
}

fn stretch(password: &str, salt: &[u8], rounds: u32) -> Result<LessSafeKey> {
    let mut key = [0; 32];
    let rounds = rounds.try_into().map_err(|_| "Yedek bozuk")?;
    let kind = pbkdf2::PBKDF2_HMAC_SHA256;
    pbkdf2::derive(kind, rounds, salt, password.as_bytes(), &mut key);
    cipher(&AES_256_GCM, &key)
}
/// Parçanın sırası ve son olup olmadığı. Kesilen veya karışan yedek açılmaz.
fn nonce(at: usize, last: bool) -> [u8; 12] {
    let mut nonce = [0; 12];
    nonce[..8].copy_from_slice(&(at as u64).to_be_bytes());
    nonce[11] = last as u8;
    nonce
}
/// Yedeği sıkıştırır ve parolayla şifreler. Tuz her yedekte yeni olduğundan anahtar tekrarlanmaz.
pub fn pack(password: &str, fill: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<Vec<u8>> {
    let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    fill(&mut zip)?;
    let zip = zip.finish()?;
    let salt = bytes::<16>();
    let mut out = [MAGIC, &salt, &ROUNDS.to_be_bytes()].concat();
    let head = out.clone();
    let key = stretch(password, &salt, ROUNDS)?;
    let count = zip.len().div_ceil(CHUNK);
    for (at, part) in zip.chunks(CHUNK).enumerate() {
        out.extend(seal(&key, nonce(at, at + 1 == count), &head, part)?);
    }
    Ok(out)
}
pub fn unpack(password: &str, data: &[u8]) -> std::result::Result<Vec<u8>, &'static str> {
    const BAD: &str = "Bu dosya bir Turna yedeği değil.";
    let body = data.strip_prefix(MAGIC).ok_or(BAD)?;
    let (salt, body) = body.split_at_checked(16).ok_or(BAD)?;
    let (rounds, body) = body.split_at_checked(4).ok_or(BAD)?;
    let rounds = u32::from_be_bytes(rounds.try_into().unwrap());
    // Hazırlanmış bir dosya uygulamayı saatlerce bekletemesin.
    if !(1..=ROUNDS * 10).contains(&rounds) || body.is_empty() {
        return Err(BAD);
    }
    let head = &data[..MAGIC.len() + 20];
    let key = stretch(password, salt, rounds).map_err(|_| BAD)?;
    let parts = body.chunks(CHUNK + 16);
    let count = parts.len();
    let mut zip = vec![];
    for (at, part) in parts.enumerate() {
        let part = unseal(&key, &nonce(at, at + 1 == count), head, part);
        zip.extend(part.map_err(|_| match at {
            0 => "Parola yanlış veya yedek bozuk.",
            _ => "Yedek dosyası eksik veya bozuk.",
        })?);
    }
    let mut out = vec![];
    let mut plain = flate2::read::GzDecoder::new(&zip[..]).take(LARGEST);
    plain
        .read_to_end(&mut out)
        .map_err(|_| "Yedek dosyası eksik veya bozuk.")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(chat: &str, id: i32, text: &str) -> Row {
        Row {
            chat: chat.into(),
            id,
            at: id as i64 * 10,
            stanza: format!("s{id}"),
            archive: format!("a{id}"),
            body: text.into(),
        }
    }
    fn texts(list: Vec<Kept>) -> Vec<String> {
        let body = |k: Kept| String::from_utf8(k.body.unwrap()).unwrap();
        list.into_iter().map(body).collect()
    }
    #[test]
    fn history_is_private_and_erasable() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("x.omemo");
        let mut store = Store::open(&base, &[1; 32]).unwrap();
        let rows = (1..=300).map(|n| row("ada@x", n, &format!("GIZLI {n}")));
        let rows = rows.chain([row("efe@x", 301, "GIZLI efe")]);
        let rows = rows.collect::<Vec<_>>();
        let chats = [("ada@x".to_owned(), b"ada@x".to_vec())];
        store
            .write(&rows, &chats, &[("yer", b"a301".to_vec())])
            .unwrap();
        drop(store);

        let mut store = Store::open(&base, &[1; 32]).unwrap();
        assert_eq!(store.last().unwrap(), 301);
        assert_eq!(store.note("yer").unwrap(), b"a301");
        assert_eq!(store.chats().unwrap(), [b"ada@x".to_vec()]);
        let two = store.before("ada@x", Some((1000, 100)), 2).unwrap();
        assert_eq!(texts(two), ["GIZLI 99", "GIZLI 98"]);
        assert_eq!(texts(store.find("ada@x", "a7").unwrap()), ["GIZLI 7"]);
        assert_eq!(texts(store.find("ada@x", "s7").unwrap()), ["GIZLI 7"]);
        assert!(store.find("efe@x", "a7").unwrap().is_empty());
        let far = store.distance("ada@x", 90, (1000, 100)).unwrap();
        assert_eq!(far, Some(10));
        // Dosyalarda ne metin ne adres ne de kimlik okunur, başkası açamaz.
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let path = entry.unwrap().path();
            let data = std::fs::read(&path).unwrap();
            for text in [&b"GIZLI"[..], b"ada@x", b"a301"] {
                assert!(!data.windows(text.len()).any(|w| w == text), "{path:?}");
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&path).unwrap().permissions().mode();
                assert_eq!(mode & 0o77, 0, "{path:?}");
            }
        }

        // Silinen mesaj geri okunmaz ama tanınır.
        store.erase(300).unwrap();
        assert!(store.find("ada@x", "a300").unwrap()[0].body.is_none());
        assert_eq!(
            texts(store.before("ada@x", None, 1).unwrap()),
            ["GIZLI 299"]
        );
        assert_eq!(store.prune(1000).unwrap().len(), 99);
        assert_eq!(store.clear("ada@x").unwrap().len(), 200);
        assert!(store.before("ada@x", None, 9).unwrap().is_empty());
        assert!(store.find("ada@x", "a299").unwrap()[0].body.is_none());
        assert_eq!(store.before("efe@x", None, 9).unwrap().len(), 1);

        // Başka anahtarla açılan geçmiş sıfırlanır, bozuk dosya kenara alınır.
        drop(store);
        let store = Store::open(&base, &[2; 32]).unwrap();
        assert_eq!(store.last().unwrap(), 0);
        drop(store);
        std::fs::write(base.with_extension("db"), b"bozuk dosya ".repeat(900)).unwrap();
        assert_eq!(Store::open(&base, &[2; 32]).unwrap().last().unwrap(), 0);
        assert!(base.with_extension("db-bozuk").exists());
    }
    #[test]
    fn shelf_forgets_the_oldest() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("x.omemo");
        let shelf = Store::open(&base, &[1; 32]).unwrap().shelf();
        for name in ["bir", "iki", "üç"] {
            shelf.try_put(name, &[7; 1000], 2500).unwrap();
            std::thread::sleep(Duration::from_millis(15));
            shelf.get("bir").unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(shelf.get("iki").is_none());
        assert_eq!(shelf.get("üç").unwrap(), [7; 1000]);
        wipe(&base);
        shelf.put("dört", b"x");
        assert!(shelf.get("dört").is_none() && shelf.get("bir").is_none());
    }
    #[test]
    fn backups_need_the_password() {
        // Sıkışmayan veri, birden çok parça olsun.
        let data = (0..90_000).flat_map(|_| bytes::<32>()).collect::<Vec<_>>();
        let fill = |out: &mut dyn Write| Ok(out.write_all(&data)?);
        let pack = pack("doğru parola", fill).unwrap();
        assert!(pack.len() > 2 * CHUNK);
        assert!(unpack("doğru parola", &pack).unwrap() == data);
        assert!(unpack("yanlış", &pack).is_err());
        // Kesilen, karışan veya değişen dosya açılmaz.
        let head = MAGIC.len() + 20;
        let cut = head + CHUNK + 16;
        assert!(unpack("doğru parola", &pack[..cut]).is_err());
        let mut mixed = pack.clone();
        mixed[head..head + 2 * (CHUNK + 16)].rotate_left(CHUNK + 16);
        assert!(unpack("doğru parola", &mixed).is_err());
        let mut weak = pack.clone();
        weak[head - 1] ^= 1;
        assert!(unpack("doğru parola", &weak).is_err());
        assert!(unpack("x", b"PK..").is_err());
    }
}
