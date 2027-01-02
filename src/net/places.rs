//! Açık gruplar: federasyonun ortak dizini (XEP-0433) ve kendi sunucumuz.
use super::*;

/// Grupların kendilerinin kaydolduğu bağımsız dizin. Sorguyu sunucumuz iletir.
const DIRECTORY: &str = "api@search.jabber.network";
const SEARCH: &str = "urn:xmpp:channel-search:0:search";
const PARAMS: &str = "urn:xmpp:channel-search:0:search-params";
const ORDER: &str = "{urn:xmpp:channel-search:0:order}nusers";
const RSM: &str = "http://jabber.org/protocol/rsm";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub jid: String,
    pub name: String,
    pub about: String,
    pub language: String,
    /// Yaklaşık kişi sayısı, bilinmiyorsa boş.
    pub people: Option<u32>,
    /// Kendi sunucumuzda.
    pub near: bool,
}
impl Session {
    /// Dizinde arar. `after` önceki sayfanın sonudur, boşsa baştan başlar.
    pub(super) async fn seek_places(&mut self, query: String, after: String) {
        if after.is_empty()
            && let Some(Ok(host)) = self.conference.as_deref().map(Jid::new)
        {
            let items = DiscoItemsQuery {
                node: None,
                rsm: None,
            };
            let ask = Ask::Near(query.clone());
            self.ask(Some(host), IqRequest::Get(items.into()), ask)
                .await;
        }
        let tag = |name: &str, text: &str| Element::builder(name, RSM).append(text).build();
        let mut set = Element::builder("set", RSM).append(tag("max", "30"));
        if !after.is_empty() {
            set = set.append(tag("after", &after));
        }
        let mut fields = vec![
            Field::text_single("key", ORDER),
            Field::text_single("types", "xep-0045"),
        ];
        fields.push(if query.is_empty() {
            Field::text_single("all", "true")
        } else {
            Field::text_single("q", &query)
        });
        let form = DataForm::new(DataFormType::Submit, PARAMS, fields);
        let search = Element::builder("search", SEARCH)
            .append(set)
            .append(Element::from(form));
        let request = IqRequest::Get(search.build());
        let ask = Ask::Places(query, !after.is_empty());
        self.ask(Jid::new(DIRECTORY).ok(), request, ask).await;
    }
    pub(super) fn places(&self, query: String, more: bool, payload: Option<Element>) {
        let found = payload.map(|p| page(&p));
        self.emit.emit(Update::Places(query, found, more));
    }
    /// Sunucumuzun listelediği gruplar. Gizli gruplar burada görünmez.
    pub(super) fn near(&self, query: String, payload: Option<Element>) {
        let Some(Ok(items)) = payload.map(DiscoItemsResult::try_from) else {
            return;
        };
        let wanted = fold(&query);
        let all = items.items.into_iter().filter_map(|i| {
            let jid = address(i.jid.as_str())?.to_string();
            let name = i.name.unwrap_or_default();
            let hit = fold(&name).contains(&wanted) || jid.contains(&wanted);
            hit.then(|| Place {
                name: title(&name, &jid),
                jid,
                near: true,
                ..Default::default()
            })
        });
        let all = all.take(50).collect::<Vec<_>>();
        if !all.is_empty() {
            self.emit.emit(Update::Near(query, all));
        }
    }
}
/// Gruptan özel yazanın adının sonu. Saklanan mesajda iki dilden biri olabilir.
const PRIVATE: &str = " · yalnızca sana";
impl Session {
    /// Mesaj bildirim göstersin mi. Açık grupta yalnız adımız geçince gösterir.
    pub(super) fn loud(&self, a: &Arrival, text: &str) -> bool {
        let open = self.metas.get(&a.chat).is_some_and(|m| m.open);
        let room = address(&a.chat).and_then(|j| self.rooms.get(&j));
        let private = [PRIVATE, " · only to you"]
            .iter()
            .any(|s| a.sender.ends_with(s));
        !open || private || room.is_none_or(|r| calls(text, &r.nick))
    }
}
fn title(name: &str, jid: &str) -> String {
    let name = tidy(name, 80);
    if name.is_empty() {
        jid.split('@').next().unwrap_or_default().into()
    } else {
        name
    }
}
/// Yabancıların yazdığı metin: tek satır ve sınırlı uzunluk.
fn tidy(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.chars().filter(|c| !c.is_control());
    text.take(max).collect()
}
/// Sonuç sayfası ve varsa sonraki sayfanın başlangıcı.
fn page(result: &Element) -> (Vec<Place>, String) {
    let text = |e: &Element, name: &str| {
        let found = e.children().find(|c| c.name() == name);
        found.map(|c| c.text()).unwrap_or_default()
    };
    let items = result.children().filter(|c| c.name() == "item");
    let mut count = 0;
    let places = items
        .inspect(|_| count += 1)
        .filter(|i| i.children().any(|c| c.name() == "is-open"))
        .filter_map(|i| {
            let jid = address(i.attr("address")?)?.to_string();
            Some(Place {
                name: title(&text(i, "name"), &jid),
                about: tidy(&text(i, "description"), 600),
                language: tidy(&text(i, "language"), 12),
                people: text(i, "nusers").trim().parse().ok(),
                near: false,
                jid,
            })
        })
        .collect();
    let set = result.children().find(|c| c.is("set", RSM));
    let last = set.map(|s| text(s, "last")).unwrap_or_default();
    (places, if count < 30 { String::new() } else { last })
}
/// Metinde adımız ayrı bir sözcük olarak geçiyor mu.
fn calls(text: &str, nick: &str) -> bool {
    let (text, nick) = (fold(text), fold(nick));
    if nick.is_empty() {
        return false;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(&nick).any(|(at, hit)| {
        edge(text[..at].chars().next_back()) && edge(text[at + hit.len()..].chars().next())
    })
}

#[test]
fn directory_pages_are_read() {
    let xml = "<result xmlns='urn:xmpp:channel-search:0:search'>\
        <item address='kus@gruplar.ornek.org'><name>Kuş\n gözlemi</name><nusers>12</nusers>\
        <description>Turnalar</description><language>tr</language><is-open/></item>\
        <item address='kapali@gruplar.ornek.org'><nusers>3</nusers></item>\
        <item address='@@'><is-open/></item>\
        <item address='adsiz@gruplar.ornek.org'><is-open/></item>\
        <set xmlns='http://jabber.org/protocol/rsm'><last>12.5</last></set></result>";
    let (all, last) = page(&xml.parse().unwrap());
    assert_eq!(all.len(), 2);
    assert_eq!(
        (all[0].name.as_str(), all[0].people),
        ("Kuş gözlemi", Some(12))
    );
    assert_eq!((all[1].name.as_str(), all[1].people), ("adsiz", None));
    assert_eq!(last, "");
}
#[test]
fn only_own_name_calls() {
    assert!(calls("deniz: bakar mısın", "Deniz"));
    assert!(calls("selam DENİZ!", "deniz"));
    assert!(!calls("denizde yüzdük", "deniz"));
    assert!(!calls("selam", ""));
}
