use crate::{
    photo::{self, Pixels},
    shared,
};
use futures::StreamExt;
use sasl::common::ChannelBinding;
use std::collections::{HashMap, HashSet, VecDeque};
use tokio::{
    sync::mpsc,
    time::{Duration, timeout},
};
use tokio_xmpp::{
    Client, Error, Event, IqRequest, IqResponse, Stanza,
    connect::{DnsConfig, ServerConnector, StartTlsServerConnector},
    jid::{BareJid, Jid, ResourcePart},
    minidom::Element,
    parsers::{
        bookmarks2::Conference,
        data_forms::{DataForm, DataFormType, Field, FieldType},
        delay::Delay,
        disco::{DiscoInfoQuery, DiscoInfoResult, DiscoItemsQuery, DiscoItemsResult},
        http_upload::{SlotRequest, SlotResult},
        iq::Iq,
        message::{Lang, Message, MessageType},
        muc::{
            Muc, MucUser,
            muc::History,
            user::{Invite, Status},
        },
        ns,
        oob::Oob,
        presence::{Presence, Type},
        pubsub::{ItemId, NodeName, pubsub},
        roster::Roster,
        stanza_id::StanzaId,
    },
    xmlstream::{PendingFeaturesRecv, Timeouts},
};

const OWNER: &str = "http://jabber.org/protocol/muc#owner";
const INVITE: &str = "jabber:x:conference";

pub enum Cmd {
    Text(BareJid, String),
    Photo(BareJid, Vec<u8>),
    Fetch(String),
    /// Tam grup adresi veya kendi sunucumuzda açılacak kısa ad.
    Join(String),
    Leave(BareJid),
    Invite(BareJid, BareJid),
}
pub struct Line {
    pub chat: String,
    pub sender: String,
    pub text: String,
    pub link: String,
    pub own: bool,
    pub time: String,
}
pub enum Update {
    Online,
    Link(bool),
    Contact(String, String),
    /// Grup adresi, adı ve bilinen üye sayısı.
    Group(String, Option<String>, Option<usize>),
    /// Grup adresi, katılım durumu, ekranda açılsın mı.
    Joined(String, bool, bool),
    Invited(String, String),
    Line(Line),
    Photo(String, Option<Pixels>),
    Sent,
    Failed(String),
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
/// `patient`, kayıtlı hesapla arka planda açılırken ağ gelene kadar bekler.
pub fn launch(
    jid: BareJid,
    password: String,
    server: String,
    patient: bool,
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
                result = run(jid, password, server, patient, &mut rx, emit.clone()) => {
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
            let dns = if self.server.is_empty() && !cfg!(target_os = "android") {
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

struct Job {
    to: BareJid,
    jpeg: Vec<u8>,
    pixels: Pixels,
}
enum Ask {
    Roster,
    Bookmarks,
    Services,
    Service(Jid),
    Room(BareJid),
    Slot(Job),
    Configure(BareJid),
    Save,
    Forget,
}
enum Inner {
    Reply(Ask, Option<Element>),
    Ready(BareJid, Option<(Vec<u8>, Pixels)>),
    Uploaded(BareJid, Pixels, Option<String>),
    JoinCheck(BareJid),
}
struct Room {
    nick: String,
    joined: bool,
    /// Kullanıcı bu oturumda kendisi istedi.
    asked: bool,
    saved: bool,
    /// Geçmiş aktarımı bitti, sonraki mesajlar yeni.
    synced: bool,
    members: HashSet<String>,
    seen: VecDeque<String>,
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
}

async fn run(
    me: BareJid,
    password: String,
    server: String,
    patient: bool,
    rx: &mut mpsc::Receiver<Cmd>,
    emit: Emitter,
) -> Result<(), &'static str> {
    let mut client = Client::new_with_connector(
        me.clone(),
        password,
        Connector {
            server,
            emit: emit.clone(),
        },
        Timeouts {
            read_timeout: Duration::from_secs(120),
            response_timeout: Duration::from_secs(30),
        },
    );
    let first = async {
        loop {
            match client.next().await {
                Some(Event::Online { .. }) => break Ok(()),
                Some(Event::Stanza(_)) => continue,
                _ => break Err("Bağlanılamadı. Hesabını ve sunucu adresini kontrol et."),
            }
        }
    };
    if patient {
        first.await?;
    } else {
        timeout(Duration::from_secs(25), first)
            .await
            .map_err(|_| "Bağlanılamadı. Hesabını, parolanı ve sunucu adresini kontrol et.")??;
    }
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
    };
    s.emit.emit(Update::Online);
    s.begin().await;
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(cmd) => s.command(cmd).await,
                None => return Ok(()),
            },
            Some(result) = results.recv() => s.result(result).await,
            event = s.client.next() => match event {
                Some(Event::Online { resumed: true, .. }) => s.emit.emit(Update::Link(true)),
                Some(Event::Online { .. }) => s.begin().await,
                Some(Event::Stanza(stanza)) => s.stanza(stanza).await,
                Some(Event::Disconnected(_)) | None => {
                    return Err("Bağlantı kesildi. Yeniden giriş yap.");
                }
            },
        }
    }
}

impl Session {
    /// Yeni bir sunucu oturumunda kişi listesini, durumu ve grupları kurar.
    async fn begin(&mut self) {
        self.emit.emit(Update::Link(true));
        let roster = Roster {
            ver: None,
            items: vec![],
        };
        self.ask(None, IqRequest::Get(roster.into()), Ask::Roster)
            .await;
        self.send(Presence::new(Type::None)).await;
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
            self.ask(Some(domain), IqRequest::Get(query.into()), Ask::Services)
                .await;
        }
        for room in self.rooms.keys().cloned().collect::<Vec<_>>() {
            self.enter(&room).await;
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
        tokio::spawn(async move {
            let reply = match timeout(Duration::from_secs(30), token).await {
                Ok(Ok(IqResponse::Result(payload))) => {
                    Some(payload.unwrap_or_else(|| Element::bare("empty", "")))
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
    async fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Text(to, text) => self.message(to, text, false).await,
            Cmd::Photo(to, data) => {
                if self.upload.is_none() {
                    self.emit.emit(Update::Sent);
                    self.emit
                        .failed("Sunucun fotoğraf göndermeyi desteklemiyor.");
                    return;
                }
                let inner = self.inner.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = inner.send(Inner::Ready(to, photo::prepare(&data).ok()));
                });
            }
            Cmd::Fetch(url) => {
                let emit = self.emit.clone();
                tokio::task::spawn_blocking(move || {
                    let pixels = photo::fetch(&url).ok();
                    emit.emit(Update::Photo(url, pixels));
                });
            }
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
                if let Some(old) = self.rooms.remove(&room) {
                    if let Ok(to) = room.with_resource_str(&old.nick) {
                        self.send(Presence::new(Type::Unavailable).with_to(to))
                            .await;
                    }
                    let retract = pubsub::PubSub::Retract(pubsub::Retract {
                        node: NodeName(ns::BOOKMARKS2.into()),
                        notify: true,
                        items: vec![pubsub::Item {
                            id: Some(ItemId(room.to_string())),
                            publisher: None,
                            payload: None,
                        }],
                    });
                    self.ask(None, IqRequest::Set(retract.into()), Ask::Forget)
                        .await;
                }
            }
            Cmd::Invite(room, who) => {
                let mut msg = Message::normal(Some(room.into()));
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
                self.emit.emit(if sent {
                    Update::Notice(format!("{who} gruba davet edildi."))
                } else {
                    Update::Failed("Davet gönderilemedi.".into())
                });
            }
        }
    }
    async fn message(&mut self, to: BareJid, text: String, photo: bool) {
        let group = self.rooms.contains_key(&to);
        let mut msg = if group {
            Message::groupchat(Some(to.clone().into()))
        } else {
            Message::chat(Some(to.clone().into()))
        };
        msg.bodies.insert(Lang::default(), text.clone());
        if photo {
            let oob = Oob {
                url: text.clone(),
                desc: None,
            };
            msg.payloads.push(oob.into());
        }
        if !self.send(msg).await {
            // Kitaplık kuyruğu korur ve bağlantı gelince yollar.
            self.emit
                .failed("Bağlantı zayıf. Mesaj, bağlantı geri gelince gönderilecek.");
        }
        if !group {
            self.emit.emit(Update::Line(Line {
                chat: to.to_string(),
                sender: String::new(),
                link: if photo { text.clone() } else { String::new() },
                text,
                own: true,
                time: clock(None),
            }));
        }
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
                synced: false,
                members: HashSet::new(),
                seen: VecDeque::new(),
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
                        .failed(format!("{room} yanıt vermedi. Grup adresini kontrol et."));
                }
            }
            Inner::Ready(_, None) => {
                self.emit.emit(Update::Sent);
                self.emit
                    .failed("Bu görsel açılamadı. JPEG, PNG veya WebP dene.");
            }
            Inner::Ready(to, Some((jpeg, pixels))) => {
                let Some((service, max)) = self.upload.clone() else {
                    self.emit.emit(Update::Sent);
                    return;
                };
                if jpeg.len() as u64 > max {
                    self.emit.emit(Update::Sent);
                    self.emit
                        .failed("Fotoğraf sunucunun boyut sınırını aşıyor.");
                    return;
                }
                let request = SlotRequest {
                    // Özgün dosya adı kişisel bilgi taşıyabilir.
                    filename: "turna.jpg".into(),
                    size: jpeg.len() as u64,
                    content_type: Some("image/jpeg".into()),
                };
                self.ask(
                    Some(service),
                    IqRequest::Get(request.into()),
                    Ask::Slot(Job { to, jpeg, pixels }),
                )
                .await;
            }
            Inner::Uploaded(to, pixels, url) => {
                self.emit.emit(Update::Sent);
                match url {
                    Some(url) => {
                        self.emit.emit(Update::Photo(url.clone(), Some(pixels)));
                        self.message(to, url, true).await;
                    }
                    None => self.emit.failed("Fotoğraf yüklenemedi. Tekrar dene."),
                }
            }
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
                for item in roster.items {
                    let name = item.name.unwrap_or_default();
                    self.names.insert(item.jid.to_string(), name.clone());
                    self.emit.emit(Update::Contact(item.jid.to_string(), name));
                }
            }
            Ask::Bookmarks => {
                let Some(Ok(pubsub::PubSub::Items(items))) = payload.map(pubsub::PubSub::try_from)
                else {
                    return;
                };
                for item in items.items {
                    let Some(room) = item.id.and_then(|id| address(&id.0)) else {
                        continue;
                    };
                    let Some(Ok(mark)) = item.payload.map(Conference::try_from) else {
                        continue;
                    };
                    if !mark.autojoin || self.rooms.contains_key(&room) {
                        continue;
                    }
                    self.name(&room, mark.name);
                    self.join(room, mark.nick.map(|n| n.to_string()), false)
                        .await;
                }
            }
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
                if let Some(Ok(info)) = payload.map(DiscoInfoResult::try_from) {
                    let name = info.identities.into_iter().find_map(|i| i.name);
                    self.name(&room, name);
                }
            }
            Ask::Slot(job) => {
                let slot = payload.and_then(|p| SlotResult::try_from(p).ok());
                let inner = self.inner.clone();
                tokio::task::spawn_blocking(move || {
                    let url = slot.and_then(|slot| {
                        photo::upload(&slot, &job.jpeg).ok()?;
                        Some(slot.get.url)
                    });
                    let _ = inner.send(Inner::Uploaded(job.to, job.pixels, url));
                });
            }
            Ask::Configure(room) => {
                if failed {
                    self.emit.failed(format!(
                        "{room} gizli grup olarak ayarlanamadı. Sunucunun kurallarını kontrol et."
                    ));
                }
            }
            Ask::Save => {
                if failed {
                    self.emit.failed(
                        "Sunucun grubu kaydetmedi. Uygulamayı yeniden açınca tekrar katılman gerekir.",
                    );
                }
            }
            Ask::Forget => {}
        }
    }
    fn name(&mut self, room: &BareJid, name: Option<String>) {
        if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
            self.names.insert(room.to_string(), name.clone());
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
            Stanza::Message(msg) => self.incoming(msg),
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
            _ => {}
        }
    }
    async fn presence(&mut self, presence: Presence) {
        let Some(from) = presence.from else { return };
        let room = from.to_bare();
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
                let text = if reason("registration-required") {
                    "yalnızca üyelere açık. Bir üyeden davet iste."
                } else if reason("not-authorized") {
                    "parola istiyor. Turna parolalı grupları desteklemiyor."
                } else if reason("forbidden") {
                    "seni engellemiş."
                } else {
                    "katılma isteğini kabul etmedi."
                };
                self.rooms.remove(&room);
                self.emit.emit(Update::Joined(id.clone(), false, false));
                self.emit.failed(format!("{id} {text}"));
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
                    .failed(format!("{id} grubundan çıkarıldın veya grup kapandı."));
            }
            Type::Unavailable => {
                state.members.remove(&nick);
                let count = state.members.len();
                self.emit.emit(Update::Group(id, None, Some(count)));
            }
            Type::None => {
                state.members.insert(nick.clone());
                let count = state.members.len();
                if !own {
                    if state.joined {
                        self.emit.emit(Update::Group(id, None, Some(count)));
                    }
                    return;
                }
                state.nick = nick.clone();
                let first = !std::mem::replace(&mut state.joined, true);
                let asked = std::mem::take(&mut state.asked);
                let save = !std::mem::replace(&mut state.saved, true);
                self.emit.emit(Update::Group(id.clone(), None, Some(count)));
                if first {
                    self.emit.emit(Update::Joined(id, true, asked));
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
            }
            _ => {}
        }
    }
    /// Yeni grubu kalıcı, listelenmeyen ve davetle girilen bir oda yapar.
    async fn configure(&mut self, room: &BareJid) {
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
        let form = DataForm::new(
            DataFormType::Submit,
            "http://jabber.org/protocol/muc#roomconfig",
            vec![
                field("persistentroom", "1"),
                field("publicroom", "0"),
                field("membersonly", "1"),
                field("whois", "anyone"),
            ],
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
            nick: nick.parse::<ResourcePart>().ok(),
            ..Conference::new()
        };
        let option = |var: &str, value: &str| Field::text_single(&format!("pubsub#{var}"), value);
        let options = DataForm::new(
            DataFormType::Submit,
            "http://jabber.org/protocol/pubsub#publish-options",
            vec![
                option("persist_items", "true"),
                option("max_items", "max"),
                option("send_last_published_item", "never"),
                option("access_model", "whitelist"),
            ],
        );
        let publish = pubsub::PubSub::Publish {
            publish: pubsub::Publish {
                node: NodeName(ns::BOOKMARKS2.into()),
                items: vec![pubsub::Item {
                    id: Some(ItemId(room.to_string())),
                    publisher: None,
                    payload: Some(mark.into()),
                }],
            },
            publish_options: Some(pubsub::PublishOptions {
                form: Some(options),
            }),
        };
        self.ask(None, IqRequest::Set(publish.into()), Ask::Save)
            .await;
    }
    fn invited(&mut self, room: BareJid, by: Option<Jid>) {
        if self.rooms.contains_key(&room) {
            return;
        }
        let by = by.map(|j| j.to_bare().to_string()).unwrap_or_default();
        let id = room.to_string();
        shared::notify(
            &id,
            &self.title(&id),
            &format!("{} seni gruba davet etti.", self.title(&by)),
            true,
        );
        self.emit.emit(Update::Invited(id, by));
    }
    fn incoming(&mut self, msg: Message) {
        let Some(from) = msg.from.clone() else { return };
        let bare = from.to_bare();
        let id = bare.to_string();
        let nick = from.resource().map(|r| r.as_str().to_owned());
        if msg.type_ == MessageType::Error {
            self.emit.failed(format!("{id} adresine iletilemedi."));
            return;
        }
        if msg.type_ != MessageType::Groupchat {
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
            .map(|d| d.stamp.0);
        let body = msg.bodies.get("").or_else(|| msg.bodies.values().next());
        let mut own = false;
        let mut sender = String::new();
        let mut alert = true;
        if msg.type_ == MessageType::Groupchat {
            let Some(room) = self.rooms.get_mut(&bare) else {
                return;
            };
            if body.is_none() && !msg.subjects.is_empty() {
                // Konu iletisi oda geçmişinin sonunu gösterir.
                room.synced = true;
            }
            let (Some(nick), Some(body)) = (nick, body) else {
                return;
            };
            let key = msg
                .payloads
                .iter()
                .find_map(|p| StanzaId::try_from(p.clone()).ok())
                .filter(|s| s.by.to_bare() == bare)
                .map(|s| s.id)
                .unwrap_or_else(|| {
                    let id = msg.id.as_ref().map_or(body.as_str(), |i| i.0.as_str());
                    format!("{nick}/{id}")
                });
            if room.seen.contains(&key) {
                return;
            }
            room.seen.push_back(key);
            if room.seen.len() > 300 {
                room.seen.pop_front();
            }
            own = nick == room.nick;
            alert = !own && (delay.is_none() || room.synced);
            sender = nick;
        } else if let Some(nick) = nick.filter(|_| self.rooms.contains_key(&bare)) {
            sender = format!("{nick} · yalnızca sana");
        }
        let Some(text) = body.cloned() else { return };
        let link = photo::link(&text).unwrap_or_default();
        if alert {
            let preview = if link.is_empty() { &text } else { "Fotoğraf" };
            let group = !sender.is_empty();
            let preview = if group {
                format!("{sender}: {preview}")
            } else {
                preview.to_owned()
            };
            shared::notify(&id, &self.title(&id), &preview, group);
        }
        self.emit.emit(Update::Line(Line {
            chat: id,
            sender,
            text,
            link,
            own,
            time: clock(delay),
        }));
    }
}
fn clock(at: Option<chrono::DateTime<chrono::FixedOffset>>) -> String {
    let now = chrono::Local::now();
    let at = at.map_or(now, |t| t.with_timezone(&chrono::Local));
    let format = if at.date_naive() == now.date_naive() {
        "%H:%M"
    } else {
        "%d.%m %H:%M"
    };
    at.format(format).to_string()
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
