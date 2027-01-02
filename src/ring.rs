//! Sesli aramanın arayüz tarafı.
use crate::{
    State, Turna,
    net::{Cmd, Stage, address},
    people, system,
    voice::clock,
};

impl State {
    /// Açık sohbetteki kişiyi arar. Mikrofon izni ilk aramada sorulur.
    pub fn dial(&mut self, w: &Turna) {
        let Some(to) = address(&w.get_active()) else {
            return;
        };
        if !self.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
        } else if self.call.is_some() {
            w.set_info("Önce süren aramayı bitir.".into());
        } else {
            self.want_mic(w, Cmd::Call(to));
        }
    }
    pub fn pick_up(&mut self, w: &Turna) {
        if self
            .call
            .as_ref()
            .is_some_and(|c| c.stage == Stage::Incoming)
        {
            self.want_mic(w, Cmd::PickUp);
        }
    }
    fn want_mic(&mut self, w: &Turna, then: Cmd) {
        let Some(app) = self.voice.app.clone() else {
            return;
        };
        w.set_info("".into());
        // Kayıt ve çalma aramanın sesine karışmaz, kaydın taslağı durur.
        self.record_stop(w);
        self.voice.hush();
        self.wanted = Some(then);
        system::allow_mic(&app);
    }
    pub fn mic_answer(&mut self, w: &Turna, allowed: bool) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        if allowed {
            self.send(w, wanted);
        } else {
            w.set_info("Arama için telefon ayarlarından Turna'ya mikrofon izni ver.".into());
        }
    }
    /// Bildirimdeki "Yanıtla", arama bu arada bittiyse yalnız sohbeti açar.
    pub fn picked(&mut self, w: &Turna, chat: &str) {
        self.select(w, chat);
        self.pick_up(w);
    }
    pub fn show_call(&self, w: &Turna) {
        let Some(call) = &self.call else {
            w.set_call_stage(0);
            w.set_call_loud(false);
            return;
        };
        let chat = self.chats.iter().find(|c| c.id == call.chat);
        w.set_call_chat(call.chat.as_str().into());
        w.set_call_title(call.title.as_str().into());
        w.set_call_initial(people::initial(&call.title).into());
        w.set_call_face(people::image(&chat.and_then(|c| c.face.clone())));
        w.set_call_muted(call.muted);
        w.set_call_stage(match call.stage {
            Stage::Incoming => 1,
            Stage::Live => 3,
            _ => 2,
        });
        w.set_call_text(
            match (call.stage, call.since) {
                (Stage::Calling, _) => "Aranıyor…".into(),
                (Stage::Ringing, _) => "Çalıyor…".into(),
                (Stage::Incoming, _) => "Seni arıyor".into(),
                (Stage::Weak, _) => "Bağlantı koptu, bekleniyor…".into(),
                (_, Some(since)) => clock(since.elapsed().as_millis() as i64),
                _ => "Bağlanıyor…".to_owned(),
            }
            .into(),
        );
    }
}
