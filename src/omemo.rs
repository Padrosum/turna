//! OMEMO (XEP-0384 0.3) anahtarları, oturumları ve şifreli yerel kasa.
//! Ratchet hesabı rusty-ratchet kitaplığında, dosya ve ileti şifrelemesi ring'dedir.
use rand::RngExt;
use ring::{
    aead::{self, AES_128_GCM, AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    digest,
};
use rusty_ratchet::{
    CiphertextMessage, CryptoStore, Error, IdentityKey, IdentityKeyPair, KeyPair, PreKeyBundle,
    PreKeyId, PreKeyRecord, ProtocolAddress, PublicKey, SessionRecord, SignedPreKeyId,
    SignedPreKeyRecord, message_decrypt, message_encrypt, process_prekey_bundle,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio_xmpp::parsers::legacy_omemo as xml;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PREKEYS: usize = 100;
/// Saklanan en çok çözülmüş mesaj.
const TEXTS: usize = 5000;
/// İmzalı ön anahtar bu kadar saniyede bir yenilenir.
const ROTATE: u64 = 30 * 24 * 3600;
const TAG: usize = 16;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Trust {
    Verified,
    Denied,
}
#[derive(Serialize, Deserialize)]
struct Keys {
    device: u32,
    identity: String,
    /// En yenisi sonda. Öncekiler yoldaki mesajlar için kalır.
    signed: Vec<String>,
    signed_at: u64,
    prekeys: BTreeMap<u32, String>,
    next: u32,
    sessions: HashMap<String, String>,
    /// Adres ve cihaz başına ilk görülen kimlik anahtarı.
    identities: BTreeMap<String, String>,
    trust: HashMap<String, Trust>,
    /// Kullanıcının veya karşı tarafın belirlediği sohbet şifrelemesi.
    chats: HashMap<String, bool>,
    /// Kullanıcının bu cihazdan sildiği mesajlar. Arşivden gelince gösterilmez.
    #[serde(default)]
    hidden: HashSet<String>,
}
/// Bir cihazın anahtarı ve ona güvenilip güvenilmediği.
pub struct Known {
    pub device: u32,
    pub print: String,
    pub trust: Option<Trust>,
    pub trusted: bool,
}
pub enum Opened {
    Text(String),
    /// Yalnız oturum kuran boş ileti.
    Empty,
}
pub struct Vault {
    path: PathBuf,
    key: LessSafeKey,
    keys: Keys,
    texts: HashMap<String, String>,
    /// Anahtar paketimiz değişti, sunucuda yenilenmeli.
    pub stale: bool,
    /// Kasası açılamayan eski kurulumun cihaz numarası.
    pub retired: Option<u32>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex(text: &str) -> Result<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return Err("Onaltılık veri bozuk".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&text[i..i + 2], 16)?))
        .collect()
}
pub fn bytes<const N: usize>() -> [u8; N] {
    rand::rng().random()
}
pub fn seal(key: &LessSafeKey, nonce: [u8; 12], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let mut out = data.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(aad),
        &mut out,
    )
    .map_err(|_| "Şifrelenemedi")?;
    Ok(out)
}
pub fn unseal(key: &LessSafeKey, nonce: &[u8], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| "IV uzunluğu geçersiz")?;
    let mut out = data.to_vec();
    let len = key
        .open_in_place(nonce, Aad::from(aad), &mut out)
        .map_err(|_| "Çözülemedi")?
        .len();
    out.truncate(len);
    Ok(out)
}
pub fn cipher(algorithm: &'static aead::Algorithm, key: &[u8]) -> Result<LessSafeKey> {
    let key = UnboundKey::new(algorithm, key).map_err(|_| "Anahtar uzunluğu geçersiz")?;
    Ok(LessSafeKey::new(key))
}
/// Dosyayı şifreler. Anahtar ve IV bağlantının parçası olur (XEP-0454).
pub fn seal_file(data: &[u8]) -> Result<(Vec<u8>, String)> {
    let (key, iv) = (bytes::<32>(), bytes::<12>());
    let sealed = seal(&cipher(&AES_256_GCM, &key)?, iv, b"", data)?;
    Ok((sealed, hex(&iv) + &hex(&key)))
}
pub fn open_file(data: &[u8], fragment: &str) -> Result<Vec<u8>> {
    let secret = unhex(fragment)?;
    let (iv, key) = secret
        .split_at_checked(12)
        .ok_or("Dosya anahtarı geçersiz")?;
    unseal(&cipher(&AES_256_GCM, key)?, iv, b"", data)
}
/// Kimlik anahtarının okunabilir parmak izi.
pub fn pretty(print: &str) -> String {
    let parts = print.as_bytes().chunks(8);
    let parts = parts.map(|c| String::from_utf8_lossy(c).into_owned());
    parts.collect::<Vec<_>>().join(" ")
}
fn place(jid: &str, device: u32) -> String {
    format!("{jid}/{device}")
}
fn at(jid: &str, device: u32) -> ProtocolAddress {
    ProtocolAddress::new(jid.into(), device.into())
}
fn named(address: &ProtocolAddress) -> String {
    place(address.name(), address.device_id().into())
}
fn stored<T>(result: Result<T>) -> rusty_ratchet::Result<T> {
    result.map_err(|e| Error::store(e.to_string()))
}

impl Keys {
    fn new() -> Self {
        let identity = IdentityKeyPair::generate(&mut rand::rng());
        let mut keys = Keys {
            device: rand::rng().random_range(1..0x7fff_ffff),
            identity: hex(&identity.serialize()),
            signed: vec![],
            signed_at: 0,
            prekeys: BTreeMap::new(),
            next: 1,
            sessions: HashMap::new(),
            identities: BTreeMap::new(),
            trust: HashMap::new(),
            chats: HashMap::new(),
            hidden: Default::default(),
        };
        keys.fill();
        keys
    }
    fn pair(&self) -> Result<IdentityKeyPair> {
        Ok(IdentityKeyPair::try_from(
            unhex(&self.identity)?.as_slice(),
        )?)
    }
    fn signed(&self) -> Result<Vec<SignedPreKeyRecord>> {
        let records = self.signed.iter();
        records
            .map(|r| Ok(SignedPreKeyRecord::deserialize(&unhex(r)?)?))
            .collect()
    }
    /// Eksilen ön anahtarları tamamlar, eskiyen imzalı anahtarı yeniler.
    fn fill(&mut self) -> bool {
        let mut changed = false;
        while self.prekeys.len() < PREKEYS {
            let record = PreKeyRecord {
                id: self.next.into(),
                key_pair: KeyPair::generate(&mut rand::rng()),
            };
            self.prekeys.insert(self.next, hex(&record.serialize()));
            self.next = self.next % 0xff_fffe + 1;
            changed = true;
        }
        if (self.signed.is_empty() || now().saturating_sub(self.signed_at) > ROTATE)
            && let Ok(identity) = self.pair()
        {
            let last = self.signed().ok().and_then(|s| Some(s.last()?.id));
            let id = last.map_or(1, |id| u32::from(id) % 0xff_fffe + 1);
            let record =
                SignedPreKeyRecord::generate(id.into(), now(), &identity, &mut rand::rng());
            self.signed.push(hex(&record.serialize()));
            if self.signed.len() > 2 {
                self.signed.remove(0);
            }
            self.signed_at = now();
            changed = true;
        }
        changed
    }
}
impl CryptoStore for Keys {
    fn get_identity_key_pair(&self) -> rusty_ratchet::Result<IdentityKeyPair> {
        stored(self.pair())
    }
    fn get_local_registration_id(&self) -> rusty_ratchet::Result<u32> {
        Ok(self.device)
    }
    fn save_identity(
        &mut self,
        address: &ProtocolAddress,
        identity: &IdentityKey,
    ) -> rusty_ratchet::Result<bool> {
        let print = hex(identity.public_key().djb_bytes());
        Ok(self.identities.insert(named(address), print).is_some())
    }
    /// Bir cihazın anahtarı ilk görüldüğü gibi kalmalı.
    fn is_trusted_identity(
        &self,
        address: &ProtocolAddress,
        identity: &IdentityKey,
    ) -> rusty_ratchet::Result<bool> {
        let print = hex(identity.public_key().djb_bytes());
        Ok(self
            .identities
            .get(&named(address))
            .is_none_or(|k| *k == print))
    }
    fn load_session(
        &self,
        address: &ProtocolAddress,
    ) -> rusty_ratchet::Result<Option<SessionRecord>> {
        self.sessions
            .get(&named(address))
            .map(|s| SessionRecord::deserialize(&stored(unhex(s))?))
            .transpose()
    }
    fn store_session(
        &mut self,
        address: &ProtocolAddress,
        record: &SessionRecord,
    ) -> rusty_ratchet::Result<()> {
        self.sessions
            .insert(named(address), hex(&record.serialize()));
        Ok(())
    }
    fn get_pre_key(&self, id: PreKeyId) -> rusty_ratchet::Result<PreKeyRecord> {
        let record = self
            .prekeys
            .get(&id.into())
            .ok_or_else(|| Error::store("ön anahtar yok"))?;
        PreKeyRecord::deserialize(&stored(unhex(record))?)
    }
    fn save_pre_key(&mut self, record: &PreKeyRecord) -> rusty_ratchet::Result<()> {
        self.prekeys
            .insert(record.id.into(), hex(&record.serialize()));
        Ok(())
    }
    fn remove_pre_key(&mut self, id: PreKeyId) -> rusty_ratchet::Result<()> {
        self.prekeys.remove(&id.into());
        Ok(())
    }
    fn get_signed_pre_key(&self, id: SignedPreKeyId) -> rusty_ratchet::Result<SignedPreKeyRecord> {
        stored(self.signed())?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| Error::store("imzalı ön anahtar yok"))
    }
    fn save_signed_pre_key(&mut self, record: &SignedPreKeyRecord) -> rusty_ratchet::Result<()> {
        self.signed.push(hex(&record.serialize()));
        Ok(())
    }
}

/// Kasa dosyasının hesaba özel yolu. Adres dosya adında açık durmaz.
fn path(dir: &Path, jid: &str) -> PathBuf {
    let name = digest::digest(&digest::SHA256, jid.as_bytes());
    dir.join(format!("{}.omemo", hex(&name.as_ref()[..12])))
}
/// Bu cihazdaki bütün şifreleme kasalarını siler.
pub fn wipe(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e == "omemo" || e == "texts")
        {
            crate::store::wipe(&path);
            let _ = std::fs::remove_file(path);
        }
    }
}
fn private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

impl Vault {
    pub fn open(dir: &Path, jid: &str, secret: &[u8; 32]) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let path = path(dir, jid);
        let key = cipher(&AES_256_GCM, secret)?;
        let mut retired = None;
        let mut keys = None;
        if let Ok(data) = std::fs::read(&path) {
            let (device, body) = data.split_at_checked(4).ok_or("Kasa bozuk")?;
            match body
                .split_at_checked(12)
                .ok_or_else(|| "Kasa bozuk".into())
                .and_then(|(nonce, body)| unseal(&key, nonce, device, body))
                .and_then(|json| Ok(serde_json::from_slice::<Keys>(&json)?))
            {
                Ok(found) => keys = Some(found),
                // Anahtarlık kaydı değişmiş. Eski kimlik geri getirilemez.
                Err(_) => {
                    retired = Some(u32::from_be_bytes(device.try_into()?));
                    let _ = std::fs::remove_file(path.with_extension("texts"));
                }
            }
        }
        let mut vault = Self {
            path,
            key,
            keys: keys.unwrap_or_else(Keys::new),
            texts: HashMap::new(),
            stale: true,
            retired,
        };
        vault.keys.fill();
        vault.save()?;
        vault.load_texts()?;
        Ok(vault)
    }
    pub fn save(&self) -> Result<()> {
        let device = self.keys.device.to_be_bytes();
        let nonce = bytes::<12>();
        let body = seal(&self.key, nonce, &device, &serde_json::to_vec(&self.keys)?)?;
        // Geçici dosya yalnız sahibine açıktır (0600).
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        for part in [&device[..], &nonce, &body] {
            tmp.write_all(part)?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist(&self.path)?;
        Ok(())
    }
    pub fn destroy(&self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(self.path.with_extension("texts"));
        crate::store::wipe(&self.path);
    }
    /// Hesabın kasa dosyası. Geçmiş ve fotoğraflar yanında durur.
    pub fn place(&self) -> &Path {
        &self.path
    }
    /// Saklanan metinler sırayla ve dosyanın sonunun sağlam olup olmadığı.
    fn read_texts(&self) -> Result<(Vec<(String, String)>, bool)> {
        let data = std::fs::read(self.path.with_extension("texts")).unwrap_or_default();
        let (mut rest, mut list) = (&data[..], vec![]);
        while let Some((len, tail)) = rest.split_at_checked(4) {
            let len = u32::from_be_bytes(len.try_into()?) as usize;
            // Yarım kalmış son kayıt atlanır.
            let Some((record, tail)) = tail.split_at_checked(len) else {
                break;
            };
            rest = tail;
            if let Some((nonce, body)) = record.split_at_checked(12)
                && let Ok(json) = unseal(&self.key, nonce, b"text", body)
                && let Ok(pair) = serde_json::from_slice::<(String, String)>(&json)
            {
                list.push(pair);
            }
        }
        Ok((list, rest.is_empty()))
    }
    fn write_texts(&self, list: &[(String, String)]) -> Result<()> {
        let path = self.path.with_extension("texts");
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        for (id, text) in list {
            tmp.write_all(&self.record(id, text)?)?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist(&path)?;
        Ok(())
    }
    fn load_texts(&mut self) -> Result<()> {
        let (mut list, whole) = self.read_texts()?;
        let extra = list.len().saturating_sub(TEXTS);
        if extra > TEXTS / 5 || !whole {
            list.drain(..extra);
            self.write_texts(&list)?;
        }
        self.texts = list.into_iter().collect();
        Ok(())
    }
    /// Silinen mesajların metnini diskten de çıkarır. Boş kayıt, yeniden çözülmeye
    /// çalışılmasını önler.
    pub fn forget(&mut self, ids: &[String]) -> Result<()> {
        let known = |id: &&String| self.texts.get(*id).is_some_and(|t| !t.is_empty());
        let ids = ids.iter().filter(known).collect::<HashSet<_>>();
        if ids.is_empty() {
            return Ok(());
        }
        let (mut list, _) = self.read_texts()?;
        for (_, text) in list.iter_mut().filter(|(known, _)| ids.contains(known)) {
            text.clear();
        }
        self.write_texts(&list)?;
        for id in ids {
            self.texts.insert(id.clone(), String::new());
        }
        Ok(())
    }
    pub fn hide(&mut self, token: String) -> Result<()> {
        self.keys.hidden.insert(token);
        self.save()
    }
    pub fn hides(&self, token: &str) -> bool {
        self.keys.hidden.contains(token)
    }
    fn record(&self, id: &str, text: &str) -> Result<Vec<u8>> {
        let nonce = bytes::<12>();
        let body = seal(&self.key, nonce, b"text", &serde_json::to_vec(&(id, text))?)?;
        let len = (12 + body.len()) as u32;
        Ok([&len.to_be_bytes()[..], &nonce, &body].concat())
    }
    /// Ratchet bir mesajı bir kez çözer. Metin, geçmişte yeniden gösterilmek için saklanır.
    fn keep(&mut self, id: String, text: &str) -> Result<()> {
        let record = self.record(&id, text)?;
        private(&self.path.with_extension("texts"))?.write_all(&record)?;
        self.texts.insert(id, text.into());
        Ok(())
    }

    pub fn device(&self) -> u32 {
        self.keys.device
    }
    pub fn print(&self) -> String {
        let pair = self.keys.pair();
        pair.map(|p| hex(p.public_key().djb_bytes()))
            .unwrap_or_default()
    }
    pub fn mode(&self, chat: &str) -> Option<bool> {
        self.keys.chats.get(chat).copied()
    }
    pub fn modes(&self) -> Vec<(String, bool)> {
        self.keys
            .chats
            .iter()
            .map(|(c, on)| (c.clone(), *on))
            .collect()
    }
    pub fn set_mode(&mut self, chat: &str, on: bool) -> Result<()> {
        self.keys.chats.insert(chat.into(), on);
        self.save()
    }
    pub fn set_trust(&mut self, print: &str, trust: Option<Trust>) -> Result<()> {
        match trust {
            Some(trust) => self.keys.trust.insert(print.into(), trust),
            None => self.keys.trust.remove(print),
        };
        self.save()
    }
    /// Bir kişinin anahtarı bilinen cihazları. Kullanıcı birini doğruladıysa
    /// sonradan çıkan cihazlara kendiliğinden güvenilmez.
    pub fn known(&self, jid: &str) -> Vec<Known> {
        let prefix = format!("{jid}/");
        let list = self.keys.identities.iter().filter_map(|(place, print)| {
            let device = place.strip_prefix(&prefix)?.parse::<u32>().ok()?;
            Some((device, print))
        });
        let list = list.collect::<Vec<_>>();
        let trust = |print: &String| self.keys.trust.get(print).copied();
        let strict = list.iter().any(|(_, p)| trust(p) == Some(Trust::Verified));
        list.into_iter()
            .map(|(device, print)| Known {
                device,
                print: print.clone(),
                trust: trust(print),
                trusted: match trust(print) {
                    Some(trust) => trust == Trust::Verified,
                    None => !strict,
                },
            })
            .collect()
    }
    pub fn trusts(&self, jid: &str, device: u32) -> bool {
        let known = self.known(jid);
        known.iter().any(|k| k.device == device && k.trusted)
    }
    pub fn has_session(&self, jid: &str, device: u32) -> bool {
        self.keys.sessions.contains_key(&place(jid, device))
    }

    pub fn bundle(&self) -> Result<xml::Bundle> {
        let signed = self.keys.signed()?.pop().ok_or("İmzalı anahtar yok")?;
        let mut keys = vec![];
        for (id, record) in &self.keys.prekeys {
            let record = PreKeyRecord::deserialize(&unhex(record)?)?;
            keys.push(xml::PreKeyPublic {
                pre_key_id: *id,
                data: record.key_pair.public_key.serialize().to_vec(),
            });
        }
        Ok(xml::Bundle {
            signed_pre_key_public: Some(xml::SignedPreKeyPublic {
                signed_pre_key_id: Some(signed.id.into()),
                data: signed.key_pair.public_key.serialize().to_vec(),
            }),
            signed_pre_key_signature: Some(xml::SignedPreKeySignature {
                data: signed.signature,
            }),
            identity_key: Some(xml::IdentityKey {
                data: self.keys.pair()?.public_key().serialize().to_vec(),
            }),
            prekeys: Some(xml::Prekeys { keys }),
        })
    }
    /// Karşı cihazın paketinden yeni oturum kurar. İmza kitaplıkta doğrulanır.
    pub fn start(&mut self, jid: &str, device: u32, bundle: xml::Bundle) -> Result<()> {
        let signed = bundle.signed_pre_key_public.ok_or("Paket eksik")?;
        let signature = bundle.signed_pre_key_signature.ok_or("Paket eksik")?;
        let identity = bundle.identity_key.ok_or("Paket eksik")?;
        let mut keys = bundle.prekeys.map(|p| p.keys).unwrap_or_default();
        let pre_key = if keys.is_empty() {
            None
        } else {
            let key = keys.swap_remove(rand::rng().random_range(0..keys.len()));
            Some((key.pre_key_id.into(), PublicKey::deserialize(&key.data)?))
        };
        let bundle = PreKeyBundle {
            pre_key,
            signed_pre_key_id: signed.signed_pre_key_id.ok_or("Paket eksik")?.into(),
            signed_pre_key_public: PublicKey::deserialize(&signed.data)?,
            signed_pre_key_signature: signature.data,
            identity_key: IdentityKey::decode(&identity.data)?,
        };
        let address = at(jid, device);
        process_prekey_bundle(&address, &mut self.keys, &bundle, &mut rand::rng())?;
        // Güven kararı gönderimden önce verilebilsin diye anahtar hemen kaydedilir.
        self.keys.save_identity(&address, &bundle.identity_key)?;
        self.save()
    }
    /// Metni güvenilen cihazlara şifreler. Metin yoksa yalnız oturum tazelenir.
    pub fn encrypt(
        &mut self,
        text: Option<&str>,
        devices: &[(String, u32)],
    ) -> Result<(xml::Encrypted, usize)> {
        let (key, iv) = (bytes::<16>(), bytes::<12>());
        let mut payload = seal(
            &cipher(&AES_128_GCM, &key)?,
            iv,
            b"",
            text.unwrap_or_default().as_bytes(),
        )?;
        let tag = payload.split_off(payload.len() - TAG);
        let secret = [&key[..], &tag].concat();
        let mut keys = vec![];
        for (jid, device) in devices {
            if !self.trusts(jid, *device) {
                continue;
            }
            match message_encrypt(&secret, &at(jid, *device), &mut self.keys) {
                Ok(message) => keys.push(xml::Key {
                    rid: *device,
                    prekey: message.is_prekey(),
                    data: message.serialized().to_vec(),
                }),
                Err(e) => eprintln!("Turna: cihaz {device} için şifrelenemedi: {e}"),
            }
        }
        let count = keys.len();
        let message = xml::Encrypted {
            header: xml::Header {
                sid: self.device(),
                keys,
                iv: xml::IV { data: iv.to_vec() },
            },
            payload: text.map(|_| xml::Payload { data: payload }),
        };
        // Zincir ilerlemesi diske yazılmadan mesaj gönderilmez, anahtar yinelenmesin.
        self.save()?;
        if let Some(text) = text {
            self.keep(message_id(&message), text)?;
        }
        Ok((message, count))
    }
    /// Daha önce çözülen veya bu cihazdan gönderilen mesajın metni.
    pub fn remembered(&self, message: &xml::Encrypted) -> Option<String> {
        self.texts.get(&message_id(message)).cloned()
    }
    pub fn addressed(&self, message: &xml::Encrypted) -> Option<bool> {
        let keys = &message.header.keys;
        let mine = keys.iter().find(|k| k.rid == self.device())?;
        Some(mine.prekey)
    }
    pub fn decrypt(&mut self, jid: &str, message: &xml::Encrypted) -> Result<Opened> {
        let (device, mine) = (message.header.sid, self.device());
        let mut last: Box<dyn std::error::Error> = "Bu cihaz için şifrelenmemiş".into();
        let mut secret = None;
        // Aynı numaralı başka bir cihaz olabilir, hepsi denenir.
        for key in message.header.keys.iter().filter(|k| k.rid == mine) {
            let parsed = CiphertextMessage::parse(key.prekey, &key.data);
            match parsed.and_then(|m| {
                message_decrypt(&m, &at(jid, device), &mut self.keys, &mut rand::rng())
            }) {
                Ok((data, _)) => {
                    secret = Some(data);
                    break;
                }
                Err(e) => last = e.into(),
            }
        }
        let secret = secret.ok_or(last)?;
        self.stale |= self.keys.fill();
        let Some(payload) = &message.payload else {
            // Arşivden ikinci kez gelirse yeniden çözülmeye çalışılmasın.
            self.keep(message_id(message), "")?;
            self.save()?;
            return Ok(Opened::Empty);
        };
        let (key, tag) = secret.split_at_checked(16).ok_or("İleti anahtarı kısa")?;
        let data = [&payload.data[..], tag].concat();
        let plain = unseal(
            &cipher(&AES_128_GCM, key)?,
            &message.header.iv.data,
            b"",
            &data,
        );
        let text = plain.and_then(|p| Ok(String::from_utf8(p)?));
        // Önce metin: arada kapanırsak anahtar durur, mesaj arşivden yeniden çözülür.
        if let Ok(text) = &text {
            self.keep(message_id(message), text)?;
        }
        self.save()?;
        text.map(Opened::Text)
    }
    pub fn denies(&self, jid: &str, device: u32) -> bool {
        let known = self.known(jid);
        known
            .iter()
            .any(|k| k.device == device && k.trust == Some(Trust::Denied))
    }
}
/// Saklanan metnin anahtarı.
pub fn message_id(message: &xml::Encrypted) -> String {
    let mut data = message.header.iv.data.clone();
    if let Some(payload) = &message.payload {
        data.extend(&payload.data);
    }
    let hash = digest::digest(&digest::SHA256, &data);
    format!("{}:{}", message.header.sid, hex(&hash.as_ref()[..16]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(opened: Result<Opened>) -> String {
        match opened.unwrap() {
            Opened::Text(text) => text,
            Opened::Empty => panic!("boş ileti"),
        }
    }
    #[test]
    fn vault_keeps_sessions_private() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        let mut ada = Vault::open(&a, "ada@x", &[1; 32]).unwrap();
        let mut efe = Vault::open(&b, "efe@x", &[2; 32]).unwrap();
        let to = [("efe@x".to_owned(), efe.device())];
        ada.start("efe@x", efe.device(), efe.bundle().unwrap())
            .unwrap();
        let (first, count) = ada.encrypt(Some("Gizli 🦩"), &to).unwrap();
        assert_eq!((count, efe.addressed(&first)), (1, Some(true)));
        assert_eq!(text(efe.decrypt("ada@x", &first)), "Gizli 🦩");
        assert!(efe.stale && efe.decrypt("ada@x", &first).is_err());

        // Yeniden açılınca oturum ve metin durur, dosyada açık metin yoktur.
        drop(efe);
        let mut efe = Vault::open(&b, "efe@x", &[2; 32]).unwrap();
        assert_eq!(efe.remembered(&first).as_deref(), Some("Gizli 🦩"));
        let back = [("ada@x".to_owned(), ada.device())];
        let (reply, _) = efe.encrypt(Some("Yanıt"), &back).unwrap();
        assert_eq!(text(ada.decrypt("efe@x", &reply)), "Yanıt");
        for entry in std::fs::read_dir(&b).unwrap() {
            use std::os::unix::fs::PermissionsExt;
            let path = entry.unwrap().path();
            let data = std::fs::read(&path).unwrap();
            assert!(!data.windows(5).any(|w| w == b"Gizli" || w == b"ada@x"));
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o77, 0);
        }

        // Silinen metin diskte kalmaz, gizlenen mesaj hatırlanır.
        efe.forget(&[message_id(&first)]).unwrap();
        efe.hide("ada@x/1".into()).unwrap();
        drop(efe);
        let mut efe = Vault::open(&b, "efe@x", &[2; 32]).unwrap();
        assert_eq!(efe.remembered(&first).as_deref(), Some(""));
        assert!(efe.hides("ada@x/1") && !efe.hides("ada@x/2"));
        let (texts, _) = efe.read_texts().unwrap();
        assert!(texts.iter().any(|t| t.1 == "Yanıt"));
        assert!(!texts.iter().any(|t| t.1.contains("Gizli")));

        // Sırası karışan mesajlar çözülür, değiştirilen mesaj reddedilir.
        let sent = ["bir", "iki", "üç"].map(|t| ada.encrypt(Some(t), &to).unwrap().0);
        assert_eq!(text(efe.decrypt("ada@x", &sent[2])), "üç");
        assert_eq!(text(efe.decrypt("ada@x", &sent[0])), "bir");
        let mut forged = sent[1].clone();
        forged.payload.as_mut().unwrap().data[0] ^= 1;
        assert!(efe.decrypt("ada@x", &forged).is_err());

        // Engellenen cihaza şifrelenmez, doğrulama yeni cihazı beklemeye alır.
        let print = efe.print();
        ada.set_trust(&print, Some(Trust::Denied)).unwrap();
        assert_eq!(ada.encrypt(Some("x"), &to).unwrap().1, 0);
        ada.set_trust(&print, Some(Trust::Verified)).unwrap();
        let mut other = Vault::open(&dir.path().join("c"), "efe@x", &[3; 32]).unwrap();
        ada.start("efe@x", other.device(), other.bundle().unwrap())
            .unwrap();
        let both = [to[0].clone(), ("efe@x".to_owned(), other.device())];
        assert_eq!(ada.encrypt(Some("x"), &both).unwrap().1, 1);

        // Cihaz numarası aynı, kimliği farklı paket kabul edilmez.
        other.keys.device = efe.device();
        assert!(
            ada.start("efe@x", efe.device(), other.bundle().unwrap())
                .is_err()
                || ada.encrypt(Some("x"), &to).unwrap().1 == 0
        );
        // Yanlış anahtarla eski kimlik açılmaz.
        let old = efe.device();
        let fresh = Vault::open(&b, "efe@x", &[9; 32]).unwrap();
        assert_eq!(fresh.retired, Some(old));
        assert_ne!(fresh.device(), old);
    }
    #[test]
    fn files() {
        let (sealed, secret) = seal_file(b"resim").unwrap();
        assert_eq!(open_file(&sealed, &secret).unwrap(), b"resim");
        assert!(open_file(&sealed[1..], &secret).is_err());
        assert!(open_file(&sealed, "zz").is_err());
    }
}
