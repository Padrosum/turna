//! Yanıtlama, düzenleme ve "yazıyor" bilgisinin arayüz tarafı.
use crate::words::{say, tr};
use crate::{
    State, Turna,
    net::{Cmd, address},
};
use std::time::{Duration, Instant};

/// Bu kadar süre yazılmazsa "yazıyor" geri çekilir.
const IDLE: Duration = Duration::from_secs(5);
/// Durduğunu söylemeyen uygulama için.
const STALE: Duration = Duration::from_secs(30);

impl State {
    /// Yazı kutusunu kullanıcı değil Turna değiştirdiyse Android klavyesi yenilenir.
    /// Kısa bekleme, Slint'in yeni metni klavyeye önce iletmesi içindir.
    pub fn rewrite(&self, w: &Turna, text: &str) {
        w.set_draft(text.into());
        #[cfg(target_os = "android")]
        if let Some(app) = self.voice.app.clone() {
            slint::Timer::single_shot(Duration::from_millis(40), move || {
                crate::system::reset_keyboard(&app)
            });
        }
    }
    fn quiet_send(&self, cmd: Cmd) {
        if let Some(out) = &self.out {
            let _ = out.try_send(cmd);
        }
    }
    /// Klavyeye her dokunuşta çağrılır, sunucuya yalnız başlangıcı gider.
    pub fn typed(&mut self, w: &Turna) {
        let chat = w.get_active().to_string();
        if !w.get_telling() || !self.linked {
            return;
        }
        match &mut self.composing {
            Some((to, at)) if *to == chat => *at = Instant::now(),
            _ => {
                self.hush();
                if let Some(jid) = address(&chat) {
                    self.quiet_send(Cmd::Typing(jid, true));
                    self.composing = Some((chat, Instant::now()));
                }
            }
        }
        self.pulse(w);
    }
    pub fn hush(&mut self) {
        if let Some((chat, _)) = self.composing.take()
            && self.linked
            && let Some(jid) = address(&chat)
        {
            self.quiet_send(Cmd::Typing(jid, false));
        }
    }
    /// Süresi dolan "yazıyor" bilgilerini kaldırır. Ekran değişecekse `true`.
    pub fn typing_tick(&mut self, w: &Turna) -> bool {
        if matches!(&self.composing, Some((_, at)) if at.elapsed() > IDLE) {
            self.hush();
        }
        let mut changed = false;
        for c in &mut self.chats {
            let before = c.typing.len();
            c.typing.retain(|(_, at)| at.elapsed() < STALE);
            changed |= c.typing.len() != before;
        }
        self.pulse(w);
        changed
    }
    /// Saniyelik denetim yalnız gerektiğinde çalışır.
    pub fn pulse(&self, w: &Turna) {
        let heard = self.chats.iter().any(|c| !c.typing.is_empty());
        w.set_pulse(heard || self.composing.is_some());
    }
    pub fn typing(&mut self, chat: &str, sender: &str, on: bool) {
        if let Some(c) = self.chats.iter_mut().find(|c| c.id == chat) {
            c.typing.retain(|(who, _)| who != sender);
            if on {
                c.typing.push((sender.into(), Instant::now()));
            }
        }
    }
    /// Yanıtlanacak veya düzenlenecek mesajı yazı kutusuna bağlar.
    pub fn begin_about(&mut self, w: &Turna, uid: i32, edit: bool) {
        self.drop_about(w);
        let chat = w.get_active();
        let Some(c) = self.chats.iter().find(|c| c.id == chat.as_str()) else {
            return;
        };
        let Some(line) = c.lines.iter().find(|l| l.uid == uid && !l.gone) else {
            return;
        };
        let who = if line.own {
            tr("kendine").into()
        } else if line.sender.is_empty() {
            c.title()
        } else {
            line.sender.clone()
        };
        let text = if line.link.is_empty() {
            line.text.lines().next().unwrap_or_default()
        } else {
            crate::photo::label(&line.link)
        };
        w.set_about_text(text.into());
        w.set_about_title(if edit {
            tr("Mesajı düzenle").into()
        } else {
            say!("Yanıt: {}", who).into()
        });
        w.set_info("".into());
        w.set_about_edit(edit);
        if edit {
            self.kept = w.get_draft().into();
            self.rewrite(w, &line.text);
        }
        w.set_about(uid);
    }
    /// Yanıtı veya düzenlemeyi bırakır. Düzenlemeden önceki taslak geri gelir.
    pub fn drop_about(&mut self, w: &Turna) {
        if w.get_about() != 0 && w.get_about_edit() {
            let kept = std::mem::take(&mut self.kept);
            self.rewrite(w, &kept);
        }
        w.set_about(0);
        w.set_about_edit(false);
    }
}
impl crate::Chat {
    /// "Efe yazıyor…", kişi sohbetinde yalnız "yazıyor…".
    pub fn typers(&self) -> Option<String> {
        let names = self.typing.iter().map(|(who, _)| who.as_str());
        let names = names.filter(|n| !n.is_empty()).collect::<Vec<_>>();
        match (self.typing.len(), names.len()) {
            (0, _) => None,
            (_, 0) => Some(tr("yazıyor…").into()),
            (_, 1..=2) => Some(say!("{} yazıyor…", names.join(", "))),
            (_, n) => Some(say!("{} kişi yazıyor…", n)),
        }
    }
}
