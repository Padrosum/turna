use crate::words::{say, tr};
use crate::{
    omemo::{self, Opened, Trust, Vault},
    photo::{self, Face, Pixels},
    shared,
    store::{Shelf, Store},
};
use futures::{SinkExt, StreamExt};
use sasl::common::ChannelBinding;
use std::collections::{HashMap, HashSet, VecDeque};
mod about;
mod call;
mod crew;
mod desk;
mod face;
mod jingle;
mod past;
mod people;
mod places;
mod spare;
use about::{About, Act, Change};
pub use call::{Ring, Stage};
pub use crew::Mate;
pub use desk::Member;
use past::Meta;
pub use past::{Hit, fold};
pub use places::Place;
pub use spare::Shown;
use tokio::{
    sync::mpsc,
    time::{Duration, Instant, timeout},
};
use tokio_xmpp::{
    Client, Error, Event, IqRequest, IqResponse, Stanza,
    connect::{DnsConfig, ServerConnector, StartTlsServerConnector},
    jid::{BareJid, Jid, ResourcePart},
    minidom::Element,
    parsers::{
        bookmarks2::Conference,
        caps, carbons,
        data_forms::{DataForm, DataFormType, Field, FieldType},
        delay::Delay,
        disco::{DiscoInfoQuery, DiscoInfoResult, DiscoItemsQuery, DiscoItemsResult, Identity},
        eme::ExplicitMessageEncryption,
        hashes::Algo,
        http_upload::{SlotRequest, SlotResult},
        iq::Iq,
        legacy_omemo as xml, mam,
        message::{Id, Lang, Message, MessageType},
        message_displayed::Displayed,
        muc::{
            Muc, MucUser,
            muc::History,
            user::{Invite, Status},
        },
        ns,
        oob::Oob,
        presence::{Presence, Type},
        pubsub::{self as feed, ItemId, NodeName, pubsub},
        roster::Roster,
        rsm::SetQuery,
        stanza_error::{DefinedCondition, ErrorType, StanzaError},
        stanza_id::StanzaId,
        stream_features::StreamFeatures,
    },
    xmlstream::{PendingFeaturesRecv, Timeouts, XmppStream, XmppStreamElement},
};

const OWNER: &str = "http://jabber.org/protocol/muc#owner";
const ADMIN: &str = "http://jabber.org/protocol/muc#admin";
const RETRACT: &str = "urn:xmpp:message-retract:1";
const DEVICES: &str = "eu.siacs.conversations.axolotl.devicelist";
const BUNDLES: &str = "eu.siacs.conversations.axolotl.bundles:";
/// OMEMO bilmeyen istemcilerin gösterdiği metin.
const FALLBACK: &str =
    "Bu mesaj OMEMO ile şifreli. Okumak için OMEMO destekleyen bir uygulama gerekir.";
const HINTS: &str = "urn:xmpp:hints";
const INVITE: &str = "jabber:x:conference";
/// Arşivden tek seferde istenen mesaj.
const PAGE: usize = 100;
const SITE: &str = "https://github.com/Padrosum/turna";
/// Bağlantı yokken kaçan mesajları isteyen arşiv sorgusu.
const MISSED: &str = "missed";
type Time = chrono::DateTime<chrono::Local>;

/// Kodlanmış ses dosyası.
pub type Sound = std::sync::Arc<Vec<u8>>;

pub enum Cmd {
    Text(BareJid, String),
    /// Yanıt ve düzenleme: sohbet, metin, hedefin sıra numarası.
    Reply(BareJid, String, i32),
    Edit(BareJid, String, i32),
    /// Tepkiyi ver, aynısıysa geri al.
    React(String, i32, String),
    /// Yazmaya başladık veya durduk.
    Typing(BareJid, bool),
    Photo(BareJid, Vec<u8>),
    Voice(BareJid, Sound),
    /// Olduğu gibi gönderilecek dosya ve adı.
    File(BareJid, String, Vec<u8>),
    Fetch(String),
    /// Tam grup adresi veya kendi sunucumuzda açılacak kısa ad.
    Join(String),
    Leave(BareJid),
    Invite(BareJid, BareJid),
    /// Sohbet bu cihazda okundu, diğerlerine ve istenirse karşı tarafa bildir.
    Read(String, bool),
    /// Sohbetin daha eski mesajlarını getir.
    Older(String),
    /// Mesajı sil: sohbet, sıra numarası, herkesten mi.
    Erase(String, i32, bool),
    /// Yeni grup: adı, davetliler ve şifreleme.
    Create(String, Vec<BareJid>, bool),
    /// Kişinin şifreleme desteğini sor.
    Peek(BareJid),
    Secure(String, bool),
    /// Sohbetteki cihaz anahtarlarını göster.
    Keys(String),
    Trust(String, Option<Trust>),
    /// Kişiyi verilen adla ekle veya adını değiştir.
    Person(BareJid, String),
    Unlist(BareJid),
    /// Eklenme isteğini kabul et veya geri çevir.
    Answer(BareJid, bool),
    /// Kişiyi engelle veya engelini kaldır.
    Block(BareJid, bool),
    /// Sohbeti listenin başında tut. Yalnız bu cihazda geçerlidir.
    Pin(String, bool),
    /// Kendi profil fotoğrafımız, boş ise kaldır.
    Face(Option<Vec<u8>>),
    /// Grubun üyelerini göster.
    Crew(BareJid),
    /// Üyenin yetkisi: 0 çıkar, 1 üye, 2 yönetici, 3 kurucu.
    Rank(BareJid, BareJid, u8),
    Rename(BareJid, String),
    /// Saklanan mesajlarda ara.
    Find(String),
    /// Arama sonucundaki mesaja kadar geçmişi aç.
    Until(String, i32),
    /// Cihazda duran fotoğrafları göster, indirme.
    Cached(Vec<String>),
    /// Sohbetin geçmişini bu cihazdan sil.
    Clear(String),
    /// Mesajların saklanacağı gün, 0 süresiz.
    Keep(u32),
    Backup(String),
    Restore(Vec<u8>, String),
    /// Otomatik yedek: yeni kodla aç, eldeki kodla geri yükle ve sürdür, hemen al, kapat.
    SpareOn,
    SpareBack(String),
    SpareNow,
    SpareOff,
    /// Açık gruplarda ara: sorgu ve sonraki sayfanın başı, ilk sayfada boş.
    Places(String, String),
    /// Sunucu yönetimi: üyeler, yeni davet, yeni parola, hesap silme.
    Desk,
    NewMember,
    Password(BareJid),
    Delete(BareJid),
    /// Sesli arama: ara, yanıtla, kapat veya reddet, mikrofonu sustur.
    Call(BareJid),
    /// Görüntülü ara, kamerayı aç (çalıyorsa yanıtla) veya kapat, diğer kameraya geç.
    Watch(BareJid),
    Camera(bool),
    Flip,
    PickUp,
    Hang,
    Mute(bool),
    /// Çıkış: bu cihazın anahtarlarını sunucudan ve diskten sil. Kanal, iş bitene
    /// kadar oturumu açık tutar.
    Forget(#[allow(dead_code)] tokio::sync::oneshot::Sender<()>),
}
/// Parmak iziyle gösterilen bir cihaz.
pub struct Print {
    pub who: String,
    pub print: String,
    pub trust: Option<Trust>,
    pub trusted: bool,
}
#[derive(Default)]
pub struct Line {
    /// Silme isteğinde mesajı gösteren sıra numarası.
    pub uid: i32,
    /// Göndereni tarafından silindi.
    pub gone: bool,
    pub chat: String,
    pub sender: String,
    pub text: String,
    pub link: String,
    pub own: bool,
    pub unread: bool,
    pub secure: bool,
    /// Sıralama ve okunma için milisaniye.
    pub at: i64,
    pub time: String,
    /// Yanıtlanan mesajın yazanı ve metni.
    pub quote: Option<(String, String)>,
    pub edited: bool,
    /// Aramanın sonucu. Yanıtlanamaz, düzenlenemez.
    pub call: bool,
    /// Kişi sohbetinde 1 iletildi, 2 okundu.
    pub tick: u8,
    pub reactions: Vec<(String, usize)>,
    /// Kendi tepkimiz.
    pub mine: String,
}
/// Mesajın yerine Turna'nın yazdığı açıklamalar. Saklanırken Türkçe kalır, gösterilirken çevrilir.
const SEALED: [&str; 6] = [
    "Şifreli mesaj. Bu cihazda açılamıyor.",
    "Bu mesajı bu cihazdan gönderdin ama metni saklanmamış.",
    "Bu mesaj bu cihaz için şifrelenmemiş.",
    "Şifreli mesajın göndereni bilinmiyor.",
    "Engellediğin bir cihazdan mesaj geldi.",
    "Bu mesaj çözülemedi.",
];
impl Line {
    /// Ekranda görünecek metin. Kişilerin yazdığı hiçbir zaman çevrilmez.
    pub fn shown(&self) -> String {
        if self.call {
            crate::words::parts(&self.text)
        } else if SEALED.contains(&self.text.as_str()) {
            tr(&self.text).into()
        } else {
            self.text.clone()
        }
    }
}
pub enum Update {
    Online,
    Link(bool),
    /// Saklanan geçmiş hazır, bağlantı henüz yok.
    Opened,
    /// Kişi, adı ve isteğimizin onayını bekliyor mu.
    Contact(String, String, bool),
    /// Kişi listeden çıktı.
    Unlisted(String),
    /// Kişi bizi eklemek istiyor, `false` ise istek kapandı.
    Asked(String, bool),
    Blocked(String, bool),
    Pinned(String, bool),
    /// Profil fotoğrafı değişti, boş ise kaldırıldı.
    Face(String, Option<Face>),
    /// Grup, bizim yetkimiz ve üyeler.
    Crew(String, u8, Vec<Mate>),
    /// 0 çevrimdışı, 1 meşgul, 2 uzakta, 3 çevrimiçi.
    Presence(String, u8),
    /// Sohbetin saklanan mesajları ve daha eskisi var mı.
    Past(String, Vec<Line>, Option<bool>),
    Found(String, Vec<Hit>),
    Cleared(String),
    /// Bu andan eski mesajlar silindi.
    Pruned(i64),
    Keeping(u32),
    Backup(Option<Vec<u8>>),
    /// Yedek geldi, ekrandaki mesajlar yeniden verilecek.
    Reset,
    Restored(Result<usize, String>),
    /// Otomatik yedeğin durumu ve hesaptaki yedekten geri yüklemenin sonucu.
    Spare(Shown),
    SpareBack(Result<usize, String>),
    /// Grup adresi, adı ve bilinen üye sayısı.
    Group(String, Option<String>, Option<usize>),
    /// Grup adresi, katılım durumu, ekranda açılsın mı.
    Joined(String, bool, bool),
    Invited(String, String),
    /// Gruptan başka bir cihazda ayrılındı.
    Left(String),
    Line(Line),
    /// Sohbet bu ana kadar okundu.
    Read(String, i64),
    /// Sunucu mesaj geçmişini saklıyor. Kişi sohbetlerinde daha eskisi var mı.
    Archive(bool),
    /// Eski mesaj isteği bitti, daha fazlası var mı.
    Older(String, bool),
    Photo(String, Option<Pixels>),
    Voice(String, Option<Sound>),
    Sent,
    Failed(String),
    /// Sohbetin uçtan uca şifrelemesi açıldı veya kapandı.
    Secure(String, bool),
    /// Sohbet, bu cihazın parmak izi ve sohbetteki cihazlar.
    Keys(String, String, Vec<Print>),
    /// Mesaj silindi. `true` ise yerinde bir not kalır.
    Erased(String, i32, bool),
    /// Sohbet, sıra numarası, yeni metin ve bağlantısı.
    Edited(String, i32, String, String),
    /// Mesajın bütün tepkileri ve bizimki.
    Reacted(String, i32, Vec<(String, usize)>, String),
    Ticked(String, i32, u8),
    /// Sohbet, gruptaki adı ve yazıyor mu.
    Typing(String, String, bool),
    /// Gönderilemeyen metin taslağa geri döner.
    Unsent(String, String),
    /// Dizinde bulunanlar: sorgu, gruplar ve sonraki sayfanın başı. `true` ise
    /// öncekilere eklenir, yanıt gelmediyse boştur.
    Places(String, Option<(Vec<Place>, String)>, bool),
    /// Kendi sunucumuzda bulunan açık gruplar.
    Near(String, Vec<Place>),
    /// Sunucunun yöneticisiyiz, davet de oluşturabiliyoruz.
    Admin(bool, bool),
    Members(Vec<Member>),
    /// Yeni davet bağlantısı.
    Invitation(String),
    /// Üyenin yeni parolası.
    Password(String, String),
    /// Süren arama, bittiyse boş.
    Call(Option<Ring>),
    /// Hata olmayan kısa bilgi.
    Notice(String),
    Closed(String),
}
#[derive(Clone, Debug)]
struct Emitter(std::sync::mpsc::Sender<Update>);
impl Emitter {
    fn emit(&self, update: Update) {
        let _ = self.0.send(update);
        shared::wake();
    }
    fn failed(&self, text: impl Into<String>) {
        self.emit(Update::Failed(text.into()))
    }
}

pub fn address(s: &str) -> Option<BareJid> {
    s.trim()
        .parse::<BareJid>()
        .ok()
        .filter(|j| j.node().is_some())
}
/// Oturumun nasıl açılacağı.
pub struct Start {
    pub jid: BareJid,
    pub password: String,
    pub server: String,
    /// Arka planda açılıyor, ağ gelene kadar bekler.
    pub patient: bool,
    /// Bu cihazda kayıtlı hesap. Geçmişi bağlantıdan önce gösterilir.
    pub saved: bool,
    /// Yeni hesap açılıyor. İçindeki davet kodu boş olabilir.
    pub create: Option<String>,
    pub vault: Option<(std::path::PathBuf, [u8; 32])>,
}
pub fn launch(
    start: Start,
    mut rx: mpsc::Receiver<Cmd>,
    tx: std::sync::mpsc::Sender<Update>,
    stop: tokio::sync::oneshot::Receiver<()>,
) {
    std::thread::spawn(move || {
        let emit = Emitter(tx);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            tokio::select! {
                _ = stop => {},
                result = async {
                    if let Some(invite) = &start.create {
                        let connector = Connector { server: start.server.clone(), emit: emit.clone() };
                        register(&connector, &start.jid, &start.password, invite).await?;
                    }
                    run(start, &mut rx, emit.clone()).await
                } => {
                    if let Err(e) = result {
                        emit.emit(Update::Closed(e.into()));
                        shared::closed();
                    }
                }
            }
        });
        rt.shutdown_background();
    });
}

/// Her denemede adresi yeniden çözer. Böylece ağ değişince de bağlanabilir.
#[derive(Clone, Debug)]
struct Connector {
    server: String,
    emit: Emitter,
}
impl ServerConnector for Connector {
    type Stream = <StartTlsServerConnector as ServerConnector>::Stream;
    async fn connect(
        &self,
        jid: &Jid,
        ns: &'static str,
        timeouts: Timeouts,
    ) -> Result<(PendingFeaturesRecv<Self::Stream>, ChannelBinding), Error> {
        self.emit.emit(Update::Link(false));
        let work = async {
            // Adresi IP olan sunucunun SRV kaydı olmaz.
            let bare = jid.domain().as_str().parse::<std::net::IpAddr>().is_ok();
            let dns = if self.server.is_empty() && !bare && !cfg!(target_os = "android") {
                DnsConfig::srv_default_client(jid.domain().as_ref())
            } else {
                let host = if self.server.is_empty() {
                    jid.domain().to_string()
                } else {
                    self.server.clone()
                };
                let endpoint = if host.contains(':') {
                    host
                } else {
                    format!("{host}:5222")
                };
                let mut ips = tokio::net::lookup_host(endpoint).await?.collect::<Vec<_>>();
                ips.sort_by_key(|ip| ip.is_ipv6());
                let addr = ips
                    .first()
                    .ok_or(std::io::Error::from(std::io::ErrorKind::NotFound))?
                    .to_string();
                DnsConfig::Addr { addr }
            };
            StartTlsServerConnector::from(dns)
                .connect(jid, ns, timeouts)
                .await
        };
        timeout(Duration::from_secs(20), work)
            .await
            .map_err(|_| Error::from(std::io::Error::from(std::io::ErrorKind::TimedOut)))?
    }
}

type Stream = <Connector as ServerConnector>::Stream;
const CLOSED: &str = "Sunucuya bağlanılamadı. Adını ve bağlantını kontrol et.";
/// Kayıt formunu ister (XEP-0077). Turna yalnız ad ve parola isteyen sunucularda hesap açar.
async fn registration(
    connector: &Connector,
    jid: &BareJid,
    invite: &str,
) -> Result<XmppStream<Stream>, &'static str> {
    let timeouts = Timeouts {
        read_timeout: Duration::from_secs(20),
        response_timeout: Duration::from_secs(10),
    };
    let (stream, _) = connector
        .connect(&jid.clone().into(), ns::JABBER_CLIENT, timeouts)
        .await
        .map_err(|_| CLOSED)?;
    let received: Result<(StreamFeatures, XmppStream<Stream>), _> = stream.recv_features().await;
    let (_, mut stream) = received.map_err(|_| CLOSED)?;
    if !invite.is_empty() {
        let preauth = Element::builder("preauth", "urn:xmpp:pars:0")
            .attr("token".try_into().unwrap(), invite)
            .build();
        let answer = exchange(&mut stream, jid, IqRequest::Set(preauth)).await?;
        answer
            .map_err(|_| "Davet geçersiz, kullanılmış veya süresi dolmuş. Yeni bir davet iste.")?;
    }
    let query = Element::bare("query", ns::REGISTER);
    let form = exchange(&mut stream, jid, IqRequest::Get(query)).await?;
    let form = form.ok().flatten();
    // Bazı sunucular aynı alanları ayrıca veri formuyla verir.
    let mut fields = vec![];
    for child in form.iter().flat_map(Element::children) {
        match child.name() {
            "instructions" => {}
            "x" => fields.extend(
                child
                    .children()
                    .filter(|c| c.name() == "field")
                    .filter(|c| !matches!(c.attr("type"), Some("hidden" | "fixed")))
                    .filter_map(|c| c.attr("var")),
            ),
            name => fields.push(name),
        }
    }
    let known = ["username", "password"];
    if !known.iter().all(|k| fields.contains(k)) || !fields.iter().all(|f| known.contains(f)) {
        return Err("Bu sunucu uygulamadan hesap açtırmıyor. Hesabını sunucunun sitesinden aç.");
    }
    Ok(stream)
}
async fn exchange(
    stream: &mut XmppStream<Stream>,
    jid: &BareJid,
    request: IqRequest,
) -> Result<Result<Option<Element>, StanzaError>, &'static str> {
    let (to, id) = (jid.domain().as_str().parse::<Jid>().ok(), random());
    let iq = match request {
        IqRequest::Get(payload) => Iq::Get {
            from: None,
            to,
            id: id.clone(),
            payload,
        },
        IqRequest::Set(payload) => Iq::Set {
            from: None,
            to,
            id: id.clone(),
            payload,
        },
    };
    let iq = XmppStreamElement::Stanza(iq.into());
    stream.send(&iq).await.map_err(|_| CLOSED)?;
    let answer = async {
        while let Some(Ok(element)) = stream.next().await {
            let Ok(element) = element.into_read_error() else {
                continue;
            };
            match element {
                XmppStreamElement::Stanza(Stanza::Iq(Iq::Result {
                    id: found, payload, ..
                })) if found == id => return Ok(Ok(payload)),
                XmppStreamElement::Stanza(Stanza::Iq(Iq::Error {
                    id: found, error, ..
                })) if found == id => return Ok(Err(error)),
                _ => {}
            }
        }
        Err(CLOSED)
    };
    timeout(Duration::from_secs(20), answer)
        .await
        .map_err(|_| CLOSED)?
}
/// Sunucuda yeni hesap açar.
async fn register(
    connector: &Connector,
    jid: &BareJid,
    password: &str,
    invite: &str,
) -> Result<(), &'static str> {
    let mut stream = registration(connector, jid, invite).await?;
    let name = jid.node().map(|n| n.as_str()).unwrap_or_default();
    let field = |tag: &str, text: &str| Element::builder(tag, ns::REGISTER).append(text).build();
    let query = Element::builder("query", ns::REGISTER)
        .append(field("username", name))
        .append(field("password", password))
        .build();
    match exchange(&mut stream, jid, IqRequest::Set(query)).await? {
        Ok(_) => Ok(()),
        Err(e) => Err(match e.defined_condition {
            DefinedCondition::Conflict => "Bu kullanıcı adı alınmış. Başka bir ad dene.",
            _ if e.type_ == ErrorType::Wait => {
                "Sunucu şu an yeni hesap açmıyor. Bir süre sonra tekrar dene."
            }
            _ => "Sunucu hesabı açmadı. Başka bir ad veya daha güçlü bir parola dene.",
        }),
    }
}

/// Gönderilen dosyanın bu cihazda gösterilecek hâli.
enum Media {
    Photo(Pixels),
    Voice(Sound),
    File(String),
}
impl Media {
    fn name(&self) -> &'static str {
        match self {
            Media::Photo(_) => tr("Fotoğraf"),
            Media::Voice(_) => tr("Sesli mesaj"),
            Media::File(_) => tr("Dosya"),
        }
    }
    fn mime(&self, sealed: bool) -> &'static str {
        match self {
            // Şifreli dosyanın türü sunucuya söylenmez.
            _ if sealed => "application/octet-stream",
            Media::Photo(_) => "image/jpeg",
            Media::Voice(_) => "audio/mp4",
            Media::File(name) => photo::opens(name).unwrap_or("application/octet-stream"),
        }
    }
}
enum File {
    Photo(Vec<u8>),
    Voice(Sound),
    Any(String, Vec<u8>),
}
struct Job {
    to: BareJid,
    data: Vec<u8>,
    media: Media,
    /// Şifreli dosyanın bağlantıya eklenecek anahtarı.
    secret: Option<String>,
    /// Bu cihazda saklanacak şifresiz hâli. Dosya ve videoda boştur.
    copy: Vec<u8>,
}
/// Anahtarlar hazır olana kadar bekleyen gönderim.
struct Out {
    to: BareJid,
    text: String,
    file: Option<File>,
    /// Yüklenmiş dosyanın bağlantısı, dosya şifreliyse `true`.
    link: Option<bool>,
    about: Option<About>,
}
enum Plan {
    Plain,
    Secure(Vec<(String, u32)>),
    Wait,
    Refuse(String),
}
struct Devices {
    ids: Vec<u32>,
    at: Instant,
    /// Sunucu yanıt vermedi, destek bilinmiyor.
    failed: bool,
}
/// Çözülmeyi bekleyen şifreli mesaj.
struct Held {
    arrival: Arrival,
    message: xml::Encrypted,
    from: Option<String>,
}
struct Setup {
    name: String,
    guests: Vec<BareJid>,
    secure: bool,
}
/// Arşivin hangi bölümü isteniyor. Sayı, kalan sayfa hakkı.
enum Page {
    Latest(String, u16),
    Missed(String, u16),
    Older(BareJid, String),
    /// Geri yüklenen yedekle bugün arasındaki boşluk. Yeni mesaj sayılmaz.
    Fill(String, u16),
}
enum Ask {
    Roster,
    /// Kişi listesindeki değişikliğin yanıtı.
    Person(String),
    Blocks,
    Block(String, bool),
    Face(String),
    FaceData(String, String),
    /// Yayımlanan fotoğraf, bilgisi mi, son deneme mi.
    Portrait(Vec<u8>, bool, bool),
    Tools,
    Run(desk::Task),
    /// Aramanın aktarma sunucuları ve oturum isteğinin yanıtı.
    Relays(String),
    Jingle(String),
    Places(String, bool),
    Near(String),
    Crew(BareJid, u8),
    Rank(BareJid, BareJid, u8),
    Form(BareJid, String),
    Renamed(BareJid, String),
    /// Otomatik yedek: hesaptakiler, yükleme yeri, kaydın yazılması.
    Spare,
    SpareSlot(i64, Vec<u8>),
    Spared(i64),
    Marks,
    History(Option<BareJid>, Page),
    Ignore,
    Bookmarks,
    Services,
    Service(Jid),
    Room(BareJid),
    Slot(Job),
    Configure(BareJid),
    Save(BareJid),
    Devices(String),
    /// Cihaz paketi. `true`, bozulan oturumu yeniler.
    Bundle(String, u32, bool),
    People(BareJid),
    /// Herkese açık anahtar kaydı, `true` ise son deneme.
    Public(String, Element, bool),
}
enum Inner {
    Reply(Ask, Option<Element>),
    Ready(BareJid, Option<(Vec<u8>, Media)>, bool),
    Uploaded(BareJid, Media, Option<String>, bool),
    JoinCheck(BareJid),
    Late,
    /// Aramanın bağlantısından gelen haber ve süre denetimi.
    Media(String, crate::call::Said),
    CallCheck(String, call::Check),
    /// Küçültülmüş profil fotoğrafı.
    Portrait(Option<Vec<u8>>),
    /// Çözülmüş yedek.
    Restored(Result<Vec<u8>, &'static str>),
    /// Otomatik yedek hazırlandı, yüklendi veya hesaptakiler açıldı.
    Packed(i64, Option<Vec<u8>>),
    Spared(i64, Option<String>),
    SpareOpened(Result<(String, Vec<Vec<u8>>), &'static str>),
}
struct Room {
    nick: String,
    joined: bool,
    /// Kullanıcı bu oturumda kendisi istedi.
    asked: bool,
    saved: bool,
    /// Hesabın yer imlerinde duruyor. Oradan silinirse gruptan çıkılır.
    kept: bool,
    /// Geçmiş aktarımı bitti, sonraki mesajlar yeni.
    synced: bool,
    members: HashSet<String>,
    /// Bu hesabın diğer cihazlarının takma adları.
    own: HashSet<String>,
    /// Takma adların gerçek adresleri.
    jids: HashMap<String, String>,
    /// Üye listesi. Şifreli mesaj çevrimdışı üyelere de gider.
    people: HashSet<String>,
    people_at: Option<Instant>,
    found: HashSet<String>,
    gathering: u8,
    /// Üyeye özel ve gerçek adresleri gösteriyor, şifrelenebilir.
    private: Option<bool>,
    setup: Option<Setup>,
    /// İçeridekilerin takma adı ve yetkisi.
    posts: HashMap<String, u8>,
    /// Bilinen üyelerin adresi ve yetkisi.
    crew: HashMap<String, u8>,
    /// Üye listesi ekranda açıldı, değişiklikler gösterilir.
    watched: bool,
}
type Reacted = ((bool, String), i64, Vec<String>);
/// Aynı mesaj canlı, diğer cihazdan ve arşivden gelebilir. Bir kez gösterilir.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Seen {
    #[serde(skip)]
    uid: i32,
    gone: bool,
    own: bool,
    sender: String,
    who: Option<String>,
    /// Mesajın kendi kimliği, saklanan şifreli metninin ve düzenlemelerinin anahtarları.
    stanza: String,
    secrets: Vec<String>,
    secure: bool,
    archive: String,
    id: String,
    text: String,
    at: i64,
    old: bool,
    /// Ekranda görünen son metin ve dosya bağlantısı.
    body: String,
    link: String,
    quote: Option<(String, String)>,
    /// Geldiğinde kullanıcıya yeniydi.
    unread: bool,
    /// Şifresi bu cihazda çözülemedi, metni yalnız bir açıklama.
    locked: bool,
    /// Hedefi bilinmeyen düzenleme, mesaj olarak gösterildi.
    patched: bool,
    /// Yalnız bu cihazdan silindi.
    #[serde(skip)]
    hidden: bool,
    /// Son düzenlemenin zamanı.
    edited: i64,
    /// Kimden (biz mi, adı), ne zaman, hangi tepkiler.
    reactions: Vec<Reacted>,
    tick: u8,
    /// Gönderen okundu bilgisi istedi.
    markable: bool,
    /// Aramanın sonucu.
    call: bool,
}
/// Göndereninin sildiği mesaj.
struct Gone {
    own: bool,
    sender: String,
    who: Option<String>,
    /// Grupta arşiv kimliği, birebirde mesaj kimliği.
    id: String,
    group: bool,
}
impl Gone {
    /// Silme isteği yalnız mesajı yazandan geliyorsa geçerlidir.
    fn hits(&self, own: bool, sender: &str, who: &Option<String>, id: &str) -> bool {
        let author = match (&self.who, who) {
            (Some(a), Some(b)) => a == b && (self.group || self.sender == sender),
            _ => self.sender == sender,
        };
        !id.is_empty() && self.id == id && self.own == own && author
    }
}
struct Arrival {
    chat: String,
    /// Gönderenin bilinen gerçek adresi.
    who: Option<String>,
    /// Şifreli metnin kasadaki anahtarı.
    secret: String,
    sender: String,
    text: String,
    /// Gönderen, metnin bir dosya bağlantısı olduğunu belirtti.
    file: bool,
    own: bool,
    secure: bool,
    locked: bool,
    archive: String,
    id: String,
    at: Time,
    /// Arşivden veya gecikmeli geldi.
    old: bool,
    /// Kullanıcıya yeni, bildirilir.
    fresh: bool,
    /// Düzenlediği mesaj.
    replace: Option<String>,
    reply: Option<about::Link>,
    markable: bool,
    call: bool,
}
/// Arşivden gelen mesajın kimliği, zamanı ve yeni olup olmadığı.
struct Stored {
    archive: String,
    at: Option<Time>,
    fresh: bool,
}
struct Session {
    client: Client,
    me: BareJid,
    emit: Emitter,
    inner: mpsc::UnboundedSender<Inner>,
    rooms: HashMap<BareJid, Room>,
    names: HashMap<String, String>,
    upload: Option<(Jid, u64)>,
    conference: Option<String>,
    desk: desk::Desk,
    spare: spare::Spare,
    calls: call::Calls,
    seen: HashMap<String, VecDeque<Seen>>,
    /// Sohbet başına okunan son mesajın arşiv kimliği.
    marks: HashMap<String, String>,
    /// Arşiv başına en yeni mesaj. Boş anahtar kendi arşivimiz.
    newest: HashMap<String, (i64, String)>,
    /// Kopmadan önceki en yeni mesajlar. Kaçanlar bunlardan sonra aranır.
    resume: HashMap<String, String>,
    /// Sohbet başına istenen en eski sayfanın başı.
    oldest: HashMap<String, String>,
    /// Toplu gelen mesajların sohbet başına tek bildirimi.
    late: HashMap<String, (usize, String, bool)>,
    vault: Option<Vault>,
    devices: HashMap<String, Devices>,
    /// Yanıtı beklenen anahtar istekleri.
    asking: HashSet<String>,
    /// Paketi alınamayan cihazlar.
    broken: HashSet<(String, u32)>,
    /// Bu oturumda yeniden kurulan veya yanıtlanan oturumlar.
    greeted: HashSet<(String, u32)>,
    /// Şifreli mesajı okuyamadığı söylenen grup üyeleri.
    told: HashSet<(String, String)>,
    outbox: VecDeque<Out>,
    held: Vec<Held>,
    /// İşlenen arşiv kayıtları ve son kaydı henüz işlenmemiş sayfaların yanıtları.
    passed: HashSet<String>,
    pages: Vec<(String, Ask, Option<Element>)>,
    /// İlk geçmiş alındı. Oturum kuran iletiler sonrakilerden önce çözülmeli.
    ready: bool,
    /// Son verilen mesaj sıra numarası.
    uid: i32,
    /// Hedefi henüz gelmemiş silme istekleri.
    gone: HashMap<String, Vec<Gone>>,
    /// Hedefi henüz gelmemiş düzenleme, tepki ve okundu bilgileri.
    later: HashMap<String, Vec<Change>>,
    /// Karşı tarafın okuduğu son mesajımızın zamanı.
    read_to: HashMap<String, i64>,
    /// Okuduğumuzu son bildirdiğimiz mesaj.
    told_read: HashMap<String, String>,
    /// Anahtarları ekranda açık olan sohbet.
    panel: String,
    /// Cihaz listemizi bu kadar kez düzelttik.
    listed: u8,
    store: Option<Store>,
    shelf: Option<Shelf>,
    metas: HashMap<String, Meta>,
    /// Diske yazılmayı bekleyen mesajlar ve sohbet bilgileri.
    dirty: HashSet<(String, i32)>,
    fresh: HashSet<String>,
    unsaved: bool,
    /// Arşivlerde diske yazılmış en son yer.
    saved: HashMap<String, (i64, String)>,
    /// Kaçanları hâlâ alınan arşivler ve kaldığımız zaman.
    catching: HashMap<String, i64>,
    /// Sohbet başına ekrandaki en eski mesaj.
    edge: HashMap<String, (i64, i32)>,
    /// Saklama süresinden eski mesajı atlanan sohbetler.
    floored: HashSet<String>,
    /// Kasadan silinecek metinler, birlikte yazılır.
    trash: Vec<String>,
    /// Mesajların saklandığı gün, 0 süresiz.
    days: u32,
    pruned: Instant,
    /// Kişilerin açık uygulamaları ve durumları.
    online: HashMap<String, HashMap<String, u8>>,
    /// Bağlantıyı bekleyen komutlar.
    stash: Vec<Cmd>,
    /// Sunucu engellemeyi destekliyor.
    blocking: bool,
    /// Bu oturumda fotoğrafı sorulanlar ve bilinen fotoğrafların kimlikleri.
    faced: HashSet<String>,
    faces: HashMap<String, String>,
}

async fn run(
    start: Start,
    rx: &mut mpsc::Receiver<Cmd>,
    emit: Emitter,
) -> Result<(), &'static str> {
    let me = start.jid;
    let client = Client::new_with_connector(
        me.clone(),
        start.password,
        Connector {
            server: start.server,
            emit: emit.clone(),
        },
        Timeouts {
            read_timeout: Duration::from_secs(120),
            response_timeout: Duration::from_secs(30),
        },
    );
    let (inner, mut results) = mpsc::unbounded_channel();
    let mut s = Session {
        client,
        me,
        emit,
        inner,
        rooms: HashMap::new(),
        names: HashMap::new(),
        upload: None,
        conference: None,
        desk: Default::default(),
        spare: Default::default(),
        calls: Default::default(),
        seen: HashMap::new(),
        marks: HashMap::new(),
        newest: HashMap::new(),
        resume: HashMap::new(),
        oldest: HashMap::new(),
        late: HashMap::new(),
        vault: None,
        devices: HashMap::new(),
        asking: HashSet::new(),
        broken: HashSet::new(),
        greeted: HashSet::new(),
        told: HashSet::new(),
        outbox: VecDeque::new(),
        held: vec![],
        passed: HashSet::new(),
        pages: vec![],
        ready: false,
        uid: 0,
        gone: HashMap::new(),
        later: HashMap::new(),
        read_to: HashMap::new(),
        told_read: HashMap::new(),
        panel: String::new(),
        listed: 0,
        store: None,
        shelf: None,
        metas: HashMap::new(),
        dirty: HashSet::new(),
        fresh: HashSet::new(),
        unsaved: false,
        saved: HashMap::new(),
        catching: HashMap::new(),
        edge: HashMap::new(),
        floored: HashSet::new(),
        trash: vec![],
        days: 0,
        pruned: Instant::now(),
        online: HashMap::new(),
        stash: vec![],
        blocking: false,
        faced: HashSet::new(),
        faces: HashMap::new(),
    };
    let mut vault = start.vault;
    let mut patient = start.patient;
    if start.saved
        && let Some((dir, key)) = vault.take()
        && s.unlock_vault(&dir, &key)
    {
        s.emit.emit(Update::Opened);
        patient = true;
    }
    let mut up = false;
    let limit = tokio::time::sleep(Duration::from_secs(25));
    tokio::pin!(limit);
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(Cmd::Forget(_guard)) => {
                    s.hang_up().await;
                    s.forget(up).await;
                    return Ok(());
                }
                Some(cmd) if up => s.command(cmd).await,
                Some(cmd) => s.offline(cmd),
                None => return Ok(()),
            },
            Some(result) = results.recv() => s.result(result).await,
            _ = &mut limit, if !up && !patient => {
                return Err("Bağlanılamadı. Hesabını, parolanı ve sunucu adresini kontrol et.");
            }
            event = s.client.next() => match event {
                Some(Event::Online { resumed: true, .. }) if up => {
                    s.emit.emit(Update::Link(true));
                }
                Some(Event::Online { .. }) => {
                    if !std::mem::replace(&mut up, true) {
                        s.emit.emit(Update::Online);
                        // Yeni hesabın kasası ancak parola doğrulanınca kurulur.
                        if let Some((dir, key)) = vault.take() {
                            s.unlock_vault(&dir, &key);
                        }
                    }
                    s.begin().await;
                    for cmd in std::mem::take(&mut s.stash) {
                        s.command(cmd).await;
                    }
                }
                Some(Event::Stanza(stanza)) if up => s.stanza(stanza).await,
                Some(Event::Stanza(_)) => {}
                Some(Event::Disconnected(_)) | None => return Err(if up {
                    "Bağlantı kesildi. Yeniden giriş yap."
                } else {
                    "Bağlanılamadı. Hesabını ve sunucu adresini kontrol et."
                }),
            },
        }
        s.commit();
        if up {
            s.spare_due();
        }
        if s.ready && !s.trash.is_empty() {
            let trash = std::mem::take(&mut s.trash);
            s.wipe_texts(&trash);
        }
        if s.pruned.elapsed() > Duration::from_secs(3600) {
            s.prune();
        }
    }
}

impl Session {
    /// Yeni bir sunucu oturumunda kişi listesini, durumu ve eşitlemeyi kurar.
    async fn begin(&mut self) {
        self.emit.emit(Update::Link(true));
        // Kendi arşivimiz ilk kez alınırken de kalınan yer yazılmaz.
        self.catching.entry(String::new()).or_default();
        for (archive, (at, id)) in &self.newest {
            self.resume
                .entry(archive.clone())
                .or_insert_with(|| id.clone());
            self.catching.insert(archive.clone(), *at);
        }
        self.online.clear();
        self.ready = false;
        self.passed.clear();
        self.pages.clear();
        let carbons = IqRequest::Set(carbons::Enable.into());
        self.ask(None, carbons, Ask::Ignore).await;
        let roster = Roster {
            ver: None,
            items: vec![],
        };
        self.ask(None, IqRequest::Get(roster.into()), Ask::Roster)
            .await;
        let blocks = tokio_xmpp::parsers::blocking::BlocklistRequest;
        self.ask(None, IqRequest::Get(blocks.into()), Ask::Blocks)
            .await;
        let mut presence = Presence::new(Type::None);
        if let Ok(hash) = caps::hash_caps(&caps::compute_disco(&features()), Algo::Sha_1) {
            presence.payloads.push(caps::Caps::new(SITE, hash).into());
        }
        self.send(presence).await;
        // Okunma bilgisi mesajlardan önce gelmeli. Gerisi yanıtından sonra başlar.
        let marks = pubsub::PubSub::Items(pubsub::Items::new(ns::MDS));
        self.ask(None, IqRequest::Get(marks.into()), Ask::Marks)
            .await;
    }
    async fn sync(&mut self) {
        if self.vault.is_some() {
            self.ask_devices(&self.me.to_string()).await;
            self.publish_bundle().await;
        }
        self.ask_spare().await;
        let bookmarks = pubsub::PubSub::Items(pubsub::Items::new(ns::BOOKMARKS2));
        self.ask(None, IqRequest::Get(bookmarks.into()), Ask::Bookmarks)
            .await;
        if let Ok(domain) = Jid::new(self.me.domain().as_str()) {
            let query = DiscoItemsQuery {
                node: None,
                rsm: None,
            };
            self.info(domain.clone(), Ask::Service(domain.clone()))
                .await;
            self.ask(
                Some(domain.clone()),
                IqRequest::Get(query.into()),
                Ask::Services,
            )
            .await;
            self.ask_tools(domain).await;
        }
        for room in self.rooms.keys().cloned().collect::<Vec<_>>() {
            self.enter(&room).await;
        }
        let page = match self.resume.remove("") {
            Some(id) => Page::Missed(id, 1000),
            None => Page::Latest(String::new(), 3),
        };
        self.history(None, page).await;
    }
    /// Kendi arşivimizden veya grubun arşivinden bir sayfa ister.
    async fn history(&mut self, room: Option<BareJid>, page: Page) {
        let mut set = SetQuery {
            max: Some(PAGE),
            after: None,
            before: None,
            index: None,
        };
        let mut fields = vec![];
        let mut queryid = "history";
        match &page {
            Page::Latest(before, _) => set.before = Some(before.clone()),
            Page::Missed(after, _) => {
                set.after = Some(after.clone());
                queryid = MISSED;
            }
            Page::Fill(after, _) => set.after = Some(after.clone()),
            Page::Older(chat, before) => {
                set.before = Some(before.clone());
                if room.is_none() {
                    fields.push(Field::text_single("with", chat.as_str()));
                }
            }
        }
        let query = mam::Query {
            queryid: Some(mam::QueryId(queryid.into())),
            node: None,
            form: Some(DataForm::new(DataFormType::Submit, ns::MAM, fields)),
            set: Some(set),
            flip_page: false,
        };
        let to = room.clone().map(Jid::from);
        self.ask(to, IqRequest::Set(query.into()), Ask::History(room, page))
            .await;
    }
    async fn page(&mut self, room: Option<BareJid>, page: Page, payload: Option<Element>) {
        let fin = payload.and_then(|p| mam::Fin::try_from(p).ok());
        let first = fin.as_ref().and_then(|f| f.set.first.clone());
        let last = fin.as_ref().and_then(|f| f.set.last.clone());
        let more = fin.as_ref().is_some_and(|f| !f.complete);
        let archive = room.as_ref().map(BareJid::to_string).unwrap_or_default();
        match page {
            Page::Latest(_, left) => {
                if fin.is_some() {
                    self.emit.emit(Update::Archive(more));
                }
                if let Some(first) = first.filter(|_| more && left > 0) {
                    self.history(room, Page::Latest(first.item, left - 1)).await;
                } else {
                    self.caught_up(&archive).await;
                }
            }
            Page::Missed(_, left) => {
                if fin.is_none() {
                    // Kaldığımız mesaj arşivden silinmiş olabilir.
                    self.history(room, Page::Latest(String::new(), 20)).await;
                } else if let Some(last) = last.filter(|_| more && left > 0) {
                    self.history(room, Page::Missed(last, left - 1)).await;
                } else {
                    // Saklanan geçmişten eskisi sunucuda olabilir.
                    self.emit.emit(Update::Archive(true));
                    self.caught_up(&archive).await;
                }
            }
            Page::Fill(_, left) => {
                self.flush().await;
                if let Some(last) = last.filter(|_| more && left > 0) {
                    self.history(room, Page::Fill(last, left - 1)).await;
                }
            }
            Page::Older(chat, _) => {
                let id = chat.to_string();
                self.flush().await;
                if fin.is_none() && room.is_none() {
                    self.emit.failed("Eski mesajlar alınamadı. Tekrar dene.");
                    self.emit.emit(Update::Older(id, true));
                    return;
                }
                let whole = fin.is_some() && !(more && first.is_some());
                if whole {
                    self.meta(&id).start = true;
                }
                let more = more && first.is_some() && !self.floored.contains(&id);
                if let Some(first) = first {
                    self.oldest.insert(id.clone(), first.item);
                }
                self.emit.emit(Update::Older(id, more));
            }
        }
    }
    /// Arşivin kaçan bölümü bitti, kalınan yer artık yazılabilir.
    async fn caught_up(&mut self, archive: &str) {
        self.catching.remove(archive);
        if archive.is_empty() {
            self.ready = true;
            self.flush().await;
            self.tell_missed();
        }
    }
    async fn send(&mut self, stanza: impl Into<Stanza>) -> bool {
        matches!(
            timeout(
                Duration::from_secs(15),
                self.client.send_stanza(stanza.into())
            )
            .await,
            Ok(Ok(_))
        )
    }
    async fn ask(&mut self, to: Option<Jid>, request: IqRequest, ask: Ask) {
        let token = self.client.send_iq(to, request).await;
        let inner = self.inner.clone();
        // Bu sorgularda sunucunun "yok" yanıtı da bir bilgidir, yanıtsızlık değildir.
        let soft = matches!(ask, Ask::Devices(_) | Ask::Bundle(..) | Ask::People(_));
        tokio::spawn(async move {
            let reply = match timeout(Duration::from_secs(30), token).await {
                Ok(Ok(IqResponse::Result(payload))) => {
                    Some(payload.unwrap_or_else(|| Element::bare("empty", "")))
                }
                Ok(Ok(IqResponse::Error(e))) if soft && e.type_ != ErrorType::Wait => {
                    Some(Element::bare("empty", ""))
                }
                _ => None,
            };
            let _ = inner.send(Inner::Reply(ask, reply));
        });
    }
    async fn info(&mut self, to: Jid, ask: Ask) {
        let query = DiscoInfoQuery { node: None };
        self.ask(Some(to), IqRequest::Get(query.into()), ask).await;
    }
    async fn file(&mut self, to: BareJid, file: File) {
        if self.upload.is_none() {
            self.emit.emit(Update::Sent);
            self.emit.failed("Sunucun dosya göndermeyi desteklemiyor.");
            return;
        }
        self.outbox.push_back(Out {
            to,
            text: String::new(),
            file: Some(file),
            link: None,
            about: None,
        });
        self.pump().await;
    }
    async fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Text(to, text) => {
                self.outbox.push_back(Out {
                    to,
                    text,
                    file: None,
                    link: None,
                    about: None,
                });
                self.pump().await;
            }
            Cmd::Reply(to, text, uid) => self.about(to, text, uid, false).await,
            Cmd::Edit(to, text, uid) => self.about(to, text, uid, true).await,
            Cmd::React(chat, uid, emoji) => self.react(chat, uid, emoji).await,
            Cmd::Typing(to, on) => self.typing(to, on).await,
            Cmd::Photo(to, data) => self.file(to, File::Photo(data)).await,
            Cmd::Voice(to, data) => self.file(to, File::Voice(data)).await,
            Cmd::File(to, name, data) => self.file(to, File::Any(name, data)).await,
            Cmd::Create(name, guests, secure) => {
                // Rastgele ek, aynı adlı yabancı bir gruba girmeyi önler.
                let id = format!("{}-{}", slug(&name), &random()[..6]);
                let room = self
                    .conference
                    .as_ref()
                    .and_then(|host| address(&format!("{id}@{host}")));
                let Some(room) = room else {
                    self.emit.failed("Sunucun grup kurmayı desteklemiyor.");
                    return;
                };
                self.join(room.clone(), None, true).await;
                if let Some(state) = self.rooms.get_mut(&room) {
                    state.setup = Some(Setup {
                        name,
                        guests,
                        secure,
                    });
                }
            }
            Cmd::Peek(jid) => {
                self.plan(&jid).await;
            }
            Cmd::Secure(chat, on) => {
                self.set_mode(&chat, on);
                self.pump().await;
            }
            Cmd::Keys(chat) => {
                self.panel = chat.clone();
                if let Some(jid) = address(&chat) {
                    self.plan(&jid).await;
                }
                self.show_keys();
            }
            Cmd::Trust(print, trust) => {
                if let Some(vault) = &mut self.vault
                    && vault.set_trust(&print, trust).is_err()
                {
                    self.emit.failed("Güven kararı kaydedilemedi.");
                }
                self.show_keys();
                self.pump().await;
            }
            Cmd::Forget(_) => {}
            Cmd::Fetch(url) => self.fetch(url),
            Cmd::Cached(urls) => self.cached(urls),
            Cmd::Person(jid, name) => self.save_person(jid, name).await,
            Cmd::Unlist(jid) => self.remove_person(jid).await,
            Cmd::Answer(jid, yes) => self.answer(jid, yes).await,
            Cmd::Block(jid, on) => self.block(jid, on).await,
            Cmd::Pin(chat, on) => self.pin(chat, on),
            Cmd::Face(data) => self.pick_face(data).await,
            Cmd::Places(query, after) => self.seek_places(query, after).await,
            Cmd::Desk => self.open_desk().await,
            Cmd::NewMember => self.invite_member().await,
            Cmd::Password(who) => self.reset_password(who).await,
            Cmd::Delete(who) => self.delete_member(who).await,
            Cmd::Call(to) => self.dial(to, false).await,
            Cmd::Watch(to) => self.dial(to, true).await,
            Cmd::Camera(on) => {
                // Çalan arama kamerayla yanıtlandı.
                if on {
                    self.pick_up().await;
                }
                self.camera(on)
            }
            Cmd::Flip => self.flip(),
            Cmd::PickUp => self.pick_up().await,
            Cmd::Hang => self.hang_up().await,
            Cmd::Mute(on) => self.mute(on),
            Cmd::Crew(room) => self.ask_crew(room).await,
            Cmd::Rank(room, who, rank) => self.set_rank(room, who, rank).await,
            Cmd::Rename(room, name) => self.rename(room, name).await,
            Cmd::Find(query) => self.find(query),
            Cmd::Until(chat, uid) => self.open_until(&chat, uid),
            Cmd::Clear(chat) => self.clear_chat(&chat),
            Cmd::Keep(days) => self.keep_for(days),
            Cmd::Backup(password) => self.backup(password),
            Cmd::Restore(data, password) => self.restore(data, password),
            Cmd::SpareOn => self.spare_on(),
            Cmd::SpareBack(code) => self.spare_back(code),
            Cmd::SpareNow => self.spare_now(),
            Cmd::SpareOff => self.spare_off().await,
            Cmd::Join(target) => {
                let room = if target.contains('@') {
                    address(&target)
                } else {
                    let name = target.trim().to_lowercase().replace(' ', "-");
                    self.conference
                        .as_ref()
                        .and_then(|host| address(&format!("{name}@{host}")))
                };
                match room {
                    Some(room) => self.join(room, None, true).await,
                    None => self
                        .emit
                        .failed("Grubu ad@konferans.sunucu.org biçiminde yaz."),
                }
            }
            Cmd::Leave(room) => {
                if self.leave(&room).await {
                    self.unkeep(&room).await;
                }
            }
            Cmd::Erase(chat, uid, everyone) => self.erase(chat, uid, everyone).await,
            Cmd::Invite(room, who) => self.invite(&room, &who).await,
            Cmd::Read(chat, tell) => {
                if tell {
                    self.tell_read(&chat).await;
                }
                self.late.remove(&chat);
                self.read_here(&chat);
                let last = self.seen.get(&chat).and_then(|seen| {
                    seen.iter()
                        .filter(|s| !s.archive.is_empty())
                        .max_by_key(|s| s.at)
                });
                let Some(id) = last.map(|s| s.archive.clone()) else {
                    return;
                };
                if self.marks.get(&chat) == Some(&id) {
                    return;
                }
                let Some(jid) = address(&chat) else { return };
                let by = if self.is_group(&chat) {
                    jid
                } else {
                    self.me.clone()
                };
                self.marks.insert(chat.clone(), id.clone());
                let mark = Displayed {
                    stanza_id: StanzaId { id, by: by.into() },
                };
                self.publish(ns::MDS, chat, mark.into(), Ask::Ignore).await;
            }
            Cmd::Older(chat) => {
                let Some(jid) = address(&chat) else { return };
                if self.older_kept(&chat) {
                    return;
                }
                if self.metas.get(&chat).is_some_and(|m| m.start) {
                    self.emit.emit(Update::Older(chat, false));
                    return;
                }
                let before = self.oldest.get(&chat).cloned();
                let before = before.or_else(|| self.first_known(&chat));
                let before = before.unwrap_or_default();
                let room = self.rooms.contains_key(&jid).then(|| jid.clone());
                self.history(room, Page::Older(jid, before)).await;
            }
        }
    }
    async fn invite(&mut self, room: &BareJid, who: &BareJid) {
        let mut msg = Message::normal(Some(room.clone().into()));
        let user = MucUser {
            invite: Some(Invite {
                from: None,
                to: Some(who.clone().into()),
                reason: None,
            }),
            ..Default::default()
        };
        msg.payloads.push(user.into());
        let sent = self.send(msg).await;
        if let Some(state) = self.rooms.get_mut(room) {
            state.people_at = None;
        }
        self.emit.emit(if sent {
            Update::Notice(say!("{} gruba davet edildi.", who))
        } else {
            Update::Failed("Davet gönderilemedi.".into())
        });
    }
    async fn leave(&mut self, room: &BareJid) -> bool {
        let Some(old) = self.rooms.remove(room) else {
            return false;
        };
        if let Ok(to) = room.with_resource_str(&old.nick) {
            self.send(Presence::new(Type::Unavailable).with_to(to))
                .await;
        }
        let id = room.to_string();
        self.seen.remove(&id);
        self.newest.remove(&id);
        self.resume.remove(&id);
        self.catching.remove(&id);
        self.oldest.remove(&id);
        self.forget_chat(&id);
        true
    }
    /// Gruptan başka bir cihazda ayrılındı.
    async fn dropped(&mut self, room: BareJid) {
        // Kullanıcının yeni başlattığı katılma, eski kaydın silinmesiyle kesilmez.
        if self.rooms.get(&room).is_some_and(|r| r.asked && !r.joined) {
            return;
        }
        if self.leave(&room).await {
            shared::clear(&room.to_string());
            self.emit.emit(Update::Left(room.to_string()));
        }
    }
    /// Bekleyen gönderimleri sırayla yollar. Anahtarı eksik sohbet diğerlerini durdurmaz.
    async fn pump(&mut self) {
        let mut waiting = HashSet::new();
        for out in std::mem::take(&mut self.outbox) {
            if waiting.contains(&out.to) {
                self.outbox.push_back(out);
                continue;
            }
            match self.plan(&out.to).await {
                Plan::Wait => {
                    waiting.insert(out.to.clone());
                    self.outbox.push_back(out);
                }
                Plan::Refuse(why) => self.unsent(out, &why),
                Plan::Plain if out.link == Some(true) => self.unsent(
                    out,
                    "Şifreleme kapatıldığı için dosya gönderilmedi. Yeniden dene.",
                ),
                Plan::Plain => self.dispatch(out, None).await,
                Plan::Secure(devices) => self.dispatch(out, Some(devices)).await,
            }
        }
    }
    fn unsent(&self, out: Out, why: &str) {
        if out.file.is_some() {
            self.emit.emit(Update::Sent);
        } else if out.link.is_none() {
            self.emit.emit(Update::Unsent(out.to.to_string(), out.text));
        }
        self.emit.failed(why);
    }
    /// Sohbete nasıl yazılacağını belirler, eksik anahtarları ister.
    async fn plan(&mut self, to: &BareJid) -> Plan {
        let chat = to.to_string();
        let Some(vault) = &self.vault else {
            return Plan::Plain;
        };
        let mode = vault.mode(&chat);
        let room = self.rooms.get(to);
        if mode == Some(false) {
            return Plan::Plain;
        }
        let me = self.me.to_string();
        let group = room.is_some();
        let mut people = vec![chat.clone()];
        if let Some(room) = room {
            if mode.is_none() && (!room.joined || room.private == Some(false)) {
                return Plan::Plain;
            }
            if !room.joined {
                return Plan::Refuse("Gruba bağlı değilsin. Bağlanınca tekrar gönder.".into());
            }
            match room.private {
                None => return Plan::Wait,
                Some(false) => {
                    // Ayar sonradan düzelmiş olabilir, sonraki gönderim için sorulur.
                    self.info(to.clone().into(), Ask::Room(to.clone())).await;
                    return Plan::Refuse(
                        "Bu grup şifrelemeye uygun değil. Üyeye özel olmalı ve üye adreslerini göstermeli."
                            .into(),
                    );
                }
                Some(true) => {}
            }
            let fresh = |at: Instant| at.elapsed() < Duration::from_secs(60);
            if !room.people_at.is_some_and(fresh) {
                self.gather(to).await;
                return Plan::Wait;
            }
            let here = room.members.iter().filter_map(|n| room.jids.get(n));
            let all = here.chain(&room.people).cloned().collect::<HashSet<_>>();
            people = all.into_iter().collect();
        }
        people.retain(|p| *p != me);
        let mut wait = false;
        for jid in people.iter().chain([&me]) {
            let old = |d: &Devices| {
                let limit = if d.ids.is_empty() { 300 } else { 3600 };
                *jid != me && d.at.elapsed() > Duration::from_secs(limit)
            };
            if self.devices.get(jid).is_none_or(old) {
                self.ask_devices(jid).await;
                wait = true;
            }
        }
        if wait {
            return Plan::Wait;
        }
        let failed = people.iter().filter(|p| self.devices[*p].failed);
        let failed = failed.cloned().collect::<Vec<_>>();
        for jid in &failed {
            // Sonraki gönderimde yeniden sorulur.
            self.devices.remove(jid);
        }
        let ids = |jid: &String| self.devices.get(jid).map_or(&[][..], |d| &d.ids);
        // Grupta şifreleme, herkes okuyabilecekse kendiliğinden açılır.
        if group
            && mode.is_none()
            && (people.is_empty() || people.iter().any(|p| ids(p).is_empty()))
        {
            return Plan::Plain;
        }
        if !group {
            if !failed.is_empty() {
                return Plan::Refuse(
                    "Şifreleme anahtarları alınamadı. Birazdan tekrar gönder.".into(),
                );
            }
            if ids(&chat).is_empty() {
                return match mode {
                    None => Plan::Plain,
                    _ => Plan::Refuse(say!(
                        "{} şifreli mesaj alamıyor. Şifresiz yazmak için kilit düğmesinden şifrelemeyi kapat.",
                        self.title(&chat)
                    )),
                };
            }
        }
        let Some(vault) = &self.vault else {
            return Plan::Plain;
        };
        let mine = vault.device();
        let all = people.iter().chain([&me]);
        let all = all.flat_map(|jid| ids(jid).iter().map(move |id| (jid.clone(), *id)));
        let all = all
            .filter(|(jid, id)| *jid != me || *id != mine)
            .collect::<Vec<_>>();
        let missing = all.iter().filter(|d| {
            !vault.has_session(&d.0, d.1) && !self.broken.contains(d) && !vault.denies(&d.0, d.1)
        });
        let missing = missing.cloned().collect::<Vec<_>>();
        if mode.is_none() {
            self.set_mode(&chat, true);
        }
        if !missing.is_empty() {
            for (jid, device) in missing {
                self.ask_bundle(&jid, device, false).await;
            }
            return Plan::Wait;
        }
        let Some(vault) = &self.vault else {
            return Plan::Plain;
        };
        let usable = all
            .iter()
            .filter(|d| vault.has_session(&d.0, d.1) && vault.trusts(&d.0, d.1));
        let usable = usable.cloned().collect::<Vec<_>>();
        let mut silent = people
            .iter()
            .filter(|p| !usable.iter().any(|(jid, _)| jid == *p));
        if !group {
            if silent.next().is_some() {
                return Plan::Refuse(if vault.known(&chat).is_empty() {
                    "Karşı tarafın şifreleme anahtarı alınamadı. Birazdan tekrar gönder.".into()
                } else {
                    "Karşı tarafın güvendiğin bir cihazı yok. Kilit düğmesinden anahtarlarına bak."
                        .into()
                });
            }
            return Plan::Secure(usable);
        }
        let silent = silent.cloned().collect::<Vec<_>>();
        for jid in silent {
            if self.told.insert((chat.clone(), jid.clone())) {
                let who = self.title(&jid);
                self.emit.emit(Update::Notice(say!(
                    "{} bu gruptaki şifreli mesajları okuyamıyor.",
                    who
                )));
            }
        }
        Plan::Secure(usable)
    }
    async fn dispatch(&mut self, out: Out, devices: Option<Vec<(String, u32)>>) {
        if let Some(file) = out.file {
            let inner = self.inner.clone();
            let (to, secure) = (out.to, devices.is_some());
            tokio::task::spawn_blocking(move || {
                let ready = match file {
                    File::Photo(data) => photo::prepare(&data)
                        .ok()
                        .map(|(jpeg, pixels)| (jpeg, Media::Photo(pixels))),
                    File::Voice(data) => Some((data.to_vec(), Media::Voice(data))),
                    File::Any(name, data) => Some((data, Media::File(name))),
                };
                let _ = inner.send(Inner::Ready(to, ready, secure));
            });
            return;
        }
        let to = out.to.clone();
        let group = self.rooms.contains_key(&to);
        let mut msg = if group {
            Message::groupchat(Some(to.clone().into()))
        } else {
            Message::chat(Some(to.clone().into()))
        };
        let id = random();
        msg.id = Some(Id(id.clone()));
        let secure = devices.is_some();
        let (body, extra) = match out.about.as_ref().map(|a| a.wrap(&out.text, secure)) {
            None => (out.text.clone(), vec![]),
            Some(Some(wrapped)) => wrapped,
            Some(None) => {
                self.unsent(
                    out,
                    "Bu mesaj şifreliydi. Şifreleme kapalıyken düzenlenemez.",
                );
                return;
            }
        };
        let mut secret = String::new();
        if let (Some(devices), Some(vault)) = (devices, &mut self.vault) {
            match vault.encrypt(Some(&body), &devices) {
                Ok((sealed, count)) if group || count > 0 => {
                    secret = omemo::message_id(&sealed);
                    seal(&mut msg, sealed);
                }
                result => {
                    if let Err(e) = result {
                        eprintln!("Turna: mesaj şifrelenemedi: {e}");
                    }
                    self.unsent(out, "Mesaj şifrelenemediği için gönderilmedi.");
                    return;
                }
            }
        } else {
            msg.bodies.insert(Lang::default(), body.clone());
            if out.link.is_some() {
                let oob = Oob {
                    url: out.text.clone(),
                    desc: None,
                };
                msg.payloads.push(oob.into());
            }
        }
        let (replace, mut reply) = out.about.as_ref().map(About::target).unwrap_or_default();
        msg.payloads.extend(extra);
        if let Some((_, range)) = &mut reply {
            *range = about::replies(&msg).and_then(|r| r.1);
        }
        msg.payloads.push(Element::bare("active", ns::CHATSTATES));
        if !group && replace.is_none() {
            msg.payloads.push(Element::bare("request", ns::RECEIPTS));
            msg.payloads.push(Element::bare("markable", about::MARKERS));
        }
        if !self.send(msg).await {
            // Kitaplık kuyruğu korur ve bağlantı gelince yollar.
            self.emit
                .failed("Bağlantı zayıf. Mesaj, bağlantı geri gelince gönderilecek.");
        }
        if !group {
            self.deliver(Arrival {
                chat: to.to_string(),
                who: Some(self.me.to_string()),
                secret,
                sender: String::new(),
                text: body,
                file: out.link.is_some(),
                own: true,
                secure,
                locked: false,
                archive: String::new(),
                id,
                at: chrono::Local::now(),
                old: false,
                fresh: false,
                replace,
                reply,
                markable: false,
                call: false,
            });
        }
    }

    fn set_mode(&mut self, chat: &str, on: bool) {
        let Some(vault) = &mut self.vault else {
            self.emit
                .failed("Şifreleme anahtarları bu cihazda açılamadı.");
            return;
        };
        if let Err(e) = vault.set_mode(chat, on) {
            eprintln!("Turna: {e}");
            self.emit.failed("Şifreleme ayarı kaydedilemedi.");
        }
        self.emit.emit(Update::Secure(chat.into(), on));
    }
    fn show_keys(&self) {
        let (Some(vault), Some(jid)) = (&self.vault, address(&self.panel)) else {
            return;
        };
        let mut people = match self.rooms.get(&jid) {
            Some(room) => {
                let mut list = room.people.iter().cloned().collect::<Vec<_>>();
                list.sort();
                list
            }
            None => vec![self.panel.clone()],
        };
        let me = self.me.to_string();
        people.retain(|p| *p != me);
        people.push(me.clone());
        let mut rows = vec![];
        for who in people {
            for key in vault.known(&who) {
                let current = self.devices.get(&who);
                if current.is_some_and(|d| !d.ids.contains(&key.device)) {
                    continue;
                }
                rows.push(Print {
                    who: if who == me {
                        tr("Diğer cihazın").into()
                    } else {
                        self.title(&who)
                    },
                    print: key.print,
                    trust: key.trust,
                    trusted: key.trusted,
                });
            }
        }
        self.emit
            .emit(Update::Keys(self.panel.clone(), vault.print(), rows));
    }
    async fn ask_devices(&mut self, jid: &str) {
        let Some(to) = address(jid) else { return };
        if self.asking.insert(format!("d:{jid}")) {
            let items = pubsub::PubSub::Items(pubsub::Items::new(DEVICES));
            self.ask(
                Some(to.into()),
                IqRequest::Get(items.into()),
                Ask::Devices(jid.into()),
            )
            .await;
        }
    }
    async fn ask_bundle(&mut self, jid: &str, device: u32, heal: bool) {
        let Some(to) = address(jid) else { return };
        if self.asking.insert(format!("b:{jid}/{device}")) {
            let node = format!("{BUNDLES}{device}");
            let items = pubsub::PubSub::Items(pubsub::Items::new(&node));
            self.ask(
                Some(to.into()),
                IqRequest::Get(items.into()),
                Ask::Bundle(jid.into(), device, heal),
            )
            .await;
        }
    }
    /// Grubun üyelerini çevrimdışı olanlarla birlikte öğrenir.
    async fn gather(&mut self, room: &BareJid) {
        let roles = ["owner", "admin", "member"];
        match self.rooms.get_mut(room) {
            Some(state) if state.gathering == 0 => {
                state.gathering = roles.len() as u8;
                state.found.clear();
            }
            _ => return,
        }
        for role in roles {
            let item =
                Element::builder("item", ADMIN).attr("affiliation".try_into().unwrap(), role);
            let query = Element::builder("query", ADMIN).append(item).build();
            self.ask(
                Some(room.clone().into()),
                IqRequest::Get(query),
                Ask::People(room.clone()),
            )
            .await;
        }
    }
    async fn set_devices(&mut self, jid: String, ids: Option<Vec<u32>>) {
        self.asking.remove(&format!("d:{jid}"));
        let failed = ids.is_none();
        let mut ids = ids.unwrap_or_default();
        ids.sort();
        ids.dedup();
        ids.truncate(40);
        self.broken.retain(|(who, _)| *who != jid);
        let Some(vault) = &self.vault else { return };
        if jid == self.me.to_string() {
            let (mine, retired) = (vault.device(), vault.retired);
            let listed = ids.contains(&mine);
            ids.retain(|id| Some(*id) != retired && *id != mine);
            ids.push(mine);
            if !failed && !listed && self.listed < 5 {
                self.listed += 1;
                self.publish_devices(&ids).await;
            }
        } else if !ids.is_empty()
            && vault.mode(&jid).is_none()
            && address(&jid).is_some_and(|j| !self.rooms.contains_key(&j))
        {
            self.set_mode(&jid, true);
        }
        let at = Instant::now();
        self.devices.insert(jid, Devices { ids, at, failed });
        self.show_keys();
    }
    async fn publish_devices(&mut self, ids: &[u32]) {
        let devices = ids.iter().map(|id| xml::Device { id: *id }).collect();
        let list = xml::DeviceList { devices };
        self.publish_open(DEVICES.into(), list.into()).await;
    }
    async fn publish_bundle(&mut self) {
        let Some(vault) = &mut self.vault else { return };
        if !vault.stale {
            return;
        }
        if let Ok(bundle) = vault.bundle() {
            vault.stale = false;
            let node = format!("{BUNDLES}{}", vault.device());
            self.publish_open(node, bundle.into()).await;
        }
    }
    /// Şifreleme anahtarlarını herkesin okuyabildiği bir kayda yazar.
    async fn publish_open(&mut self, node: String, payload: Element) {
        let request = publish(&node, "current".into(), payload.clone(), Some("open"));
        self.ask(None, request, Ask::Public(node, payload, false))
            .await;
    }
    /// Oturumu karşı cihaza bildiren içeriksiz ileti.
    async fn hello(&mut self, jid: &str, device: u32) {
        let Some(vault) = &mut self.vault else { return };
        if let Ok((message, 1)) = vault.encrypt(None, &[(jid.into(), device)]) {
            let mut msg = Message::chat(address(jid).map(Jid::from));
            msg.id = Some(Id(random()));
            msg.payloads.push(message.into());
            msg.payloads.push(Element::bare("store", HINTS));
            self.send(msg).await;
        }
    }
    /// Bekletilen şifreli mesajları zaman sırasıyla çözer.
    async fn flush(&mut self) {
        let mut held = std::mem::take(&mut self.held);
        held.sort_by_key(|h| h.arrival.at);
        for message in held {
            self.unlock(message).await;
        }
        self.publish_bundle().await;
    }
    async fn unlock(&mut self, held: Held) {
        let Held {
            mut arrival,
            message,
            from,
        } = held;
        arrival.secure = true;
        let device = message.header.sid;
        let show = message.payload.is_some();
        let Some(vault) = &mut self.vault else {
            arrival.text = "Şifreli mesaj. Bu cihazda açılamıyor.".into();
            arrival.locked = true;
            (arrival.replace, arrival.reply) = (None, None);
            if show {
                self.deliver(arrival);
            }
            return;
        };
        // Gruptan ayrılan birinin eski mesajında adres bilinmeyebilir.
        let from = from.or_else(|| {
            let mut owners = self.devices.iter().filter(|(_, d)| d.ids.contains(&device));
            let owner = owners.next()?.0.clone();
            owners.next().is_none().then_some(owner)
        });
        // Listede olmayan cihaz yenidir, sonraki gönderimde liste yeniden alınır.
        if let Some(jid) = &from
            && *jid != self.me.to_string()
            && self
                .devices
                .get(jid)
                .is_some_and(|d| !d.ids.contains(&device))
        {
            self.devices.remove(jid);
        }
        let mut greet = false;
        let mut heal = false;
        let text = if let Some(text) = vault.remembered(&message) {
            Ok(text)
        } else if device == vault.device() {
            Err("Bu mesajı bu cihazdan gönderdin ama metni saklanmamış.")
        } else {
            match (vault.addressed(&message), &from) {
                (None, _) => Err("Bu mesaj bu cihaz için şifrelenmemiş."),
                (_, None) => Err("Şifreli mesajın göndereni bilinmiyor."),
                (_, Some(jid)) if vault.denies(jid, device) => {
                    Err("Engellediğin bir cihazdan mesaj geldi.")
                }
                (Some(first), Some(jid)) => match vault.decrypt(jid, &message) {
                    Ok(opened) => {
                        greet = first;
                        match opened {
                            Opened::Text(text) => Ok(text),
                            Opened::Empty => Ok(String::new()),
                        }
                    }
                    Err(e) => {
                        eprintln!("Turna: şifreli mesaj çözülemedi: {e}");
                        heal = arrival.fresh;
                        Err("Bu mesaj çözülemedi.")
                    }
                },
            }
        };
        let opened = text.is_ok();
        let unset = vault.mode(&arrival.chat).is_none();
        arrival.locked = !opened;
        arrival.text = text.unwrap_or_else(Into::into);
        if !opened && arrival.replace.is_some() && !arrival.fresh {
            // Girişten önceki düzenleme. Düzelttiği mesaj da okunamıyor, ayrı satır olmasın.
            let at = arrival.at.timestamp_millis();
            return self.passed_by(&arrival, at);
        }
        if !opened {
            // Hata yazısı ne bir mesajın yerine geçer ne de alıntı taşır.
            (arrival.replace, arrival.reply) = (None, None);
        }
        if show {
            if opened && unset {
                let chat = arrival.chat.clone();
                self.set_mode(&chat, true);
            }
            self.deliver(arrival);
        }
        if let Some(jid) = from
            && (greet || heal)
            && self.greeted.insert((jid.clone(), device))
        {
            if heal {
                self.ask_bundle(&jid, device, true).await;
            } else {
                self.hello(&jid, device).await;
            }
        }
        if self.ready {
            self.publish_bundle().await;
        }
    }
    /// Çıkışta bu cihazı hesabın şifreleme listesinden kaldırır.
    async fn forget(&mut self, up: bool) {
        self.store = None;
        let Some(vault) = self.vault.take() else {
            return;
        };
        vault.destroy();
        if !up {
            return;
        }
        let mine = vault.device();
        let mut tokens = vec![];
        if let Some(own) = self.devices.get(&self.me.to_string())
            && !own.failed
        {
            let ids = own.ids.iter().filter(|id| **id != mine);
            let devices = ids.map(|id| xml::Device { id: *id }).collect();
            let list = xml::DeviceList { devices }.into();
            let request = publish(DEVICES, "current".into(), list, Some("open"));
            tokens.push(self.client.send_iq(None, request).await);
        }
        let node = format!("{BUNDLES}{mine}");
        let delete =
            Element::builder("delete", ns::PUBSUB_OWNER).attr("node".try_into().unwrap(), node);
        let delete = Element::builder("pubsub", ns::PUBSUB_OWNER).append(delete);
        let request = IqRequest::Set(delete.build());
        tokens.push(self.client.send_iq(None, request).await);
        let _ = timeout(Duration::from_secs(5), futures::future::join_all(tokens)).await;
    }
    async fn join(&mut self, room: BareJid, nick: Option<String>, asked: bool) {
        let id = room.to_string();
        if self.rooms.get(&room).is_some_and(|r| r.joined) {
            self.emit.emit(Update::Joined(id, true, asked));
            return;
        }
        let own = self.me.node().map(|n| n.to_string()).unwrap_or_default();
        self.rooms.insert(
            room.clone(),
            Room {
                nick: nick.unwrap_or(own),
                joined: false,
                asked,
                saved: !asked,
                kept: !asked,
                synced: false,
                members: HashSet::new(),
                own: HashSet::new(),
                jids: HashMap::new(),
                people: HashSet::new(),
                people_at: None,
                found: HashSet::new(),
                gathering: 0,
                private: None,
                setup: None,
                posts: HashMap::new(),
                crew: HashMap::new(),
                watched: false,
            },
        );
        if !asked {
            self.emit.emit(Update::Group(id, None, None));
        }
        self.enter(&room).await;
        let inner = self.inner.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let _ = inner.send(Inner::JoinCheck(room));
        });
    }
    async fn enter(&mut self, room: &BareJid) {
        let Some(state) = self.rooms.get_mut(room) else {
            return;
        };
        state.members.clear();
        state.posts.clear();
        let Ok(to) = room.with_resource_str(&state.nick) else {
            return;
        };
        let muc = Muc::new().with_history(History::new().with_maxstanzas(50));
        self.send(Presence::available().with_to(to).with_payload(muc))
            .await;
    }
    async fn result(&mut self, result: Inner) {
        match result {
            Inner::JoinCheck(room) => {
                if self.rooms.get(&room).is_some_and(|r| !r.joined && r.asked) {
                    self.rooms.remove(&room);
                    self.emit
                        .failed(say!("{} yanıt vermedi. Grup adresini kontrol et.", room));
                }
            }
            Inner::Ready(_, None, _) => {
                self.emit.emit(Update::Sent);
                self.emit
                    .failed("Bu görsel açılamadı. JPEG, PNG veya WebP dene.");
            }
            Inner::Ready(to, Some((mut data, media)), secure) => {
                let Some((service, max)) = self.upload.clone() else {
                    self.emit.emit(Update::Sent);
                    return;
                };
                let mut secret = None;
                let copy = match &media {
                    Media::File(_) => vec![],
                    _ => data.clone(),
                };
                if secure {
                    let Ok((sealed, key)) = omemo::seal_file(&data) else {
                        self.emit.emit(Update::Sent);
                        self.emit
                            .failed(say!("{} şifrelenemedi, gönderilmedi.", media.name()));
                        return;
                    };
                    (data, secret) = (sealed, Some(key));
                }
                if data.len() as u64 > max {
                    self.emit.emit(Update::Sent);
                    self.emit
                        .failed(say!("{} sunucunun boyut sınırını aşıyor.", media.name()));
                    return;
                }
                let request = SlotRequest {
                    // Özgün dosya adı kişisel bilgi taşıyabilir.
                    filename: match &media {
                        Media::Photo(_) => "turna.jpg".into(),
                        Media::Voice(_) => "turna.m4a".into(),
                        Media::File(name) => photo::upload_name(name, secure),
                    },
                    size: data.len() as u64,
                    content_type: Some(media.mime(secure).into()),
                };
                self.ask(
                    Some(service),
                    IqRequest::Get(request.into()),
                    Ask::Slot(Job {
                        to,
                        data,
                        media,
                        secret,
                        copy,
                    }),
                )
                .await;
            }
            Inner::Uploaded(to, media, url, secure) => match url {
                Some(url) => {
                    match media {
                        Media::Photo(pixels) => {
                            self.emit.emit(Update::Photo(url.clone(), Some(pixels)))
                        }
                        Media::Voice(sound) => {
                            self.emit.emit(Update::Voice(url.clone(), Some(sound)))
                        }
                        Media::File(_) => {}
                    }
                    self.emit.emit(Update::Sent);
                    self.outbox.push_back(Out {
                        to,
                        text: url,
                        file: None,
                        link: Some(secure),
                        about: None,
                    });
                    self.pump().await;
                }
                None => {
                    self.emit.emit(Update::Sent);
                    self.emit
                        .failed(say!("{} yüklenemedi. Tekrar dene.", media.name()));
                }
            },
            Inner::Late => {
                for (chat, (count, text, group)) in std::mem::take(&mut self.late) {
                    let text = if count > 1 {
                        say!("{} yeni mesaj · {}", count, text)
                    } else {
                        text
                    };
                    shared::notify(&chat, &self.title(&chat), &text, group);
                }
            }
            Inner::Media(sid, said) => self.media(sid, said).await,
            Inner::CallCheck(sid, why) => self.call_check(sid, why).await,
            Inner::Portrait(Some(data)) => self.publish_face(data, false, false).await,
            Inner::Portrait(None) => self
                .emit
                .failed("Bu görsel açılamadı. JPEG, PNG veya WebP dene."),
            Inner::Restored(plain) => self.restored(plain).await,
            Inner::Packed(since, data) => self.spare_packed(since, data).await,
            Inner::Spared(since, url) => self.spare_sent(since, url).await,
            Inner::SpareOpened(result) => self.spare_opened(result).await,
            Inner::Reply(ask, payload) => self.reply(ask, payload).await,
        }
    }
    async fn reply(&mut self, ask: Ask, payload: Option<Element>) {
        let failed = payload.is_none();
        match ask {
            Ask::Roster => {
                let Some(Ok(roster)) = payload.map(Roster::try_from) else {
                    return;
                };
                self.whole_roster(roster);
                self.ask_faces().await;
            }
            Ask::Blocks => self.blocklist(payload),
            Ask::Block(chat, on) => {
                if failed {
                    self.emit.failed("Sunucu isteği kabul etmedi. Tekrar dene.");
                } else {
                    self.mark_blocked(&chat, on);
                }
            }
            Ask::Face(chat) => self.face_answer(chat, payload).await,
            Ask::FaceData(chat, id) => self.face_data(chat, id, payload),
            Ask::Portrait(data, info, last) => self.face_published(data, info, last, failed).await,
            Ask::Tools => self.tools(payload),
            Ask::Run(task) => self.ran(task, payload),
            Ask::Relays(sid) => self.relays(sid, payload),
            Ask::Jingle(sid) => self.jingle_answer(sid, failed).await,
            Ask::Places(query, more) => self.places(query, more, payload),
            Ask::Near(query) => self.near(query, payload),
            Ask::Crew(room, rank) => self.crew_answer(room, rank, payload),
            Ask::Rank(room, who, rank) => self.ranked(room, who, rank, failed).await,
            Ask::Form(room, name) => self.form(room, name, payload).await,
            Ask::Renamed(room, name) => self.renamed(room, name, failed).await,
            Ask::Person(chat) => {
                if failed {
                    self.emit
                        .failed(say!("{} kaydedilemedi. Tekrar dene.", chat));
                }
            }
            Ask::Bookmarks => {
                let Some(Ok(pubsub::PubSub::Items(items))) = payload.map(pubsub::PubSub::try_from)
                else {
                    return;
                };
                let mut kept = HashSet::new();
                for item in items.items {
                    if let Some((room, mark)) = bookmark(item)
                        && mark.autojoin
                    {
                        kept.insert(room.clone());
                        self.bookmarked(room, mark).await;
                    }
                }
                let gone = self
                    .rooms
                    .iter()
                    .filter(|(room, state)| state.kept && !kept.contains(*room))
                    .map(|(room, _)| room.clone())
                    .collect::<Vec<_>>();
                for room in gone {
                    self.dropped(room).await;
                }
                // Turna kapalıyken ayrılınan gruplar.
                let gone = self.metas.iter().filter(|(chat, meta)| {
                    let room = address(chat);
                    meta.group && meta.kept && room.is_some_and(|r| !kept.contains(&r))
                });
                for chat in gone.map(|(c, _)| c.clone()).collect::<Vec<_>>() {
                    self.forget_chat(&chat);
                    self.emit.emit(Update::Left(chat));
                }
            }
            Ask::Marks => {
                if let Some(Ok(pubsub::PubSub::Items(items))) =
                    payload.map(pubsub::PubSub::try_from)
                {
                    for item in items.items {
                        self.marked(item);
                    }
                }
                self.sync().await;
            }
            Ask::History(room, page) => {
                // Yanıt ayrı kanaldan gelir ve sayfanın son mesajlarını geçebilir.
                let fin = payload.clone().and_then(|p| mam::Fin::try_from(p).ok());
                match fin.and_then(|f| f.set.last) {
                    Some(last) if !self.passed.contains(&last) => {
                        self.pages.push((last, Ask::History(room, page), payload));
                    }
                    _ => self.page(room, page, payload).await,
                }
            }
            Ask::Ignore => {}
            Ask::Spare => self.spare_found(payload),
            Ask::SpareSlot(since, data) => self.spare_slot(since, data, payload),
            Ask::Spared(since) => self.spare_done(since, !failed),
            Ask::Services => {
                let Some(Ok(items)) = payload.map(DiscoItemsResult::try_from) else {
                    return;
                };
                for item in items.items.into_iter().take(20) {
                    self.info(item.jid.clone(), Ask::Service(item.jid)).await;
                }
            }
            Ask::Service(jid) => {
                let Some(Ok(info)) = payload.map(DiscoInfoResult::try_from) else {
                    return;
                };
                if info.features.contains(ns::HTTP_UPLOAD) {
                    let max = info
                        .extensions
                        .iter()
                        .flat_map(|form| &form.fields)
                        .find(|f| f.var.as_deref() == Some("max-file-size"))
                        .and_then(|f| f.values.first()?.parse().ok())
                        .unwrap_or(u64::MAX);
                    self.upload = Some((jid.clone(), max));
                }
                if info.features.contains(ns::MUC)
                    && info.identities.iter().any(|i| i.category == "conference")
                {
                    self.conference = Some(jid.to_string());
                }
            }
            Ask::Room(room) => {
                let mut private = false;
                let mut open = None;
                if let Some(Ok(info)) = payload.map(DiscoInfoResult::try_from) {
                    let has = |f: &str| info.features.contains(f);
                    private = has("muc_nonanonymous") && has("muc_membersonly");
                    open = Some(!has("muc_membersonly"));
                    let name = info.identities.into_iter().find_map(|i| i.name);
                    self.name(&room, name);
                }
                if let Some(state) = self.rooms.get_mut(&room) {
                    state.private = Some(private);
                }
                if let Some(open) = open {
                    self.meta(&room.to_string()).open = open;
                }
                self.pump().await;
            }
            Ask::Slot(job) => {
                let slot = payload.and_then(|p| SlotResult::try_from(p).ok());
                let (inner, shelf) = (self.inner.clone(), self.shelf.clone());
                tokio::task::spawn_blocking(move || {
                    let url = slot.and_then(|slot| {
                        photo::upload(&slot, &job.data, job.media.mime(job.secret.is_some()))
                            .ok()?;
                        Some(match &job.secret {
                            Some(secret) => photo::sealed_link(&slot.get.url, secret),
                            None => slot.get.url,
                        })
                    });
                    let secure = job.secret.is_some();
                    if let (Some(url), Some(shelf)) = (&url, shelf)
                        && !job.copy.is_empty()
                    {
                        shelf.put(url, &job.copy);
                    }
                    let _ = inner.send(Inner::Uploaded(job.to, job.media, url, secure));
                });
            }
            Ask::Configure(room) => {
                if failed {
                    self.emit.failed(say!(
                        "{} gizli grup olarak ayarlanamadı. Sunucunun kurallarını kontrol et.",
                        room
                    ));
                }
                let setup = self.rooms.get_mut(&room).and_then(|r| r.setup.take());
                self.info(room.clone().into(), Ask::Room(room.clone()))
                    .await;
                // Ayarlanamayan grup herkese açık olabilir, kimse çağrılmaz.
                if let Some(setup) = setup.filter(|_| !failed) {
                    if self.vault.is_some() {
                        self.set_mode(&room.to_string(), setup.secure);
                    }
                    for guest in &setup.guests {
                        self.invite(&room, guest).await;
                    }
                }
            }
            Ask::Devices(jid) => {
                let ids = payload.map(|p| {
                    let Ok(pubsub::PubSub::Items(items)) = pubsub::PubSub::try_from(p) else {
                        return vec![];
                    };
                    device_ids(items.items.into_iter().next().and_then(|i| i.payload))
                });
                self.set_devices(jid, ids).await;
                self.pump().await;
            }
            Ask::Bundle(jid, device, heal) => {
                self.asking.remove(&format!("b:{jid}/{device}"));
                let bundle = payload.and_then(|p| match pubsub::PubSub::try_from(p) {
                    Ok(pubsub::PubSub::Items(items)) => {
                        let item = items.items.into_iter().next()?;
                        xml::Bundle::try_from(item.payload?).ok()
                    }
                    _ => None,
                });
                let Some(vault) = &mut self.vault else { return };
                let started = bundle
                    .ok_or_else(|| "paket yok".into())
                    .and_then(|b| vault.start(&jid, device, b));
                match started {
                    Ok(()) if heal => self.hello(&jid, device).await,
                    Ok(()) => {}
                    Err(e) => {
                        eprintln!("Turna: cihaz {device} ile oturum kurulamadı: {e}");
                        self.broken.insert((jid, device));
                    }
                }
                self.show_keys();
                self.pump().await;
            }
            Ask::People(room) => {
                let Some(state) = self.rooms.get_mut(&room) else {
                    return;
                };
                for item in payload.iter().flat_map(Element::children) {
                    if let Some(jid) = item.attr("jid").and_then(address) {
                        state.found.insert(jid.to_string());
                    }
                }
                state.gathering = state.gathering.saturating_sub(1);
                if state.gathering == 0 {
                    state.people = std::mem::take(&mut state.found);
                    state.people_at = Some(Instant::now());
                    self.show_keys();
                    self.pump().await;
                }
            }
            Ask::Public(node, payload, last) => {
                if !failed {
                    return;
                }
                if last {
                    self.emit.failed(
                        "Sunucun şifreleme anahtarını yayımlamadı. Sana şifreli mesaj gelmeyebilir.",
                    );
                    return;
                }
                // Kayıt başka bir ayarla duruyor olabilir. Önce erişimi aç.
                let form = DataForm::new(
                    DataFormType::Submit,
                    "http://jabber.org/protocol/pubsub#node_config",
                    vec![Field::text_single("pubsub#access_model", "open")],
                );
                let configure = Element::builder("configure", ns::PUBSUB_OWNER)
                    .attr("node".try_into().unwrap(), node.as_str())
                    .append(Element::from(form));
                let configure = Element::builder("pubsub", ns::PUBSUB_OWNER).append(configure);
                self.ask(None, IqRequest::Set(configure.build()), Ask::Ignore)
                    .await;
                let request = publish(&node, "current".into(), payload.clone(), None);
                self.ask(None, request, Ask::Public(node, payload, true))
                    .await;
            }
            Ask::Save(room) => {
                if !failed {
                    if let Some(state) = self.rooms.get_mut(&room) {
                        state.kept = true;
                        self.meta(&room.to_string()).kept = true;
                    }
                } else {
                    self.emit.failed(
                        "Sunucun grubu kaydetmedi. Uygulamayı yeniden açınca tekrar katılman gerekir.",
                    );
                }
            }
        }
    }
    async fn bookmarked(&mut self, room: BareJid, mark: Conference) {
        // Yer imindeki ad eski kalmış olabilir, grubun kendisinden öğrenilen önce gelir.
        if self
            .names
            .get(&room.to_string())
            .is_none_or(String::is_empty)
        {
            self.name(&room, mark.name);
        }
        let meta = self.meta(&room.to_string());
        (meta.group, meta.kept) = (true, true);
        match self.rooms.get_mut(&room) {
            Some(state) => state.kept = true,
            None => {
                self.join(room, mark.nick.map(|n| n.to_string()), false)
                    .await
            }
        }
    }
    /// Başka bir cihaz sohbeti okudu veya ilk okunma bilgisi geldi.
    fn marked(&mut self, item: pubsub::Item) {
        let (Some(chat), Some(payload)) = (item.id, item.payload) else {
            return;
        };
        let Ok(mark) = Displayed::try_from(payload) else {
            return;
        };
        let (chat, id) = (chat.0, mark.stanza_id.id);
        self.marks.insert(chat.clone(), id.clone());
        self.recall(&chat, &id);
        let Some(seen) = self.seen.get(&chat) else {
            return;
        };
        if let Some(at) = seen.iter().find(|s| s.archive == id).map(|s| s.at) {
            if seen.iter().all(|s| s.at <= at) {
                shared::clear(&chat);
                self.late.remove(&chat);
            }
            self.note_read(&chat, at);
            self.emit.emit(Update::Read(chat, at));
        }
    }
    /// Hesabın diğer cihazlarında değişen okunma ve grup bilgisi.
    async fn event(&mut self, event: feed::Event) {
        let feed::event::Payload::Items {
            node,
            published,
            retracted,
        } = event.payload
        else {
            return;
        };
        if node.0 == ns::MDS {
            for item in published {
                self.marked(pubsub::Item {
                    id: item.id,
                    publisher: None,
                    payload: item.payload,
                });
            }
        } else if node.0 == DEVICES {
            let list = published.into_iter().next().and_then(|i| i.payload);
            self.set_devices(self.me.to_string(), Some(device_ids(list)))
                .await;
        } else if node.0 == ns::AVATAR_METADATA {
            let item = published.into_iter().next().and_then(|i| i.payload);
            self.face_news(self.me.to_string(), item).await;
        } else if node.0 == ns::BOOKMARKS2 {
            for item in published {
                let item = pubsub::Item {
                    id: item.id,
                    publisher: None,
                    payload: item.payload,
                };
                let Some((room, mark)) = bookmark(item) else {
                    continue;
                };
                if mark.autojoin {
                    self.bookmarked(room, mark).await;
                } else {
                    self.dropped(room).await;
                }
            }
            for id in retracted {
                if let Some(room) = address(&id.0) {
                    self.dropped(room).await;
                }
            }
        }
    }
    /// Mesajı bir kez gösterir, okunma durumunu ve bildirimini belirler.
    async fn erase(&mut self, chat: String, uid: i32, everyone: bool) {
        let Some(to) = address(&chat) else { return };
        let group = self.rooms.contains_key(&to);
        let seen = self.seen.entry(chat.clone()).or_default();
        let Some(at) = seen.iter().position(|s| s.uid == uid) else {
            self.emit.failed("Bu mesaj artık silinemiyor.");
            return;
        };
        let target = &mut seen[at];
        if !everyone {
            let token = format!("{chat}/{}", target.id);
            let secrets = std::mem::take(&mut target.secrets);
            let link = std::mem::take(&mut target.link);
            // Sonradan gelen düzenlemesi de saklanmasın.
            (target.gone, target.hidden) = (true, true);
            self.unshelve(&link);
            self.dirty.remove(&(chat.clone(), uid));
            let saved = self.vault.as_mut().map(|v| {
                v.forget(&secrets)?;
                if let Some(store) = &self.store {
                    store.erase(uid)?;
                }
                v.hide(token)
            });
            if !matches!(saved, Some(Ok(()))) {
                self.emit
                    .failed("Silme kaydedilemedi. Mesaj yeniden açılışta geri gelebilir.");
            }
            self.spare_changed();
            self.emit.emit(Update::Erased(chat, uid, false));
            return;
        }
        let id = if group {
            target.archive.clone()
        } else {
            target.stanza.clone()
        };
        if !target.own || target.gone || id.is_empty() {
            self.emit
                .failed("Bu mesaj herkesten silinemiyor. Yalnız kendinden silebilirsin.");
            return;
        }
        let gone = Gone {
            own: true,
            sender: target.sender.clone(),
            who: target.who.clone(),
            id: id.clone(),
            group,
        };
        let mut msg = if group {
            Message::groupchat(Some(to.into()))
        } else {
            Message::chat(Some(to.into()))
        };
        msg.id = Some(Id(random()));
        msg.bodies.insert(
            Lang::default(),
            tr("Bir mesaj silindi, ama uygulaman silmeyi desteklemiyor.").into(),
        );
        let element = |name: &str, ns: &str, key: &str, value: &str| {
            Element::builder(name, ns)
                .attr(key.try_into().unwrap(), value)
                .build()
        };
        msg.payloads.push(element("retract", RETRACT, "id", &id));
        msg.payloads
            .push(element("fallback", "urn:xmpp:fallback:0", "for", RETRACT));
        msg.payloads.push(Element::bare("store", HINTS));
        let sent = self.send(msg).await;
        self.retracted(chat, gone);
        self.emit.emit(Update::Notice(
            if sent {
                "Silme isteği gönderildi. Desteklemeyen uygulamalarda mesaj görünmeyi sürdürür."
            } else {
                "Bağlantı zayıf. Silme isteği, bağlantı geri gelince gönderilecek."
            }
            .into(),
        ));
    }
    fn retracted(&mut self, chat: String, gone: Gone) {
        self.recall(&chat, &gone.id);
        let mut seen = self.seen.get_mut(&chat).into_iter().flatten();
        let target = seen.find(|s| {
            let id = if gone.group { &s.archive } else { &s.stanza };
            gone.hits(s.own, &s.sender, &s.who, id)
        });
        let Some(target) = target else {
            // Arşiv sondan başa gelir, silinen mesaj sonra çıkabilir.
            self.gone.entry(chat).or_default().push(gone);
            return;
        };
        if std::mem::replace(&mut target.gone, true) {
            return;
        }
        let (uid, secrets) = (target.uid, std::mem::take(&mut target.secrets));
        let link = std::mem::take(&mut target.link);
        target.empty();
        self.touch(&chat, uid);
        self.unshelve(&link);
        self.wipe_texts(&secrets);
        if !gone.own {
            // Bildirimde silinen metin kalmasın.
            if let Some(late) = self.late.get_mut(&chat) {
                late.1 = tr("Bir mesaj silindi").into();
            }
            shared::clear(&chat);
        }
        self.emit.emit(Update::Erased(chat, uid, true));
    }
    fn unshelve(&self, link: &str) {
        if let Some(shelf) = self.shelf.as_ref().filter(|_| !link.is_empty()) {
            shelf.remove(link);
        }
    }
    fn wipe_texts(&mut self, secrets: &[String]) {
        if let Some(vault) = &mut self.vault
            && let Err(e) = vault.forget(secrets)
        {
            eprintln!("Turna: silinen metin kasadan çıkarılamadı: {e}");
        }
    }
    fn deliver(&mut self, mut a: Arrival) {
        let at = a.at.timestamp_millis();
        if self.skips(&a, at) {
            self.passed_by(&a, at);
            self.trash.push(a.secret);
            return;
        }
        // Silinen şifreli mesajın kasadaki metni boştur.
        let blank = a.secure && a.text.is_empty();
        let quote = self.quote(&mut a);
        let edited = a.replace.is_some();
        if let Some(id) = a.replace.take() {
            if blank {
                return;
            }
            self.passed_by(&a, at);
            let change = Change {
                own: a.own,
                sender: a.sender.clone(),
                who: a.who.clone(),
                id,
                group: self.is_group(&a.chat),
                live: !a.old || a.fresh,
                at,
                act: Act::Edit {
                    text: a.text.clone(),
                    file: a.file,
                    secure: a.secure,
                    secret: a.secret.clone(),
                },
            };
            match self.change(&a.chat, change) {
                None => return,
                Some(change) if !change.live => return self.defer(&a.chat, change),
                // Hedefi bilinmeyen yeni düzenleme kaybolmasın, mesaj olarak görünür.
                Some(_) => {}
            }
        }
        let chat = a.chat.clone();
        let link = photo::link(&a.text, a.file).unwrap_or_default();
        let key = format!("{}{}/{}", if a.own { "+" } else { "" }, a.sender, a.id);
        let group = self.is_group(&a.chat);
        let token = format!("{}/{key}", a.chat);
        let hidden = self.vault.as_ref().is_some_and(|v| v.hides(&token));
        let target = if group { &a.archive } else { &a.id };
        let gone = self.gone.get(&a.chat).into_iter().flatten();
        let gone = blank
            || gone
                .clone()
                .any(|g| g.hits(a.own, &a.sender, &a.who, target));
        let mark = self.marks.get(&a.chat).cloned();
        let read = !a.archive.is_empty() && mark.as_ref() == Some(&a.archive);
        if self.seen.get(&a.chat).is_some_and(|s| s.len() > 3000) {
            // Bellekten çıkacak mesaj önce diske yazılır.
            self.commit();
            self.seen.get_mut(&a.chat).unwrap().pop_front();
        }
        let seen = self.seen.entry(a.chat.clone()).or_default();
        let twin = seen.iter_mut().find(|s| {
            let both = !s.archive.is_empty() && !a.archive.is_empty();
            if both {
                s.archive == a.archive
            } else {
                (a.old || s.old) && s.id == key && (s.gone || s.text == a.text)
            }
        });
        let known = twin.is_some();
        let at = match twin {
            Some(twin) => {
                let learns = (twin.archive.is_empty() && !a.archive.is_empty())
                    || (twin.who.is_none() && a.who.is_some());
                if twin.archive.is_empty() {
                    twin.archive = a.archive.clone();
                }
                if twin.who.is_none() {
                    twin.who = a.who.clone();
                }
                if learns {
                    self.dirty.insert((chat.clone(), twin.uid));
                }
                twin.at
            }
            None => {
                self.uid += 1;
                seen.push_back(Seen {
                    uid: self.uid,
                    gone: gone || hidden,
                    own: a.own,
                    sender: a.sender.clone(),
                    who: a.who.clone(),
                    stanza: a.id.clone(),
                    secrets: if gone || a.secret.is_empty() {
                        vec![]
                    } else {
                        vec![a.secret.clone()]
                    },
                    secure: a.secure,
                    archive: a.archive.clone(),
                    id: key,
                    text: a.text.clone(),
                    at,
                    old: a.old,
                    body: a.text.clone(),
                    link: link.clone(),
                    quote,
                    unread: !a.own && !gone && (a.fresh || mark.is_some()),
                    locked: a.locked,
                    patched: edited,
                    hidden,
                    edited: i64::MIN,
                    reactions: vec![],
                    tick: 0,
                    markable: a.markable,
                    call: a.call,
                });
                if gone {
                    seen.back_mut().unwrap().empty();
                }
                self.dirty.insert((chat.clone(), self.uid));
                at
            }
        };
        if !known && gone {
            self.trash.push(a.secret.clone());
        }
        self.passed_by(&a, at);
        if !known && !hidden {
            let text = about::shown(&a.text, &link);
            if a.fresh && !a.own && !read && !gone && self.loud(&a, &text) {
                let group = !a.sender.is_empty();
                let text = if group {
                    format!("{}: {text}", a.sender)
                } else {
                    text
                };
                if a.old {
                    if self.late.is_empty() {
                        let inner = self.inner.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            let _ = inner.send(Inner::Late);
                        });
                    }
                    let late = self.late.entry(a.chat.clone()).or_default();
                    *late = (late.0 + 1, text, group);
                } else {
                    shared::notify(&a.chat, &self.title(&a.chat), &text, group);
                }
            }
            let line = self.seen[&chat].back().unwrap().line(&chat);
            self.reach(&chat, at, line.uid);
            self.emit.emit(Update::Line(line));
        }
        if !known {
            self.settle(&a.chat);
        }
        if read || a.own {
            // Kendi yanıtımızdan öncekiler de okunmuştur.
            self.late.remove(&a.chat);
            self.note_read(&a.chat, at);
        }
        if read {
            self.emit.emit(Update::Read(a.chat, at));
        }
    }
    /// Kopmadan sonra kaçanlar bu kayıttan sonra aranır.
    fn passed_by(&mut self, a: &Arrival, at: i64) {
        if !a.archive.is_empty() {
            let room = self.is_group(&a.chat);
            let archive = if room { a.chat.clone() } else { String::new() };
            let newest = self.newest.entry(archive).or_default();
            if at >= newest.0 {
                *newest = (at, a.archive.clone());
            }
        }
    }
    fn name(&mut self, room: &BareJid, name: Option<String>) {
        if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
            self.names.insert(room.to_string(), name.clone());
            if self
                .metas
                .get(&room.to_string())
                .is_none_or(|m| m.name != name)
            {
                let meta = self.meta(&room.to_string());
                (meta.name, meta.group) = (name.clone(), true);
            }
            self.emit
                .emit(Update::Group(room.to_string(), Some(name), None));
        }
    }
    fn title(&self, id: &str) -> String {
        match self.names.get(id) {
            Some(name) if !name.is_empty() => name.clone(),
            _ => id.split('@').next().unwrap_or_default().into(),
        }
    }
    async fn stanza(&mut self, stanza: Stanza) {
        match stanza {
            Stanza::Message(msg) => self.route(msg).await,
            Stanza::Presence(presence) => self.presence(presence).await,
            Stanza::Iq(Iq::Get {
                id, from, payload, ..
            }) if payload.is("ping", "urn:xmpp:ping") => {
                self.send(Iq::Result {
                    to: from,
                    id,
                    from: None,
                    payload: None,
                })
                .await;
            }
            Stanza::Iq(Iq::Get {
                id, from, payload, ..
            }) if payload.is("query", ns::DISCO_INFO) => {
                let info = DiscoInfoResult {
                    node: payload.attr("node").map(Into::into),
                    ..features()
                };
                self.send(Iq::Result {
                    to: from,
                    id,
                    from: None,
                    payload: Some(info.into()),
                })
                .await;
            }
            Stanza::Iq(Iq::Set {
                id, from, payload, ..
            }) if payload.is("query", ns::ROSTER) => self.pushed(from, id, payload).await,
            Stanza::Iq(Iq::Set {
                id, from, payload, ..
            }) if payload.ns() == ns::BLOCKING => self.blocks_pushed(from, id, payload).await,
            Stanza::Iq(Iq::Set {
                id, from, payload, ..
            }) if payload.is("jingle", jingle::JINGLE) => self.jingled(from, id, payload).await,
            _ => {}
        }
    }
    /// Diğer cihazların kopyalarını ve arşivi yalnız kendi sunucumuzdan kabul eder.
    async fn route(&mut self, msg: Message) {
        let from = msg.from.as_ref().map(Jid::to_bare);
        let mine = from.as_ref().is_none_or(|f| *f == self.me);
        for payload in &msg.payloads {
            if payload.is("result", ns::MAM) {
                let Ok(result) = mam::Result_::try_from(payload.clone()) else {
                    return;
                };
                let id = result.id.clone();
                let inner = result.forwarded.message;
                let group = inner.type_ == MessageType::Groupchat;
                let trusted = if mine {
                    !group
                } else {
                    group && inner.from.as_ref().map(Jid::to_bare) == from
                };
                // Davet ve benzeri eski olaylar yeniden yaşanmaz.
                let plain = !inner.payloads.iter().any(|p| {
                    p.is("x", INVITE)
                        || MucUser::try_from(p.clone()).is_ok_and(|u| u.invite.is_some())
                });
                if trusted && plain && inner.type_ != MessageType::Error {
                    let stored = Stored {
                        archive: result.id,
                        at: result.forwarded.delay.map(|d| local(d.stamp.0)),
                        fresh: result.queryid.is_some_and(|q| q.0 == MISSED),
                    };
                    self.incoming(inner, Some(stored)).await;
                }
                self.passed.insert(id.clone());
                if let Some(at) = self.pages.iter().position(|p| p.0 == id)
                    && let (_, Ask::History(room, page), payload) = self.pages.remove(at)
                {
                    self.page(room, page, payload).await;
                }
                return;
            }
            let copy = if payload.is("received", ns::CARBONS) {
                carbons::Received::try_from(payload.clone())
                    .ok()
                    .map(|c| c.forwarded)
            } else if payload.is("sent", ns::CARBONS) {
                carbons::Sent::try_from(payload.clone())
                    .ok()
                    .map(|c| c.forwarded)
            } else if payload.is("event", ns::PUBSUB_EVENT) {
                let Ok(event) = feed::Event::try_from(payload.clone()) else {
                    return;
                };
                if mine {
                    self.event(event).await;
                } else if let feed::event::Payload::Items {
                    node, published, ..
                } = event.payload
                    && let Some(from) = from
                {
                    let item = published.into_iter().next().and_then(|i| i.payload);
                    if node.0 == DEVICES {
                        self.set_devices(from.to_string(), Some(device_ids(item)))
                            .await;
                    } else if node.0 == ns::AVATAR_METADATA {
                        self.face_news(from.to_string(), item).await;
                    }
                }
                return;
            } else {
                continue;
            };
            if let Some(copy) = copy.filter(|c| {
                mine && !matches!(c.message.type_, MessageType::Groupchat | MessageType::Error)
            }) {
                self.incoming(copy.message, None).await;
            }
            return;
        }
        self.incoming(msg, None).await;
    }
    async fn presence(&mut self, presence: Presence) {
        let Some(from) = presence.from.clone() else {
            return;
        };
        let room = from.to_bare();
        if !self.rooms.contains_key(&room) {
            return self.person_presence(from, presence).await;
        }
        let nick = from
            .resource()
            .map(|r| r.as_str().to_owned())
            .unwrap_or_default();
        let id = room.to_string();
        let Some(state) = self.rooms.get_mut(&room) else {
            return;
        };
        let user = presence
            .payloads
            .iter()
            .find_map(|p| MucUser::try_from(p.clone()).ok())
            .unwrap_or_default();
        let own = user.status.contains(&Status::SelfPresence);
        let me = &self.me;
        let mine = |i: &tokio_xmpp::parsers::muc::user::Item| {
            i.jid.as_ref().is_some_and(|j| j.to_bare() == *me)
        };
        if user.items.iter().any(mine) {
            state.own.insert(nick.clone());
        }
        if let Some(jid) = user.items.iter().find_map(|i| i.jid.as_ref()) {
            let jid = jid.to_bare().to_string();
            // Üyelik değişmiş olabilir, şifrelemeden önce liste yenilenir.
            if presence.type_ != Type::None || !state.people.contains(&jid) {
                state.people_at = None;
            }
            state.jids.insert(nick.clone(), jid);
        }
        if presence.type_ != Type::Error {
            state.post(&nick, &user, presence.type_ == Type::None);
        }
        match presence.type_ {
            Type::Error => {
                let reason = |name: &str| {
                    presence
                        .payloads
                        .iter()
                        .filter(|p| p.name() == "error")
                        .any(|p| p.children().any(|c| c.name() == name))
                };
                if !state.joined && reason("conflict") && state.nick.len() < 60 {
                    state.nick.push('_');
                    self.enter(&room).await;
                    return;
                }
                let expelled = state.kept && reason("registration-required");
                let text = if expelled {
                    "{} grubundan çıkarılmışsın. Yeniden girmek için davet iste."
                } else if reason("registration-required") {
                    "{} yalnızca üyelere açık. Bir üyeden davet iste."
                } else if reason("not-authorized") {
                    "{} parola istiyor. Turna parolalı grupları desteklemiyor."
                } else if reason("forbidden") {
                    "{} seni engellemiş."
                } else {
                    "{} katılma isteğini kabul etmedi."
                };
                self.rooms.remove(&room);
                self.emit.emit(Update::Joined(id.clone(), false, false));
                self.emit.failed(crate::words::fill(text, &[&id]));
                if expelled {
                    self.expelled(&room).await;
                }
            }
            Type::Unavailable
                if own
                    && (user.status.contains(&Status::ServiceShutdown)
                        || user.status.contains(&Status::ServiceErrorKick)) =>
            {
                // Sunucu kapanıyor. Yeni oturumda kendiliğinden katılırız.
                state.joined = false;
                self.emit.emit(Update::Joined(id, false, false));
            }
            Type::Unavailable if own && !user.status.contains(&Status::NewNick) => {
                self.rooms.remove(&room);
                self.emit.emit(Update::Joined(id.clone(), false, false));
                self.emit
                    .failed(say!("{} grubundan çıkarıldın veya grup kapandı.", id));
                let gone = [Status::RemovalFromRoom, Status::Banned];
                if gone.iter().any(|s| user.status.contains(s)) {
                    self.expelled(&room).await;
                }
            }
            Type::Unavailable => {
                state.members.remove(&nick);
                let count = state.members.len();
                self.emit.emit(Update::Group(id, None, Some(count)));
                self.show_crew(&room);
            }
            Type::None => {
                state.members.insert(nick.clone());
                let count = state.members.len();
                if !own {
                    if state.joined {
                        self.emit.emit(Update::Group(id, None, Some(count)));
                        self.show_crew(&room);
                    }
                    return;
                }
                state.nick = nick.clone();
                if self.metas.get(&id).is_none_or(|m| !m.group) {
                    self.fresh.insert(id.clone());
                    self.metas.entry(id.clone()).or_default().group = true;
                }
                let first = !std::mem::replace(&mut state.joined, true);
                let asked = std::mem::take(&mut state.asked);
                let save = !std::mem::replace(&mut state.saved, true);
                self.emit.emit(Update::Group(id.clone(), None, Some(count)));
                if first {
                    self.emit.emit(Update::Joined(id.clone(), true, asked));
                }
                if user.status.contains(&Status::RoomHasBeenCreated) {
                    self.configure(&room).await;
                } else if first {
                    self.info(room.clone().into(), Ask::Room(room.clone()))
                        .await;
                }
                if save {
                    self.save(&room, &nick).await;
                }
                if let Some(last) = self.resume.remove(&id) {
                    self.history(Some(room.clone()), Page::Missed(last, 1000))
                        .await;
                }
                // Kendi yetkimiz değişmiş olabilir.
                self.show_crew(&room);
            }
            _ => {}
        }
    }
    /// Yeni grubu kalıcı, listelenmeyen ve davetle girilen bir oda yapar.
    async fn configure(&mut self, room: &BareJid) {
        let setup = self.rooms.get(room).and_then(|r| r.setup.as_ref());
        let name = setup.map(|s| s.name.clone());
        self.name(room, name.clone());
        let field = |var: &str, value: &str| {
            Field::new(
                &format!("muc#roomconfig_{var}"),
                if value == "1" || value == "0" {
                    FieldType::Boolean
                } else {
                    FieldType::ListSingle
                },
            )
            .with_value(value)
        };
        let mut fields = vec![
            field("persistentroom", "1"),
            field("publicroom", "0"),
            field("membersonly", "1"),
            field("whois", "anyone"),
        ];
        if let Some(name) = name {
            fields.push(Field::text_single("muc#roomconfig_roomname", &name));
        }
        let form = DataForm::new(
            DataFormType::Submit,
            "http://jabber.org/protocol/muc#roomconfig",
            fields,
        );
        let query = Element::builder("query", OWNER)
            .append(Element::from(form))
            .build();
        self.ask(
            Some(room.clone().into()),
            IqRequest::Set(query),
            Ask::Configure(room.clone()),
        )
        .await;
    }
    async fn save(&mut self, room: &BareJid, nick: &str) {
        let mark = Conference {
            autojoin: true,
            name: self
                .rooms
                .get(room)
                .and_then(|r| Some(r.setup.as_ref()?.name.clone()))
                .or_else(|| self.names.get(&room.to_string()).cloned())
                .filter(|n| !n.is_empty()),
            nick: nick.parse::<ResourcePart>().ok(),
            ..Conference::new()
        };
        let ask = Ask::Save(room.clone());
        self.publish(ns::BOOKMARKS2, room.to_string(), mark.into(), ask)
            .await;
    }
    /// Hesabın yalnız kendi cihazlarının okuyabildiği bir kaydını yazar.
    async fn publish(&mut self, node: &str, id: String, payload: Element, ask: Ask) {
        let request = publish(node, id, payload, Some("whitelist"));
        self.ask(None, request, ask).await;
    }
    fn invited(&mut self, room: BareJid, by: Option<Jid>) {
        if self.rooms.contains_key(&room) {
            return;
        }
        let by = by.map(|j| j.to_bare().to_string()).unwrap_or_default();
        // Engellenen kişinin daveti grubun adresinden gelir, sunucu onu süzmez.
        if self.metas.get(&by).is_some_and(|m| m.blocked) {
            return;
        }
        let id = room.to_string();
        shared::notify(
            &id,
            &self.title(&id),
            &say!("{} seni gruba davet etti.", self.title(&by)),
            true,
        );
        self.emit.emit(Update::Invited(id, by));
    }
    async fn incoming(&mut self, msg: Message, stored: Option<Stored>) {
        let Some(from) = msg.from.clone() else { return };
        let group = msg.type_ == MessageType::Groupchat;
        // Başka bir cihazımızdan yazılan mesaj alıcının sohbetine girer.
        let mut own = !group && from.to_bare() == self.me;
        let bare = match &msg.to {
            Some(to) if own => to.to_bare(),
            _ => from.to_bare(),
        };
        let id = bare.to_string();
        let nick = from
            .resource()
            .filter(|_| !own)
            .map(|r| r.as_str().to_owned());
        if msg.type_ == MessageType::Error {
            let about = msg.id.map(|id| id.0).unwrap_or_default();
            if about.starts_with(about::SIDE) || self.unreachable(&bare, &about) {
                return;
            }
            self.emit.failed(say!("{} adresine iletilemedi.", id));
            return;
        }
        if !group && !own && stored.is_none() {
            let mediated = msg
                .payloads
                .iter()
                .find_map(|p| MucUser::try_from(p.clone()).ok()?.invite);
            if let Some(invite) = mediated {
                return self.invited(bare, invite.from);
            }
            let direct = msg
                .payloads
                .iter()
                .find(|p| p.is("x", INVITE))
                .and_then(|p| address(p.attr("jid")?));
            if let Some(room) = direct {
                return self.invited(room, Some(from));
            }
        }
        let delay = msg
            .payloads
            .iter()
            .find_map(|p| Delay::try_from(p.clone()).ok())
            .map(|d| local(d.stamp.0));
        if !group
            && self
                .rung(&msg, &from, &bare, own, stored.as_ref(), delay)
                .await
        {
            return;
        }
        let body = msg.bodies.get("").or_else(|| msg.bodies.values().next());
        let sealed = msg
            .payloads
            .iter()
            .find(|p| p.is("encrypted", ns::LEGACY_OMEMO))
            .and_then(|p| xml::Encrypted::try_from(p.clone()).ok());
        let mut real = (!group).then(|| from.to_bare().to_string());
        let mut sender = String::new();
        let mut fresh = true;
        if group {
            let changed = |p: &Element| {
                MucUser::try_from(p.clone())
                    .is_ok_and(|u| u.status.contains(&Status::ConfigNonPrivacyRelated))
            };
            if stored.is_none() && nick.is_none() && msg.payloads.iter().any(changed) {
                // Grubun adı veya ayarı değişti.
                let ask = Ask::Room(bare.clone());
                return self.info(bare.into(), ask).await;
            }
            let Some(room) = self.rooms.get_mut(&bare) else {
                return;
            };
            if body.is_none() && !msg.subjects.is_empty() && stored.is_none() {
                // Konu iletisi oda geçmişinin sonunu gösterir.
                room.synced = true;
            }
            let Some(nick) = nick else { return };
            own = nick == room.nick || room.own.contains(&nick);
            // Kapalıyken yazılanlar, grubun gönderdiği geçmişten gelse de yenidir.
            let missed = self.catching.get(&id).zip(delay);
            let missed = missed.is_some_and(|(last, at)| at.timestamp_millis() > *last);
            fresh = delay.is_none() || room.synced || missed;
            // Grubun arşivi, mesajla birlikte gerçek adresi de verebilir.
            real = msg
                .payloads
                .iter()
                .filter_map(|p| MucUser::try_from(p.clone()).ok())
                .find_map(|u| Some(u.items.first()?.jid.as_ref()?.to_bare().to_string()))
                .or_else(|| room.jids.get(&nick).cloned());
            sender = nick;
        } else if let Some(nick) = nick.filter(|_| self.rooms.contains_key(&bare)) {
            sender = say!("{} · yalnızca sana", nick);
        }
        let retract = msg.payloads.iter().find(|p| p.is("retract", RETRACT));
        if let Some(target) = retract.and_then(|p| p.attr("id")) {
            let gone = Gone {
                own,
                sender,
                who: real,
                id: target.into(),
                group,
            };
            return self.retracted(id, gone);
        }
        let live = stored.as_ref().map_or(fresh, |s| s.fresh);
        let when = stored.as_ref().and_then(|s| s.at).or(delay);
        let when = when.unwrap_or_else(chrono::Local::now).timestamp_millis();
        let by = Gone {
            own,
            sender: sender.clone(),
            who: real.clone(),
            id: String::new(),
            group,
        };
        if self.noted(&msg, &id, &by, live, when) && body.is_none() {
            return;
        }
        if stored.is_none() && delay.is_none() && !own {
            let on = about::asks(&msg, "composing", ns::CHATSTATES);
            self.emit
                .emit(Update::Typing(id.clone(), sender.clone(), on));
        }
        let text = match body {
            Some(text) => text.clone(),
            None if sealed.is_some() => String::new(),
            None => return,
        };
        let person = !group && sender.is_empty();
        if let Some(Id(receipt)) = &msg.id
            && person
            && !own
            && live
            && about::asks(&msg, "request", ns::RECEIPTS)
        {
            self.received(bare.clone(), receipt).await;
        }
        let oob = msg
            .payloads
            .iter()
            .find_map(|p| Oob::try_from(p.clone()).ok());
        let file = oob.is_some_and(|o| o.url.trim() == text.trim());
        // Arşiv sayfaları sondan başa gelir. Şifreliler sıraya dizilmeden çözülmez.
        let hold = !self.ready || stored.as_ref().is_some_and(|s| !s.fresh);
        let old = stored.is_some() || delay.is_some();
        let mut at = delay;
        let archive = match stored {
            Some(stored) => {
                fresh = stored.fresh;
                at = stored.at.or(at);
                stored.archive
            }
            None => {
                let by = if group { &bare } else { &self.me };
                msg.payloads
                    .iter()
                    .filter_map(|p| StanzaId::try_from(p.clone()).ok())
                    .find(|s| s.by.to_bare() == *by)
                    .map(|s| s.id)
                    .unwrap_or_default()
            }
        };
        let at = at.unwrap_or_else(chrono::Local::now);
        let arrival = Arrival {
            chat: id,
            who: real.clone(),
            secret: sealed.as_ref().map(omemo::message_id).unwrap_or_default(),
            sender,
            text,
            file,
            own,
            secure: false,
            locked: false,
            archive,
            replace: about::replaces(&msg),
            reply: about::replies(&msg),
            markable: person && about::asks(&msg, "markable", about::MARKERS),
            call: false,
            id: msg.id.map_or_else(|| at.timestamp().to_string(), |id| id.0),
            at,
            old,
            fresh,
        };
        let Some(message) = sealed else {
            return self.deliver(arrival);
        };
        let held = Held {
            arrival,
            message,
            from: real,
        };
        if hold {
            self.held.push(held);
        } else {
            self.unlock(held).await;
        }
    }
}
fn seal(msg: &mut Message, sealed: xml::Encrypted) {
    msg.bodies.insert(Lang::default(), tr(FALLBACK).into());
    msg.payloads.push(sealed.into());
    let scheme = ExplicitMessageEncryption {
        namespace: ns::LEGACY_OMEMO.into(),
        name: Some("OMEMO".into()),
    };
    msg.payloads.push(scheme.into());
    msg.payloads.push(Element::bare("store", HINTS));
}
fn device_ids(list: Option<Element>) -> Vec<u32> {
    let list = list.and_then(|e| xml::DeviceList::try_from(e).ok());
    list.map(|l| l.devices.into_iter().map(|d| d.id).collect())
        .unwrap_or_default()
}
/// Hesabın kişisel kaydına yazma isteği. Erişim verilmezse kaydın ayarı korunur.
fn publish(node: &str, id: String, payload: Element, access: Option<&str>) -> IqRequest {
    let option = |var: &str, value: &str| Field::text_single(&format!("pubsub#{var}"), value);
    let options = access.map(|access| {
        let mut fields = vec![
            option("persist_items", "true"),
            option("access_model", access),
        ];
        if access == "whitelist" {
            fields.push(option("max_items", "max"));
            fields.push(option("send_last_published_item", "never"));
        }
        let form = DataForm::new(
            DataFormType::Submit,
            "http://jabber.org/protocol/pubsub#publish-options",
            fields,
        );
        pubsub::PublishOptions { form: Some(form) }
    });
    let publish = pubsub::PubSub::Publish {
        publish: pubsub::Publish {
            node: NodeName(node.into()),
            items: vec![pubsub::Item {
                id: Some(ItemId(id)),
                publisher: None,
                payload: Some(payload),
            }],
        },
        publish_options: options,
    };
    IqRequest::Set(publish.into())
}
/// Grup adından adres parçası. Harf ve rakam dışındakiler tireye döner.
fn slug(name: &str) -> String {
    let name = name.to_lowercase();
    let parts = name.split(|c: char| !c.is_alphanumeric());
    let slug = parts
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = slug.chars().take(40).collect::<String>();
    if slug.is_empty() { "grup".into() } else { slug }
}
/// Diğer cihazlardan hangi değişiklikleri duymak istediğimizi de bildirir.
fn features() -> DiscoInfoResult {
    let notify = |node: &str| format!("{node}+notify");
    DiscoInfoResult {
        node: None,
        identities: vec![Identity {
            category: "client".into(),
            type_: if cfg!(target_os = "android") {
                "phone"
            } else {
                "pc"
            }
            .into(),
            lang: None,
            name: Some("Turna".into()),
        }],
        features: [
            ns::DISCO_INFO.to_owned(),
            ns::OOB.to_owned(),
            "urn:xmpp:ping".to_owned(),
            notify(ns::MDS),
            notify(ns::BOOKMARKS2),
            notify(DEVICES),
            notify(ns::AVATAR_METADATA),
            RETRACT.into(),
            about::REPLY.into(),
            about::MARKERS.into(),
            ns::MESSAGE_CORRECT.into(),
            ns::REACTIONS.into(),
            ns::RECEIPTS.into(),
            ns::CHATSTATES.into(),
        ]
        .into_iter()
        .chain(call::features().map(Into::into))
        .collect(),
        extensions: vec![],
    }
}
fn bookmark(item: pubsub::Item) -> Option<(BareJid, Conference)> {
    let room = address(&item.id?.0)?;
    Some((room, Conference::try_from(item.payload?).ok()?))
}
fn random() -> String {
    use ring::rand::SecureRandom;
    let mut bytes = [0; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn local(at: chrono::DateTime<chrono::FixedOffset>) -> Time {
    at.with_timezone(&chrono::Local)
}
pub fn clock(at: Time) -> String {
    let format = if at.date_naive() == chrono::Local::now().date_naive() {
        "%H:%M"
    } else {
        "%d.%m %H:%M"
    };
    at.format(format).to_string()
}

impl Seen {
    /// Silinen mesajdan geriye içerik kalmaz.
    fn empty(&mut self) {
        self.text.clear();
        self.body.clear();
        self.link.clear();
        self.quote = None;
        self.reactions.clear();
    }
}

#[test]
fn check_addresses() {
    assert!(address("ad").is_none());
    assert!(address("a@b.org/resource").is_none());
    assert_eq!(
        address(" test@EXAMPLE.ORG ").unwrap().to_string(),
        "test@example.org"
    );
}
#[cfg(all(test, feature = "tls-test"))]
#[path = "server_test.rs"]
mod server_test;
