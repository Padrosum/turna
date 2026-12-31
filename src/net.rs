use futures::StreamExt;
use tokio::{
    sync::mpsc,
    time::{Duration, timeout},
};
use tokio_xmpp::{
    Client, Event, Stanza,
    connect::DnsConfig,
    jid::BareJid,
    parsers::{
        iq::Iq,
        message::{Lang, Message, MessageType},
        presence::{Presence, Type},
        roster::Roster,
    },
};

pub type Out = (BareJid, String);
pub enum Update {
    Online,
    Contact(String, String),
    Line(String, String, bool),
    Failed(String),
    Closed(String),
}
pub fn address(s: &str) -> Option<BareJid> {
    s.trim()
        .parse::<BareJid>()
        .ok()
        .filter(|j| j.node().is_some())
}
pub fn launch(
    jid: BareJid,
    password: String,
    server: String,
    mut rx: mpsc::Receiver<Out>,
    tx: std::sync::mpsc::Sender<Update>,
    stop: tokio::sync::oneshot::Receiver<()>,
) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let work = async {
                let client = timeout(Duration::from_secs(12), connect(&jid, password, server))
                    .await
                    .map_err(|_| "Sunucu adresi çözülemedi.")??;
                session(client, &jid, &mut rx, |update| {
                    let _ = tx.send(update);
                })
                .await
            };
            tokio::select! {
                _ = stop => {},
                result = work => {
                    if let Err(e) = result {
                        let _ = tx.send(Update::Closed(e.into()));
                    }
                }
            }
        });
    });
}
async fn connect(jid: &BareJid, password: String, server: String) -> Result<Client, &'static str> {
    let client = if server.is_empty() && !cfg!(target_os = "android") {
        Client::new(jid.clone(), password)
    } else {
        let host = if server.is_empty() {
            jid.domain().to_string()
        } else {
            server
        };
        let endpoint = if host.contains(':') {
            host
        } else {
            format!("{host}:5222")
        };
        let mut ips = tokio::net::lookup_host(endpoint)
            .await
            .map_err(|_| "Sunucu adresi çözülemedi.")?
            .collect::<Vec<_>>();
        ips.sort_by_key(|ip| ip.is_ipv6());
        let addr = ips.first().ok_or("Sunucu adresi bulunamadı.")?.to_string();
        Client::new_starttls(
            jid.clone(),
            password,
            DnsConfig::Addr { addr },
            Default::default(),
        )
    };
    Ok(client)
}
async fn session(
    mut client: Client,
    me: &BareJid,
    rx: &mut mpsc::Receiver<Out>,
    emit: impl Fn(Update),
) -> Result<(), &'static str> {
    let lost = "Bağlantı kesildi. Yeniden giriş yap.";
    let send = |_| lost;
    timeout(Duration::from_secs(25), async {
        loop {
            match client.next().await {
                Some(Event::Online { .. }) => break Ok(()),
                Some(Event::Stanza(_)) => continue,
                _ => break Err("Bağlanılamadı. Hesabını ve sunucu adresini kontrol et."),
            }
        }
    })
    .await
    .map_err(|_| "Sunucu yanıt vermedi.")??;
    client
        .send_stanza(
            Iq::from_get(
                "contacts",
                Roster {
                    ver: None,
                    items: vec![],
                },
            )
            .into(),
        )
        .await
        .map_err(send)?;
    client
        .send_stanza(Presence::new(Type::None).into())
        .await
        .map_err(send)?;
    emit(Update::Online);
    loop {
        let ev = tokio::select! {
            cmd = rx.recv() => {
                let Some((to, text)) = cmd else {break};
                send_message(&mut client,to.clone(),&text).await?;
                emit(Update::Line(to.to_string(), text, true));
                continue;
            }
            ev = client.next() => ev,
        };
        match ev {
            Some(Event::Stanza(Stanza::Message(msg))) => {
                if let Some(from) = msg.from {
                    let id = from.to_bare().to_string();
                    if msg.type_ == MessageType::Error {
                        emit(Update::Failed(format!("{id} adresine iletilemedi.")))
                    } else if matches!(msg.type_, MessageType::Chat | MessageType::Normal)
                        && let Some(text) =
                            msg.bodies.get("").or_else(|| msg.bodies.values().next())
                    {
                        emit(Update::Line(id, text.clone(), false))
                    }
                }
            }
            Some(Event::Stanza(Stanza::Iq(Iq::Result {
                id,
                from,
                payload: Some(p),
                ..
            }))) if id == "contacts" && from.as_ref().is_none_or(|f| f.to_bare() == *me) => {
                if let Ok(roster) = Roster::try_from(p) {
                    for item in roster.items {
                        emit(Update::Contact(
                            item.jid.to_string(),
                            item.name.unwrap_or_default(),
                        ))
                    }
                }
            }
            Some(Event::Stanza(Stanza::Iq(Iq::Get {
                id, from, payload, ..
            }))) if payload.is("ping", "urn:xmpp:ping") => {
                client
                    .send_stanza(
                        Iq::Result {
                            to: from,
                            id,
                            from: None,
                            payload: None,
                        }
                        .into(),
                    )
                    .await
                    .map_err(send)?;
            }
            Some(Event::Disconnected(_)) | None => return Err(lost),
            _ => {}
        }
    }
    Ok(())
}
async fn send_message(client: &mut Client, to: BareJid, text: &str) -> Result<(), &'static str> {
    let mut msg = Message::new(Some(to.into()));
    msg.type_ = MessageType::Chat;
    msg.bodies.insert(Lang::default(), text.to_owned());
    timeout(Duration::from_secs(15), client.send_stanza(msg.into()))
        .await
        .map_err(|_| "Gönderim doğrulanamadı.")?
        .map_err(|_| "Mesaj gönderilemedi.")?;
    Ok(())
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
#[test]
fn local_tls_chat() {
    let (out, rx) = mpsc::channel(8);
    let (tx, events) = std::sync::mpsc::channel();
    let (_stop, cancel) = tokio::sync::oneshot::channel();
    launch(
        address("test@localhost").unwrap(),
        "test-only".into(),
        std::env::var("TURNA_TEST_ENDPOINT").unwrap(),
        rx,
        tx,
        cancel,
    );
    let next = || events.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(next(), Update::Online));
    assert!(matches!(next(),Update::Contact(j,n) if j=="ada@localhost" && n=="Ada"));
    assert!(matches!(next(),Update::Line(j,t,false) if j=="ada@localhost" && t=="Çay & kahve?"));
    out.blocking_send((address("ada@localhost").unwrap(), "Çay <3".into()))
        .unwrap();
    assert!(matches!(next(),Update::Line(_,t,true) if t=="Çay <3"));
    assert!(matches!(next(),Update::Line(_,t,false) if t=="Tamam"));
}
