//! Arama tarifinin iki dili arasında çeviri: XMPP'nin Jingle'ı ve WebRTC'nin SDP'si.
//! Karşı taraftan gelen her değer SDP satırına girmeden önce süzülür.
use super::about::element;
use tokio_xmpp::minidom::Element;

pub(super) const JINGLE: &str = "urn:xmpp:jingle:1";
pub(super) const RTP: &str = "urn:xmpp:jingle:apps:rtp:1";
pub(super) const ICE: &str = "urn:xmpp:jingle:transports:ice-udp:1";
pub(super) const DTLS: &str = "urn:xmpp:jingle:apps:dtls:0";
const SOURCE: &str = "urn:xmpp:jingle:apps:rtp:ssma:0";
const GROUP: &str = "urn:xmpp:jingle:apps:grouping:0";

/// Satır sonu veya boşluk taşıyan değer SDP'ye yeni satır ekleyebilirdi.
fn token(text: &str) -> Option<String> {
    let fine = |c: char| c.is_ascii_alphanumeric() || "+/=-_.:@{}".contains(c);
    let text = text.trim();
    (!text.is_empty() && text.len() <= 256 && text.chars().all(fine)).then(|| text.to_owned())
}

/// Sesli aramanın bir tarafı.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Side {
    /// Jingle içeriğinin adı. SDP'de hep `0` kullanılır.
    pub name: String,
    ufrag: String,
    password: String,
    print: String,
    setup: String,
    /// Opus'un numarası ve ayarları.
    kind: u8,
    settings: Vec<(String, String)>,
    source: Option<(u32, String)>,
}
impl Side {
    pub fn from_sdp(sdp: &str) -> Option<Self> {
        let find = |key: &str| sdp.lines().find_map(|l| l.strip_prefix(key)).map(str::trim);
        let map = sdp.lines().find(|l| l.contains(" opus/48000"))?;
        let kind = map.strip_prefix("a=rtpmap:")?.split(' ').next()?;
        let settings = find(&format!("a=fmtp:{kind} ")).unwrap_or_default();
        let settings = settings.split(';').filter_map(|s| s.split_once('='));
        let source = find("a=ssrc:").and_then(|s| {
            let (id, rest) = s.split_once(' ')?;
            Some((id.parse().ok()?, rest.strip_prefix("cname:")?.to_owned()))
        });
        Some(Self {
            name: "0".into(),
            ufrag: find("a=ice-ufrag:")?.into(),
            password: find("a=ice-pwd:")?.into(),
            print: find("a=fingerprint:sha-256 ")?.into(),
            setup: find("a=setup:")?.into(),
            kind: kind.parse().ok()?,
            settings: settings.map(|(k, v)| (k.into(), v.into())).collect(),
            source,
        })
    }
    pub fn to_sdp(&self) -> String {
        let kind = self.kind;
        let settings = self.settings.iter().map(|(k, v)| format!("{k}={v}"));
        let settings = settings.collect::<Vec<_>>().join(";");
        let mut lines = vec![
            "v=0".into(),
            "o=- 1 1 IN IP4 0.0.0.0".into(),
            "s=-".into(),
            "t=0 0".into(),
            "a=group:BUNDLE 0".into(),
            format!("m=audio 9 UDP/TLS/RTP/SAVPF {kind}"),
            "c=IN IP4 0.0.0.0".into(),
            "a=rtcp:9 IN IP4 0.0.0.0".into(),
            format!("a=ice-ufrag:{}", self.ufrag),
            format!("a=ice-pwd:{}", self.password),
            "a=ice-options:trickle".into(),
            format!("a=fingerprint:sha-256 {}", self.print),
            format!("a=setup:{}", self.setup),
            "a=mid:0".into(),
            "a=sendrecv".into(),
            "a=rtcp-mux".into(),
            format!("a=rtpmap:{kind} opus/48000/2"),
        ];
        if !settings.is_empty() {
            lines.push(format!("a=fmtp:{kind} {settings}"));
        }
        if let Some((id, name)) = &self.source {
            lines.push(format!("a=ssrc:{id} cname:{name}"));
            lines.push(format!("a=ssrc:{id} msid:ses {name}"));
        }
        lines.join("\r\n") + "\r\n"
    }
    /// `jingle` içindeki ilk ses içeriği. Opus veya şifreleme yoksa `None`.
    pub fn from_xml(jingle: &Element) -> Option<Self> {
        let mut contents = jingle.children().filter(|c| c.is("content", JINGLE));
        let content = contents.find(|c| {
            c.get_child("description", RTP)
                .is_some_and(|d| d.attr("media") == Some("audio"))
        })?;
        let description = content.get_child("description", RTP)?;
        let transport = content.get_child("transport", ICE)?;
        let print = transport.get_child("fingerprint", DTLS)?;
        if !print.attr("hash")?.eq_ignore_ascii_case("sha-256") {
            return None;
        }
        let setup = print.attr("setup").unwrap_or("actpass");
        if !["actpass", "active", "passive"].contains(&setup) {
            return None;
        }
        let opus = description.children().find(|p| {
            p.is("payload-type", RTP)
                && p.attr("name")
                    .is_some_and(|n| n.eq_ignore_ascii_case("opus"))
                && p.attr("clockrate") == Some("48000")
        })?;
        let settings = opus.children().filter(|p| p.name() == "parameter");
        let settings = settings
            .filter_map(|p| Some((token(p.attr("name")?)?, token(p.attr("value")?)?)))
            .take(16);
        let source = description
            .get_child("source", SOURCE)
            .and_then(|s| s.attr("ssrc")?.parse().ok())
            .map(|id| (id, "ses".to_owned()));
        Some(Self {
            name: content.attr("name")?.to_owned(),
            ufrag: token(transport.attr("ufrag")?)?,
            password: token(transport.attr("pwd")?)?,
            print: token(&print.text())?.to_uppercase(),
            setup: setup.into(),
            kind: opus.attr("id")?.parse().ok().filter(|k| *k < 128)?,
            settings: settings.collect(),
            source,
        })
    }
    /// `jingle` içine konacak gruplama ve içerik.
    pub fn to_xml(&self) -> [Element; 2] {
        let mut group = element("group", GROUP, &[("semantics", "BUNDLE")]);
        group.append_child(element("content", GROUP, &[("name", &self.name)]));
        let id = self.kind.to_string();
        let mut opus = element(
            "payload-type",
            RTP,
            &[
                ("id", &id),
                ("name", "opus"),
                ("clockrate", "48000"),
                ("channels", "2"),
            ],
        );
        for (name, value) in &self.settings {
            opus.append_child(element(
                "parameter",
                RTP,
                &[("name", name), ("value", value)],
            ));
        }
        let mut description = element("description", RTP, &[("media", "audio")]);
        description.append_child(opus);
        description.append_child(Element::bare("rtcp-mux", RTP));
        if let Some((id, name)) = &self.source {
            let mut source = element("source", SOURCE, &[("ssrc", &id.to_string())]);
            source.append_child(element(
                "parameter",
                SOURCE,
                &[("name", "cname"), ("value", name)],
            ));
            description.append_child(source);
        }
        let mut print = element(
            "fingerprint",
            DTLS,
            &[("hash", "sha-256"), ("setup", &self.setup)],
        );
        print.append_text(self.print.as_str());
        let mut transport = self.transport();
        transport.append_child(print);
        let mut content = self.content();
        content.append_child(description);
        content.append_child(transport);
        [group, content]
    }
    fn transport(&self) -> Element {
        let keys = [
            ("ufrag", self.ufrag.as_str()),
            ("pwd", self.password.as_str()),
        ];
        element("transport", ICE, &keys)
    }
    fn content(&self) -> Element {
        let names = [
            ("creator", "initiator"),
            ("name", self.name.as_str()),
            ("senders", "both"),
        ];
        element("content", JINGLE, &names)
    }
    /// Sonradan bulunan kendi adresimiz.
    pub fn found(&self, line: &str) -> Option<Element> {
        let mut transport = self.transport();
        transport.append_child(candidate(line)?);
        let mut content = self.content();
        content.append_child(transport);
        Some(content)
    }
}
/// SDP'deki adres satırı, Jingle biçiminde.
fn candidate(line: &str) -> Option<Element> {
    let line = line.trim_start_matches("a=").strip_prefix("candidate:")?;
    let words = line.split(' ').collect::<Vec<_>>();
    let [
        foundation,
        component,
        protocol,
        priority,
        ip,
        port,
        "typ",
        kind,
        rest @ ..,
    ] = words.as_slice()
    else {
        return None;
    };
    let id = super::random();
    let protocol = protocol.to_lowercase();
    let mut all = vec![
        ("id", id.as_str()),
        ("foundation", foundation),
        ("component", component),
        ("protocol", &protocol),
        ("priority", priority),
        ("ip", ip),
        ("port", port),
        ("type", kind),
        ("generation", "0"),
    ];
    for pair in rest.chunks_exact(2) {
        match pair[0] {
            "raddr" => all.push(("rel-addr", pair[1])),
            "rport" => all.push(("rel-port", pair[1])),
            _ => {}
        }
    }
    Some(element("candidate", ICE, &all))
}
/// Karşı tarafın adresleri, SDP satırı olarak. Yalnız UDP ve gerçek IP adresi kabul edilir.
pub(super) fn candidates(jingle: &Element) -> Vec<String> {
    let contents = jingle.children().filter(|c| c.is("content", JINGLE));
    let transports = contents.filter_map(|c| c.get_child("transport", ICE));
    let all = transports.flat_map(|t| t.children().filter(|c| c.is("candidate", ICE)));
    all.filter_map(|c| {
        let number = |name: &str| c.attr(name)?.parse::<u32>().ok();
        let ip = |name: &str| c.attr(name)?.parse::<std::net::IpAddr>().ok();
        let kind = c.attr("type")?;
        if !["host", "srflx", "prflx", "relay"].contains(&kind)
            || !c.attr("protocol")?.eq_ignore_ascii_case("udp")
            || number("component")? != 1
        {
            return None;
        }
        let mut line = format!(
            "candidate:{} 1 udp {} {} {} typ {kind}",
            token(c.attr("foundation")?)?,
            number("priority")?,
            ip("ip")?,
            u16::try_from(number("port")?).ok()?
        );
        if kind != "host" {
            let (ip, port) = (ip("rel-addr"), number("rel-port"));
            let ip = ip.unwrap_or(std::net::Ipv4Addr::UNSPECIFIED.into());
            line += &format!(" raddr {ip} rport {}", port.unwrap_or(9));
        }
        Some(line)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const SDP: &str = "v=0\r\na=fingerprint:sha-256 AB:CD\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n\
        a=setup:actpass\r\na=mid:0\r\na=ice-ufrag:abc\r\na=ice-pwd:gizli\r\na=rtpmap:111 opus/48000/2\r\n\
        a=fmtp:111 minptime=10;useinbandfec=1\r\na=ssrc:42 cname:turna\r\na=ssrc:42 msid:turna ses\r\n";
    fn jingle(side: &Side) -> Element {
        let mut jingle = element("jingle", JINGLE, &[("sid", "x")]);
        for child in side.to_xml() {
            jingle.append_child(child);
        }
        jingle
    }
    #[test]
    fn round_trip() {
        let side = Side::from_sdp(SDP).unwrap();
        let back = Side::from_xml(&jingle(&side)).unwrap();
        assert_eq!(back.ufrag, "abc");
        assert_eq!(back.settings, side.settings);
        let sdp = back.to_sdp();
        for line in [
            "a=fingerprint:sha-256 AB:CD\r\n",
            "a=fmtp:111 minptime=10;useinbandfec=1\r\n",
            "a=ssrc:42 cname:ses\r\n",
            "a=setup:actpass\r\n",
        ] {
            assert!(sdp.contains(line), "{line}");
        }
        assert_eq!(Side::from_sdp(&sdp).unwrap(), back);
    }
    #[test]
    fn refuses_injected_lines() {
        let mut side = Side::from_sdp(SDP).unwrap();
        side.ufrag = "abc\r\na=candidate:1".into();
        assert!(Side::from_xml(&jingle(&side)).is_none());
        side.ufrag = "abc".into();
        side.settings
            .push(("x".into(), "1\r\nm=video 9 RTP/AVP 96".into()));
        let back = Side::from_xml(&jingle(&side)).unwrap();
        assert_eq!(back.settings.len(), 2);
        assert!(!back.to_sdp().contains("video"));
    }
    #[test]
    fn candidates_cross() {
        let side = Side::from_sdp(SDP).unwrap();
        let wrap = |line: &str| {
            let mut jingle = element("jingle", JINGLE, &[]);
            jingle.append_child(side.found(line).unwrap());
            jingle
        };
        let line =
            "candidate:7 1 udp 1694498815 203.0.113.5 40000 typ srflx raddr 10.0.0.2 rport 5";
        assert_eq!(candidates(&wrap(line)), [line]);
        let host = "candidate:7 1 udp 99 2001:db8::1 40000 typ host";
        assert_eq!(candidates(&wrap(host)), [host]);
        let tcp = "candidate:7 1 tcp 99 10.0.0.2 9 typ host tcptype active";
        assert!(candidates(&wrap(tcp)).is_empty());
        // Ad çözümü gerektiren adres, kimle aradığımızı başka sunuculara sızdırabilirdi.
        let name = "candidate:7 1 udp 99 ornek.local 9 typ host";
        assert!(candidates(&wrap(name)).is_empty());
    }
}
