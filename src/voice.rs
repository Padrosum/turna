//! Sesli mesajın kaydı, ön dinlemesi ve çalınması.
use crate::words::{say, tr};
use crate::{State, Turna, address, net::Cmd, net::Sound, system, update::Platform};
use std::time::{Duration, Instant};

/// İşletim sisteminin ses katmanından gelen haber.
pub enum Audio {
    Started,
    Taken(Vec<u8>),
    Failed(&'static str),
    /// Çalma numarası ve biliniyorsa milisaniye olarak süre.
    Playing(u32, i64),
    Ended(u32, Result<(), &'static str>),
}
/// Henüz gönderilmemiş kaydın çalınırken kullanılan adı.
const DRAFT: &str = "taslak";
const LONGEST: Duration = Duration::from_secs(600);
const SHORTEST: i64 = 700;

#[derive(Default)]
pub struct Voice {
    pub app: Option<Platform>,
    /// Kaydın gideceği sohbet. Boşsa kayıt yok.
    chat: String,
    since: Option<Instant>,
    take: Option<Sound>,
    /// Kayıt sürerken Gönder'e basıldı.
    send: bool,
    /// İnince çalınacak bağlantı.
    pub wanted: String,
    /// Çalınan veya duraklatılan ses.
    url: String,
    run: u32,
    active: bool,
    from: Option<Instant>,
    base: i64,
    total: i64,
}
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}
/// MP4 başlığındaki süre, milisaniye.
pub fn length(data: &[u8]) -> Option<i64> {
    let at = data.windows(4).position(|w| w == b"mvhd")? + 4;
    let long = *data.get(at)? == 1;
    let read = |from: usize, size: usize| {
        let bytes = data.get(at + from..at + from + size)?;
        Some(bytes.iter().fold(0u64, |n, b| n << 8 | *b as u64))
    };
    let (scale, time) = if long {
        (read(20, 4)?, read(24, 8)?)
    } else {
        (read(12, 4)?, read(16, 4)?)
    };
    i64::try_from(time.checked_mul(1000)?.checked_div(scale)?).ok()
}
impl Voice {
    fn position(&self) -> i64 {
        let run = self.from.map_or(0, |f| f.elapsed().as_millis() as i64);
        let at = self.base + run;
        if self.total > 0 {
            at.min(self.total)
        } else {
            at
        }
    }
    fn stop(&mut self) {
        if let Some(app) = self.app.as_ref().filter(|_| self.active) {
            system::play_stop(app);
        }
        self.active = false;
        self.from = None;
        self.url.clear();
        self.base = 0;
    }
    /// Arama başlarken çalan ses susar.
    pub fn hush(&mut self) {
        self.wanted.clear();
        self.stop();
    }
    /// Ses silindiyse veya oturum kapandıysa çalmayı bırakır.
    pub fn forget(&mut self, url: &str) {
        if self.url == url {
            self.stop();
        }
    }
    fn play(&mut self, url: &str, data: Sound) {
        let Some(app) = self.app.clone() else { return };
        if self.url != url {
            self.stop();
            self.url = url.into();
            self.total = length(&data).unwrap_or(0);
        }
        self.run += 1;
        self.active = true;
        self.from = None;
        system::play(&app, self.run, data, self.base);
    }
    /// Çalınanı duraklatır. Duraklatılacak bir şey yoksa `false`.
    fn pause(&mut self, url: &str) -> bool {
        if self.url != url || !self.active {
            return false;
        }
        self.base = self.position();
        self.active = false;
        self.from = None;
        if let Some(app) = &self.app {
            system::play_stop(app);
        }
        true
    }
    pub fn drop_take(&mut self) {
        if let Some(app) = self.app.as_ref().filter(|_| self.recording()) {
            system::record_stop(app, false);
        }
        self.forget(DRAFT);
        self.chat.clear();
        self.take = None;
        self.since = None;
        self.send = false;
    }
    fn recording(&self) -> bool {
        !self.chat.is_empty() && self.take.is_none()
    }
    /// Oturum kapanır veya ekran yok olurken her şeyi durdurur.
    pub fn end(&mut self) {
        self.stop();
        self.drop_take();
        self.wanted.clear();
    }
    fn finish(&mut self) {
        if let Some(app) = self.app.as_ref().filter(|_| self.recording()) {
            system::record_stop(app, true);
        }
    }
    /// Sayaçları ve çubukları günceller.
    pub fn show(&mut self, w: &Turna) {
        w.set_record_for(self.chat.as_str().into());
        w.set_recording(match (&self.take, self.recording()) {
            (Some(_), _) => 2,
            (None, recording) => recording as i32,
        });
        w.set_record_live(self.since.is_some());
        if self.since.is_some_and(|s| s.elapsed() >= LONGEST) {
            self.since = None;
            self.finish();
        }
        w.set_record_text(
            match (&self.take, self.since) {
                (Some(take), _) => clock(length(take).unwrap_or(0)),
                (None, Some(since)) => clock(since.elapsed().as_millis() as i64),
                (None, None) => tr("Hazırlanıyor…").into(),
            }
            .into(),
        );
        w.set_playing(self.url.as_str().into());
        w.set_playing_active(self.active);
        let at = self.position();
        w.set_voice_at(if self.total > 0 {
            at as f32 / self.total as f32
        } else {
            0.0
        });
        w.set_voice_text(
            if self.total > 0 {
                format!("{} / {}", clock(at), clock(self.total))
            } else {
                clock(at)
            }
            .into(),
        );
    }
}
impl State {
    pub fn record(&mut self, w: &Turna) {
        if !self.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
        } else if self.call.is_some() {
            w.set_info("Arama sürerken sesli mesaj kaydedilemez.".into());
        } else if !self.voice.chat.is_empty() {
            let name = self.chat(&self.voice.chat.clone()).title().to_owned();
            w.set_info(say!("Önce {} sohbetindeki kaydı gönder veya sil.", name).into());
        } else if let Some(app) = self.voice.app.clone() {
            w.set_info("".into());
            self.voice.stop();
            self.voice.chat = w.get_active().into();
            system::record(&app);
        }
        self.voice.show(w);
    }
    pub fn record_stop(&mut self, w: &Turna) {
        self.voice.finish();
        self.voice.show(w);
    }
    pub fn record_send(&mut self, w: &Turna) {
        let Some(take) = self.voice.take.clone() else {
            self.voice.send = true;
            return self.record_stop(w);
        };
        if w.get_sending() {
            return;
        }
        if !self.linked {
            w.set_info("Bağlantı yok. Bağlanınca tekrar dene.".into());
            return;
        }
        self.voice.forget(DRAFT);
        if let Some(to) = address(&self.voice.chat)
            && self.send(w, Cmd::Voice(to, take))
        {
            w.set_sending(true);
        }
        self.voice.show(w);
    }
    pub fn listen(&mut self, w: &Turna, url: &str) {
        if self.call.is_some() {
            w.set_info("Arama bitince dinleyebilirsin.".into());
            return;
        }
        if !self.voice.pause(url) {
            let draft = url == DRAFT;
            let sound = self.sound(url);
            if let Some(data) = self.voice.take.clone().filter(|_| draft).or(sound) {
                self.voice.wanted.clear();
                self.voice.play(url, data);
            } else if !draft {
                self.voice.stop();
                self.voice.wanted = url.into();
                self.fetch(w, url);
            }
        }
        self.voice.show(w);
    }
    /// Kaydedilen ses sunucuya ulaştıysa taslağı kapatır, beklenen ses indiyse çalar.
    pub fn voice_ready(&mut self, url: &str, sound: &Sound) {
        let sent = self.voice.take.as_ref();
        if sent.is_some_and(|t| std::sync::Arc::ptr_eq(t, sound)) {
            self.voice.drop_take();
        } else if self.voice.wanted == url {
            self.voice.wanted.clear();
            self.voice.play(url, sound.clone());
        }
    }
    pub fn audio(&mut self, w: &Turna, audio: Audio) {
        let voice = &mut self.voice;
        match audio {
            Audio::Started if voice.recording() => voice.since = Some(Instant::now()),
            Audio::Taken(data) if voice.recording() => {
                if length(&data).unwrap_or(0) < SHORTEST {
                    voice.chat.clear();
                    w.set_info("Kayıt çok kısa. En az bir saniye konuş.".into());
                } else {
                    voice.take = Some(Sound::new(data));
                }
                voice.since = None;
                if std::mem::take(&mut voice.send) && voice.take.is_some() {
                    self.record_send(w);
                }
            }
            Audio::Failed(message) if voice.recording() => {
                voice.chat.clear();
                voice.since = None;
                voice.send = false;
                w.set_info(message.into());
            }
            Audio::Playing(run, total) if run == voice.run && voice.active => {
                voice.from = Some(Instant::now());
                if total > 0 {
                    voice.total = total;
                }
            }
            Audio::Ended(run, result) if run == voice.run && voice.active => {
                voice.active = false;
                voice.stop();
                if let Err(message) = result {
                    w.set_info(message.into());
                }
            }
            _ => {}
        }
        self.voice.show(w);
    }
}
#[test]
fn reads_length() {
    let mut old = b"....mvhd\0\0\0\0".to_vec();
    old.extend([0; 8]);
    old.extend(1000u32.to_be_bytes());
    old.extend(65_500u32.to_be_bytes());
    assert_eq!(length(&old), Some(65_500));
    assert_eq!(clock(65_500), "1:05");
    let mut new = b"mvhd\x01\0\0\0".to_vec();
    new.extend([0; 16]);
    new.extend(48_000u32.to_be_bytes());
    new.extend(96_000u64.to_be_bytes());
    assert_eq!(length(&new), Some(2000));
    assert_eq!(length(&new[..30]), None);
    assert_eq!(
        length(b"mvhd\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01"),
        None
    );
}
