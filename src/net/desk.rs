//! Sunucu yönetimi: üyeler, davet, parola ve hesap silme (XEP-0133, XEP-0401).
//! Sunucu bu komutları yalnız yöneticiye gösterir, yetkiyi de kendisi denetler.
use super::*;
use crate::words::say;

const COMMANDS: &str = "http://jabber.org/protocol/commands";
const ADMIN: &str = "http://jabber.org/protocol/admin";
const REGISTERED: &str = "http://jabber.org/protocol/admin#get-registered-users-list";
const ONLINE: &str = "http://jabber.org/protocol/admin#get-online-users-list";
const PASSWORD: &str = "http://jabber.org/protocol/admin#change-user-password";
const DELETE: &str = "http://jabber.org/protocol/admin#delete-user";
const INVITE: &str = "urn:xmpp:invite#create-account";

/// Sunucunun bir üyesi.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub jid: String,
    pub here: bool,
    pub me: bool,
}
pub(super) enum Task {
    Registered,
    Online,
    Invite,
    Password(BareJid, String),
    Delete(BareJid),
}
#[derive(Default)]
pub(super) struct Desk {
    /// Sunucunun bize açık komutları.
    tools: HashSet<String>,
    members: HashSet<String>,
    online: HashSet<String>,
}
impl Session {
    /// Yönetici miyiz, sunucuya sorar.
    pub(super) async fn ask_tools(&mut self, domain: Jid) {
        let query = DiscoItemsQuery {
            node: Some(COMMANDS.into()),
            rsm: None,
        };
        self.ask(Some(domain), IqRequest::Get(query.into()), Ask::Tools)
            .await;
    }
    pub(super) fn tools(&mut self, payload: Option<Element>) {
        // Yanıt gelmediyse eski bilgi kalır, sunucu yetkiyi zaten her istekte denetler.
        let Some(Ok(items)) = payload.map(DiscoItemsResult::try_from) else {
            return;
        };
        self.desk.tools = items.items.into_iter().filter_map(|i| i.node).collect();
        let has = |node: &str| self.desk.tools.contains(node);
        let admin = has(DELETE) && has(PASSWORD);
        self.emit.emit(Update::Admin(admin, has(INVITE)));
    }
    async fn run(&mut self, task: Task) {
        let (node, field) = match &task {
            Task::Registered => (REGISTERED, None),
            Task::Online => (ONLINE, None),
            Task::Invite => (INVITE, None),
            Task::Password(jid, _) => (
                PASSWORD,
                Some(Field::text_single("accountjid", jid.as_str())),
            ),
            Task::Delete(jid) => {
                let mut field = Field::text_single("accountjids", jid.as_str());
                field.type_ = FieldType::JidMulti;
                (DELETE, Some(field))
            }
        };
        let mut command = Element::builder("command", COMMANDS)
            .attr("node".try_into().unwrap(), node)
            .attr("action".try_into().unwrap(), "execute");
        // Çevrimiçi listesi kaç kişi istediğimizi sorar, formsuz yanıt vermez.
        let field = field.or_else(|| {
            matches!(task, Task::Online).then(|| Field::text_single("max_items", "all"))
        });
        if let Some(field) = field {
            let mut fields = vec![field];
            if let Task::Password(_, password) = &task {
                let mut field = Field::text_single("password", password);
                field.type_ = FieldType::TextPrivate;
                fields.push(field);
            }
            let form = DataForm::new(DataFormType::Submit, ADMIN, fields);
            command = command.append(Element::from(form));
        }
        let Ok(domain) = Jid::new(self.me.domain().as_str()) else {
            return;
        };
        let request = IqRequest::Set(command.build());
        self.ask(Some(domain), request, Ask::Run(task)).await;
    }
    pub(super) async fn open_desk(&mut self) {
        for (node, task) in [(REGISTERED, Task::Registered), (ONLINE, Task::Online)] {
            if self.desk.tools.contains(node) {
                self.run(task).await;
            }
        }
    }
    pub(super) async fn invite_member(&mut self) {
        self.run(Task::Invite).await;
    }
    /// Üyeye rastgele bir parola verir. Yöneticiye gösterilir, saklanmaz.
    pub(super) async fn reset_password(&mut self, who: BareJid) {
        if who != self.me {
            let password = [&random()[..5], &random()[..5], &random()[..5]].join("-");
            self.run(Task::Password(who, password)).await;
        }
    }
    pub(super) async fn delete_member(&mut self, who: BareJid) {
        if who != self.me {
            self.run(Task::Delete(who)).await;
        }
    }
    pub(super) fn ran(&mut self, task: Task, payload: Option<Element>) {
        let done = payload.filter(finished);
        let list = |var| {
            let all = done.iter().flat_map(|p| values(p, var));
            all.filter_map(|j| address(&j))
                .map(|j| j.to_string())
                .collect::<HashSet<_>>()
        };
        match task {
            _ if done.is_none() => self
                .emit
                .failed("Sunucu isteği kabul etmedi. Yönetici yetkin kalkmış olabilir."),
            Task::Registered => {
                self.desk.members = list("registereduserjids");
                self.show_desk();
            }
            Task::Online => {
                self.desk.online = list("onlineuserjids");
                self.show_desk();
            }
            Task::Invite => {
                let link = done.iter().flat_map(|p| values(p, "uri")).next();
                match link {
                    Some(link) => self.emit.emit(Update::Invitation(link)),
                    None => self.emit.failed("Sunucu davet bağlantısı vermedi."),
                }
            }
            Task::Password(who, password) => {
                self.emit.emit(Update::Password(who.to_string(), password))
            }
            Task::Delete(who) => {
                let id = who.to_string();
                self.desk.members.remove(&id);
                self.desk.online.remove(&id);
                self.show_desk();
                self.emit
                    .emit(Update::Notice(say!("{} hesabı silindi.", id)));
            }
        }
    }
    fn show_desk(&self) {
        let all = self.desk.members.union(&self.desk.online);
        let mut all = all
            .map(|jid| Member {
                here: self.desk.online.contains(jid),
                me: *jid == self.me.to_string(),
                jid: jid.clone(),
            })
            .collect::<Vec<_>>();
        all.sort_by(|a, b| a.jid.cmp(&b.jid));
        self.emit.emit(Update::Members(all));
    }
}
/// Komut bitti ve hata notu yok. Prosody hatayı da başarılı yanıt içinde yollar.
fn finished(command: &Element) -> bool {
    command.attr("status") == Some("completed")
        && !command
            .children()
            .any(|c| c.name() == "note" && c.attr("type") == Some("error"))
}
fn values(command: &Element, var: &str) -> Vec<String> {
    let form = command.children().find(|c| c.is("x", ns::DATA_FORMS));
    let form = form.and_then(|f| DataForm::try_from(f.clone()).ok());
    let fields = form.into_iter().flat_map(|f| f.fields);
    fields
        .filter(|f| f.var.as_deref() == Some(var))
        .flat_map(|f| f.values)
        .collect()
}
