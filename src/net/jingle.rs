//! Arama tarifinin iki dili arasında çeviri: XMPP'nin Jingle'ı ve WebRTC'nin SDP'si.
//! Karşı taraftan gelen her değer SDP satırına girmeden önce süzülür.
use super::about::element;
use tokio_xmpp::minidom::Element;

pub(super) const JINGLE: &str = "urn:xmpp:jingle:1";
pub(super) const RTP: &str = "urn:xmpp:jingle:apps:rtp:1";
pub(super) const ICE: &str = "urn:xmpp:jingle:transports:ice-udp:1";
pub(super) const DTLS: &str = "urn:xmpp:jingle:apps:dtls:0";
const SOURCE: &str = "urn:xmpp:jingle:apps:rtp:ssma:0";
const FEEDBACK: &str = "urn:xmpp:jingle:apps:rtp:rtcp-fb:0";
const GROUP: &str = "urn:xmpp:jingle:apps:grouping:0";

/// Satır sonu veya boşluk taşıyan değer SDP'ye yeni satır ekleyebilirdi.
fn token(text: &str) -> Option<String> {
    let fine = |c: char| c.is_ascii_alphanumeric() || "+/=-_.:@{}".contains(c);
    let text = text.trim();
    (!text.is_empty() && text.len() <= 256 && text.chars().all(fine)).then(|| text.to_owned())
}

/// Görüntünün tarifi. SDP'de hep `1` adlı ikinci bölümdür.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Video {
    pub name: String,
    /// H.264'ün numarası, ayarları ve desteklenen geri bildirimler.
    kind: u8,
    settings: Vec<(String, String)>,
    replies: Vec<(String, String)>,
    source: Option<(u32, String)>,
}
/// Aramanın bir tarafı.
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
    pub video: Option<Video>,
}
fn settings_of(part: &str, kind: &str) -> Vec<(String, String)> {
    let key = format!("a=fmtp:{kind} ");
    let line = part.lines().find_map(|l| l.strip_prefix(&key));
    let all = line.unwrap_or_default().trim().split(';');
    let all = all.filter_map(|s| s.split_once('='));
    all.map(|(k, v)| (k.into(), v.into())).collect()
}
fn source_of(part: &str) -> Option<(u32, String)> {
    let line = part.lines().find_map(|l| l.strip_prefix("a=ssrc:"))?;
    let (id, rest) = line.trim().split_once(' ')?;
    Some((id.parse().ok()?, rest.strip_prefix("cname:")?.to_owned()))
}
impl Video {
    fn from_sdp(part: &str) -> Option<Self> {
        // Reddedilen bölümün kapısı 0'dır.
        if part.starts_with("0 ") {
            return None;
        }
        let map = part.lines().find(|l| l.contains(" H264/90000"))?;
        let kind = map.strip_prefix("a=rtpmap:")?.split(' ').next()?;
        let key = format!("a=rtcp-fb:{kind} ");
        let replies = part.lines().filter_map(|l| l.strip_prefix(&key));
        let replies = replies.map(|r| r.trim().split_once(' ').unwrap_or((r.trim(), "")));
        Some(Self {
            name: "1".into(),
            kind: kind.parse().ok()?,
            settings: settings_of(part, kind),
            replies: replies.map(|(a, b)| (a.into(), b.into())).collect(),
            source: source_of(part),
        })
    }
    fn from_xml(content: &Element) -> Option<Self> {
        let description = content.get_child("description", RTP)?;
        // Turna yalnız temel profili ve parçalı paketlemeyi konuşur.
        let fits = |settings: &[(String, String)]| {
            let has = |name: &str, start: &str| {
                let mut all = settings.iter();
                all.any(|(k, v)| k == name && v.to_lowercase().starts_with(start))
            };
            has("packetization-mode", "1") && has("profile-level-id", "42")
        };
        let kinds = description.children().filter(|p| {
            p.is("payload-type", RTP)
                && p.attr("name")
                    .is_some_and(|n| n.eq_ignore_ascii_case("h264"))
        });
        let (kind, settings) = kinds
            .map(|p| (p, parameters(p)))
            .find(|(_, settings)| fits(settings))?;
        let replies = kind.children().filter(|r| r.is("rtcp-fb", FEEDBACK));
        let replies = replies.filter_map(|r| {
            let sub = r.attr("subtype").map_or(Some(String::new()), token)?;
            let it = (r.attr("type")?, sub);
            let known = [("nack", ""), ("nack", "pli"), ("ccm", "fir")];
            known
                .contains(&(it.0, &it.1))
                .then(|| (it.0.to_owned(), it.1))
        });
        Some(Self {
            name: content.attr("name")?.to_owned(),
            kind: kind.attr("id")?.parse().ok().filter(|k| *k < 128)?,
            settings,
            replies: replies.take(8).collect(),
            source: source_in(description, "goruntu"),
        })
    }
    fn lines(&self) -> Vec<String> {
        let kind = self.kind;
        let mut lines = vec![format!("a=rtpmap:{kind} H264/90000")];
        let settings = self.settings.iter().map(|(k, v)| format!("{k}={v}"));
        let settings = settings.collect::<Vec<_>>().join(";");
        lines.push(format!("a=fmtp:{kind} {settings}"));
        for (what, sub) in &self.replies {
            lines.push(format!("a=rtcp-fb:{kind} {what} {sub}").trim_end().into());
        }
        if let Some((id, name)) = &self.source {
            lines.push(format!("a=ssrc:{id} cname:{name}"));
            lines.push(format!("a=ssrc:{id} msid:goruntu {name}"));
        }
        lines
    }
}
fn parameters(kind: &Element) -> Vec<(String, String)> {
    let all = kind.children().filter(|p| p.name() == "parameter");
    all.filter_map(|p| Some((token(p.attr("name")?)?, token(p.attr("value")?)?)))
        .take(16)
        .collect()
}
fn source_in(description: &Element, name: &str) -> Option<(u32, String)> {
    let source = description.get_child("source", SOURCE)?;
    Some((source.attr("ssrc")?.parse().ok()?, name.to_owned()))
}
fn with_settings(mut kind: Element, settings: &[(String, String)]) -> Element {
    for (name, value) in settings {
        kind.append_child(element(
            "parameter",
            RTP,
            &[("name", name), ("value", value)],
        ));
    }
    kind
}
fn source_xml(id: u32, name: &str) -> Element {
    let mut source = element("source", SOURCE, &[("ssrc", &id.to_string())]);
    source.append_child(element(
        "parameter",
        SOURCE,
        &[("name", "cname"), ("value", name)],
    ));
    source
}
impl Side {
    pub fn from_sdp(sdp: &str) -> Option<Self> {
        let find = |key: &str| sdp.lines().find_map(|l| l.strip_prefix(key)).map(str::trim);
        let map = sdp.lines().find(|l| l.contains(" opus/48000"))?;
        let kind = map.strip_prefix("a=rtpmap:")?.split(' ').next()?;
        let audio = sdp.split("m=audio ").nth(1)?;
        let audio = audio.split("m=video ").next()?;
        let video = sdp.split("m=video ").nth(1);
        Some(Self {
            name: "0".into(),
            ufrag: find("a=ice-ufrag:")?.into(),
            password: find("a=ice-pwd:")?.into(),
            print: find("a=fingerprint:sha-256 ")?.into(),
            setup: find("a=setup:")?.into(),
            kind: kind.parse().ok()?,
            settings: settings_of(audio, kind),
            source: source_of(audio),
            video: video.and_then(Video::from_sdp),
        })
    }
    /// Alınmayan görüntünün bölümü yazılmaz: tek bölümde ses, numarası bildirilmese de eşleşir.
    pub fn to_sdp(&self) -> String {
        let link = |mid: &str| {
            [
                "c=IN IP4 0.0.0.0".into(),
                "a=rtcp:9 IN IP4 0.0.0.0".into(),
                format!("a=ice-ufrag:{}", self.ufrag),
                format!("a=ice-pwd:{}", self.password),
                "a=ice-options:trickle".into(),
                format!("a=fingerprint:sha-256 {}", self.print),
                format!("a=setup:{}", self.setup),
                format!("a=mid:{mid}"),
                "a=sendrecv".into(),
                "a=rtcp-mux".into(),
            ]
        };
        let group = if self.video.is_some() { "0 1" } else { "0" };
        let kind = self.kind;
        let settings = self.settings.iter().map(|(k, v)| format!("{k}={v}"));
        let settings = settings.collect::<Vec<_>>().join(";");
        let mut lines = vec![
            "v=0".into(),
            "o=- 1 1 IN IP4 0.0.0.0".into(),
            "s=-".into(),
            "t=0 0".into(),
            format!("a=group:BUNDLE {group}"),
            format!("m=audio 9 UDP/TLS/RTP/SAVPF {kind}"),
        ];
        lines.extend(link("0"));
        lines.push(format!("a=rtpmap:{kind} opus/48000/2"));
        if !settings.is_empty() {
            lines.push(format!("a=fmtp:{kind} {settings}"));
        }
        if let Some((id, name)) = &self.source {
            lines.push(format!("a=ssrc:{id} cname:{name}"));
            lines.push(format!("a=ssrc:{id} msid:ses {name}"));
        }
        if let Some(video) = &self.video {
            lines.push(format!("m=video 9 UDP/TLS/RTP/SAVPF {}", video.kind));
            lines.extend(link("1"));
            lines.extend(video.lines());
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
        let source = source_in(description, "ses");
        let mut contents = jingle.children().filter(|c| c.is("content", JINGLE));
        let video = contents.find(|c| {
            c.get_child("description", RTP)
                .is_some_and(|d| d.attr("media") == Some("video"))
        });
        Some(Self {
            name: content.attr("name")?.to_owned(),
            ufrag: token(transport.attr("ufrag")?)?,
            password: token(transport.attr("pwd")?)?,
            print: token(&print.text())?.to_uppercase(),
            setup: setup.into(),
            kind: opus.attr("id")?.parse().ok().filter(|k| *k < 128)?,
            settings: parameters(opus),
            // Kütüphane birden çok akışı ancak numaraları önceden bilinirse ayırır.
            video: video
                .and_then(Video::from_xml)
                .filter(|v| v.source.is_some() && source.is_some()),
            source,
        })
    }
    /// `jingle` içine konacak gruplama ve içerikler.
    pub fn to_xml(&self) -> Vec<Element> {
        let mut group = element("group", GROUP, &[("semantics", "BUNDLE")]);
        group.append_child(element("content", GROUP, &[("name", &self.name)]));
        if let Some(video) = &self.video {
            group.append_child(element("content", GROUP, &[("name", &video.name)]));
        }
        let id = self.kind.to_string();
        let opus = element(
            "payload-type",
            RTP,
            &[
                ("id", &id),
                ("name", "opus"),
                ("clockrate", "48000"),
                ("channels", "2"),
            ],
        );
        let mut description = element("description", RTP, &[("media", "audio")]);
        description.append_child(with_settings(opus, &self.settings));
        description.append_child(Element::bare("rtcp-mux", RTP));
        if let Some((id, name)) = &self.source {
            description.append_child(source_xml(*id, name));
        }
        let mut print = element(
            "fingerprint",
            DTLS,
            &[("hash", "sha-256"), ("setup", &self.setup)],
        );
        print.append_text(self.print.as_str());
        let mut transport = self.transport();
        transport.append_child(print);
        let mut content = self.content(&self.name);
        content.append_child(description);
        content.append_child(transport.clone());
        let mut all = vec![group, content];
        if let Some(video) = &self.video {
            let id = video.kind.to_string();
            let h264 = [
                ("id", id.as_str()),
                ("name", "H264"),
                ("clockrate", "90000"),
            ];
            let mut h264 = with_settings(element("payload-type", RTP, &h264), &video.settings);
            for (what, sub) in &video.replies {
                let mut names = vec![("type", what.as_str())];
                if !sub.is_empty() {
                    names.push(("subtype", sub));
                }
                h264.append_child(element("rtcp-fb", FEEDBACK, &names));
            }
            let mut description = element("description", RTP, &[("media", "video")]);
            description.append_child(h264);
            description.append_child(Element::bare("rtcp-mux", RTP));
            if let Some((id, name)) = &video.source {
                description.append_child(source_xml(*id, name));
            }
            let mut content = self.content(&video.name);
            content.append_child(description);
            content.append_child(transport);
            all.push(content);
        }
        all
    }
    fn transport(&self) -> Element {
        let keys = [
            ("ufrag", self.ufrag.as_str()),
            ("pwd", self.password.as_str()),
        ];
        element("transport", ICE, &keys)
    }
    fn content(&self, name: &str) -> Element {
        let names = [
            ("creator", "initiator"),
            ("name", name),
            ("senders", "both"),
        ];
        element("content", JINGLE, &names)
    }
    /// Sonradan bulunan kendi adresimiz.
    pub fn found(&self, line: &str) -> Option<Element> {
        let mut transport = self.transport();
        transport.append_child(candidate(line)?);
        let mut content = self.content(&self.name);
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
    fn video_crosses() {
        let sdp = format!(
            "{SDP}m=video 9 UDP/TLS/RTP/SAVPF 102\r\na=mid:1\r\na=rtpmap:102 H264/90000\r\n\
             a=fmtp:102 packetization-mode=1;profile-level-id=42e01f\r\na=rtcp-fb:102 nack\r\n\
             a=rtcp-fb:102 nack pli\r\na=ssrc:43 cname:turna\r\n"
        );
        let side = Side::from_sdp(&sdp).unwrap();
        assert_eq!(side.source.as_ref().unwrap().0, 42);
        let back = Side::from_xml(&jingle(&side)).unwrap();
        let video = back.video.clone().unwrap();
        assert_eq!(video.source, Some((43, "goruntu".into())));
        assert_eq!(video.replies, side.video.as_ref().unwrap().replies);
        let out = back.to_sdp();
        for line in ["BUNDLE 0 1\r\n", "a=rtcp-fb:102 nack\r\n", "a=mid:1\r\n"] {
            assert!(out.contains(line), "{line}");
        }
        assert_eq!(Side::from_sdp(&out).unwrap(), back);
        // Akış numarası bildirilmeyen veya reddedilen görüntü alınmaz, ses kalır.
        let mut silent = side.clone();
        silent.video.as_mut().unwrap().source = None;
        let back = Side::from_xml(&jingle(&silent)).unwrap();
        assert!(back.video.is_none() && back.to_sdp().contains("BUNDLE 0\r\n"));
        let refused = sdp.replace("m=video 9", "m=video 0");
        assert!(Side::from_sdp(&refused).unwrap().video.is_none());
        // Açamayacağımız H.264 türü alınmaz.
        let mut high = side.clone();
        high.video.as_mut().unwrap().settings[1].1 = "640c1f".into();
        assert!(Side::from_xml(&jingle(&high)).unwrap().video.is_none());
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
