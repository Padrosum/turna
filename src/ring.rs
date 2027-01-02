//! Aramanın arayüz tarafı.
use crate::words::tr;
use crate::{
    State, Turna,
    net::{Cmd, Stage, address},
    people, system,
    voice::clock,
};

impl State {
    /// Açık sohbetteki kişiyi arar. Mikrofon izni ilk aramada sorulur.
    pub fn dial(&mut self, w: &Turna, video: bool) {
        let Some(to) = address(&w.get_active()) else {
            return;
        };
        if !self.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
        } else if self.call.is_some() {
            w.set_info("Önce süren aramayı bitir.".into());
        } else {
            let then = if video { Cmd::Watch(to) } else { Cmd::Call(to) };
            self.want_mic(w, then);
        }
    }
    /// Yanıtlar. Görüntülü aramada `video`, kameranın da açılacağını söyler.
    pub fn pick_up(&mut self, w: &Turna, video: bool) {
        if self
            .call
            .as_ref()
            .is_some_and(|c| c.stage == Stage::Incoming)
        {
            self.want_mic(
                w,
                if video {
                    Cmd::Camera(true)
                } else {
                    Cmd::PickUp
                },
            );
        }
    }
    /// Süren aramada kamerayı açar veya kapatır.
    pub fn camera(&mut self, w: &Turna, on: bool) {
        if on {
            self.want_mic(w, Cmd::Camera(true));
        } else {
            self.send(w, Cmd::Camera(false));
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
        let camera = matches!(then, Cmd::Watch(_) | Cmd::Camera(true));
        self.wanted = Some(then);
        system::allow_mic(&app, camera);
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
        let video = self.call.as_ref().is_some_and(|c| c.lens.is_some());
        self.pick_up(w, video);
    }
    /// Görüntülü aramanın iki görüntüsü.
    pub fn show_faces(&self, w: &Turna) {
        let lens = self.call.as_ref().and_then(|c| c.lens.as_ref());
        let (own, theirs) = lens.map(|l| l.faces()).unwrap_or_default();
        let image = |p: Option<_>| p.map(slint::Image::from_rgb8).unwrap_or_default();
        w.set_call_own(image(own));
        w.set_call_theirs(image(theirs));
        w.set_call_camera(lens.is_some_and(|l| l.on()));
        w.set_call_video(lens.is_some());
    }
    pub fn show_call(&self, w: &Turna) {
        let Some(call) = &self.call else {
            w.set_call_stage(0);
            w.set_call_loud(false);
            w.set_call_small(false);
            self.show_faces(w);
            return;
        };
        // Görüntülü konuşurken telefon kulakta değil, elde durur.
        #[cfg(target_os = "android")]
        if call.lens.is_some() && call.stage != Stage::Incoming && w.get_call_stage() < 2 {
            w.set_call_loud(true);
            system::loud(true);
        }
        self.show_faces(w);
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
                (Stage::Calling, _) => tr("Aranıyor…").into(),
                (Stage::Ringing, _) => tr("Çalıyor…").into(),
                (Stage::Incoming, _) if call.lens.is_some() => tr("Görüntülü arıyor").into(),
                (Stage::Incoming, _) => tr("Seni arıyor").into(),
                (Stage::Weak, _) => tr("Bağlantı koptu, bekleniyor…").into(),
                (_, Some(since)) => clock(since.elapsed().as_millis() as i64),
                _ => tr("Bağlanıyor…").to_owned(),
            }
            .into(),
        );
    }
}
