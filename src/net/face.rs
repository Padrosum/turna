//! Profil fotoğrafları (XEP-0084). Kişi listesindekiler görür.
use super::*;
use tokio_xmpp::parsers::avatar::{Data, Info, Metadata};

/// Kabul edilen en büyük fotoğraf, bayt olarak.
const MOST: usize = 300_000;
const OWNER_NODE: &str = "http://jabber.org/protocol/pubsub#node_config";

/// Fotoğrafın kimliği, içeriğinin SHA-1 özetidir.
fn digest(data: &[u8]) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, data);
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn shelf_key(id: &str) -> String {
    format!("profil:{id}")
}
fn first(payload: Option<Element>) -> Option<pubsub::Items> {
    match pubsub::PubSub::try_from(payload?) {
        Ok(pubsub::PubSub::Items(items)) => Some(items),
        _ => None,
    }
}

impl Session {
    /// Fotoğrafı oturumda bir kez sorar. Sonraki değişiklikleri sunucu bildirir.
    pub(super) async fn ask_face(&mut self, jid: BareJid) {
        let chat = jid.to_string();
        if self.faced.insert(chat.clone()) {
            let items = pubsub::PubSub::Items(pubsub::Items::new(ns::AVATAR_METADATA));
            let to = (jid != self.me).then(|| jid.into());
            self.ask(to, IqRequest::Get(items.into()), Ask::Face(chat))
                .await;
        }
    }
    pub(super) async fn ask_faces(&mut self) {
        let listed = self.metas.iter().filter(|(_, m)| m.listed && !m.waiting);
        let listed = listed.filter_map(|(c, _)| address(c)).collect::<Vec<_>>();
        self.ask_face(self.me.clone()).await;
        for jid in listed {
            self.ask_face(jid).await;
        }
    }
    /// Sorgunun yanıtı. Hata, fotoğrafın silindiği anlamına gelmez.
    pub(super) async fn face_answer(&mut self, chat: String, payload: Option<Element>) {
        if let Some(items) = first(payload) {
            let item = items.items.into_iter().next().and_then(|i| i.payload);
            self.face_news(chat, item).await;
        }
    }
    /// Kişinin güncel fotoğrafının bilgisi.
    pub(super) async fn face_news(&mut self, chat: String, item: Option<Element>) {
        let known = self.metas.get(&chat).is_some_and(|m| m.listed);
        if !known && chat != self.me.to_string() {
            return;
        }
        let Some(Ok(meta)) = item.map(Metadata::try_from) else {
            return;
        };
        if meta.infos.is_empty() {
            return self.set_face(&chat, None);
        }
        let usable = |i: &Info| i.url.is_none() && i.bytes as usize <= MOST;
        let Some(info) = meta.infos.into_iter().find(usable) else {
            return;
        };
        let id = info.id.to_hex();
        if self.faces.get(&chat) == Some(&id) {
            return;
        }
        self.faces.insert(chat.clone(), id.clone());
        let mut items = pubsub::Items::new(ns::AVATAR_DATA);
        items.items.push(pubsub::Item {
            id: Some(ItemId(id.clone())),
            publisher: None,
            payload: None,
        });
        let items = pubsub::PubSub::Items(items);
        let to = address(&chat).filter(|j| *j != self.me).map(Jid::from);
        self.ask(to, IqRequest::Get(items.into()), Ask::FaceData(chat, id))
            .await;
    }
    pub(super) fn face_data(&mut self, chat: String, id: String, payload: Option<Element>) {
        // Bu arada yeni bir fotoğraf konmuş olabilir.
        if self.faces.get(&chat) != Some(&id) {
            return;
        }
        let data = first(payload).and_then(|items| items.items.into_iter().next()?.payload);
        let data = data.and_then(|p| Data::try_from(p).ok()).map(|d| d.data);
        match data.filter(|d| d.len() <= MOST && digest(d) == id) {
            Some(data) => self.set_face(&chat, Some(data)),
            None => {
                self.faces.remove(&chat);
            }
        }
    }
    /// Fotoğrafı gösterir ve şifreli saklar. Açılamayan görsel eskisini bozmaz.
    fn set_face(&mut self, chat: &str, data: Option<Vec<u8>>) {
        let face = match &data {
            Some(data) => match photo::face(data) {
                Ok(face) => Some(face),
                Err(_) => return,
            },
            None => None,
        };
        let id = data.as_deref().map(digest).unwrap_or_default();
        let old = self.metas.get(chat).map(|m| m.face.clone());
        let old = old.unwrap_or_default();
        if old != id {
            self.meta(chat).face = id.clone();
            let used = self.metas.values().any(|m| m.face == old);
            if let Some(shelf) = self.shelf.as_ref().filter(|_| !old.is_empty() && !used) {
                shelf.remove(&shelf_key(&old));
            }
        }
        if let (Some(shelf), Some(data)) = (&self.shelf, &data) {
            shelf.put(&shelf_key(&id), data);
        }
        if id.is_empty() {
            self.faces.remove(chat);
        } else {
            self.faces.insert(chat.into(), id);
        }
        self.emit.emit(Update::Face(chat.into(), face));
    }
    /// Listeden çıkan kişinin fotoğrafı cihazda kalmaz.
    pub(super) fn drop_face(&mut self, chat: &str) {
        self.faced.remove(chat);
        if self.metas.get(chat).is_some_and(|m| !m.face.is_empty()) {
            self.set_face(chat, None);
        }
    }
    /// Saklanan fotoğrafı bağlantı olmadan gösterir.
    pub(super) fn recall_face(&mut self, chat: &str, id: &str) {
        let data = self.shelf.as_ref().and_then(|s| s.get(&shelf_key(id)));
        if let Some(Ok(face)) = data.map(|d| photo::face(&d)) {
            self.faces.insert(chat.into(), id.into());
            self.emit.emit(Update::Face(chat.into(), Some(face)));
        }
    }
    /// Seçilen görseli küçültür, boşsa fotoğrafı kaldırır.
    pub(super) async fn pick_face(&mut self, data: Option<Vec<u8>>) {
        let Some(data) = data else {
            return self.publish_face(vec![], true, false).await;
        };
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let _ = inner.send(Inner::Portrait(photo::portrait(&data).ok()));
        });
    }
    /// Önce görsel, sonra bilgisi yayımlanır. Boş veri fotoğrafı kaldırır.
    pub(super) async fn publish_face(&mut self, data: Vec<u8>, info: bool, last: bool) {
        let id = digest(&data);
        let (node, payload): (_, Element) = if !info {
            (ns::AVATAR_DATA, Data { data: data.clone() }.into())
        } else {
            let infos = (!data.is_empty()).then(|| Info {
                bytes: data.len() as u32,
                width: Some(photo::FACE as u16),
                height: Some(photo::FACE as u16),
                id: id.parse().unwrap(),
                type_: "image/jpeg".into(),
                url: None,
            });
            let infos = infos.into_iter().collect();
            (ns::AVATAR_METADATA, Metadata { infos }.into())
        };
        if last {
            // Kayıt başka bir uygulamada farklı erişimle açılmış.
            let access = Field::text_single("pubsub#access_model", "presence");
            let form = DataForm::new(DataFormType::Submit, OWNER_NODE, vec![access]);
            let configure = Element::builder("configure", ns::PUBSUB_OWNER)
                .attr("node".try_into().unwrap(), node)
                .append(Element::from(form));
            let configure = Element::builder("pubsub", ns::PUBSUB_OWNER).append(configure);
            self.ask(None, IqRequest::Set(configure.build()), Ask::Ignore)
                .await;
        }
        let request = publish(node, id, payload, (!last).then_some("presence"));
        self.ask(None, request, Ask::Portrait(data, info, last))
            .await;
    }
    pub(super) async fn face_published(
        &mut self,
        data: Vec<u8>,
        info: bool,
        last: bool,
        failed: bool,
    ) {
        match (failed, info) {
            (true, _) if !last => self.publish_face(data, info, true).await,
            (true, _) => self
                .emit
                .failed("Sunucun profil fotoğrafını kaydetmedi. Tekrar dene."),
            (false, false) => self.publish_face(data, true, false).await,
            (false, true) => {
                let me = self.me.to_string();
                let text = if data.is_empty() {
                    "Profil fotoğrafın kaldırıldı."
                } else {
                    "Profil fotoğrafın güncellendi."
                };
                self.set_face(&me, (!data.is_empty()).then_some(data));
                self.emit.emit(Update::Notice(text.into()));
            }
        }
    }
}
