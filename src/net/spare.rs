//! Otomatik yedek. Geçmiş bu cihazda kurtarma koduyla şifrelenir, dosya olarak sunucuya
//! yüklenir, yeri hesabın özel kaydına yazılır. Kod sunucuya gitmez.
//! Sunucular yüklenen dosyayı bir süre sonra siler, bu yüzden değişmese de yenilenir.
use super::*;
use crate::store;
use serde::{Deserialize, Serialize};

const NODE: &str = "urn:turna:yedek:0";
const NOTE: &str = "yedek";
const HOUR: i64 = 3600 * 1000;
/// Yeni mesaj varsa yedekler arasındaki süre.
const DAILY: i64 = 24 * HOUR;
/// Hiçbir şey değişmese de dosyanın yenilendiği süre.
const REFRESH: i64 = 4 * DAILY;
/// Geri yüklenirken bakılan en çok cihaz.
const DEVICES_MOST: usize = 8;
/// Karışan harfler (I, L, O, U) yok.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE: usize = 24;

/// Cihazda şifreli saklanan durum. Kod boşsa otomatik yedek kapalıdır.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Plan {
    code: String,
    /// Aynı hesabın cihazları birbirinin yedeğini ezmez.
    device: String,
    at: i64,
    /// Son yedekten sonra geçmiş değişti.
    changed: bool,
}
/// Ekranda gösterilen durum.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Shown {
    /// Kurtarma kodu, kapalıysa boş.
    pub code: String,
    /// Son başarılı yedeğin zamanı, yoksa 0.
    pub at: i64,
    /// Hesapta duran en yeni yedeğin zamanı, yoksa 0.
    pub found: i64,
    pub busy: bool,
    /// Son deneme başarısız oldu.
    pub trouble: bool,
    /// Bu cihazın geçmişi boş başladı, yedek önerilir.
    pub fresh: bool,
}
#[derive(Default)]
pub(super) struct Spare {
    plan: Plan,
    /// Hesapta bulunan yedekler: zaman ve adres.
    found: Vec<(i64, String)>,
    /// Yüklenen yedeğin hazırlanmaya başladığı zaman, iş yoksa 0.
    since: i64,
    tried: i64,
    trouble: bool,
    pub fresh: bool,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
/// 120 bit rastgele kod, dörderli öbekler hâlinde.
fn new_code() -> String {
    let letters = omemo::bytes::<CODE>().map(|b| LETTERS[(b & 31) as usize]);
    let parts = letters.chunks(4).map(|c| String::from_utf8_lossy(c));
    parts.collect::<Vec<_>>().join("-")
}
/// Elle yazılan kodu düzeltir. Boşluk, tire, küçük harf ve karışan harfler sorun olmaz.
fn tidy(code: &str) -> Option<String> {
    let mut out = String::new();
    for c in code.chars().filter(|c| c.is_alphanumeric()) {
        out.push(match c {
            'o' | 'O' => '0',
            'i' | 'I' | 'l' | 'L' | 'ı' | 'İ' => '1',
            c => c.to_ascii_uppercase(),
        });
    }
    let fine = out.len() == CODE && out.bytes().all(|b| LETTERS.contains(&b));
    let parts = out.as_bytes().chunks(4).map(String::from_utf8_lossy);
    fine.then(|| parts.collect::<Vec<_>>().join("-"))
}
fn pointer(item: pubsub::Item) -> Option<(i64, String)> {
    let p = item.payload.filter(|p| p.is("yedek", NODE))?;
    let url = p.attr("url").filter(|u| u.starts_with("http"))?;
    Some((p.attr("at")?.parse().ok()?, url.to_owned()))
}

impl Session {
    pub(super) fn boot_spare(&mut self, note: Option<Vec<u8>>) {
        let plan = note.and_then(|n| serde_json::from_slice(&n).ok());
        self.spare.plan = plan.unwrap_or_default();
        self.spare.fresh = self.uid == 0;
        self.show_spare();
    }
    fn show_spare(&self) {
        let s = &self.spare;
        self.emit.emit(Update::Spare(Shown {
            code: s.plan.code.clone(),
            at: s.plan.at,
            found: s.found.iter().map(|f| f.0).max().unwrap_or(0),
            busy: s.since != 0,
            trouble: s.trouble,
            fresh: s.fresh,
        }));
    }
    fn keep_spare(&mut self) -> bool {
        let data = serde_json::to_vec(&self.spare.plan).unwrap_or_default();
        let Some(store) = &mut self.store else {
            return false;
        };
        store
            .write(&[], &[], &[(NOTE, data)])
            .inspect_err(|e| eprintln!("Turna: yedek ayarı: {e}"))
            .is_ok()
    }
    /// Geçmiş değişti, sıradaki yedek gerekli.
    pub(super) fn spare_changed(&mut self) {
        let plan = &mut self.spare.plan;
        if !plan.code.is_empty() && !std::mem::replace(&mut plan.changed, true) {
            self.keep_spare();
        }
    }
    pub(super) async fn ask_spare(&mut self) {
        let items = pubsub::PubSub::Items(pubsub::Items::new(NODE));
        self.ask(None, IqRequest::Get(items.into()), Ask::Spare)
            .await;
    }
    pub(super) fn spare_found(&mut self, payload: Option<Element>) {
        // Yanıt gelmediyse bilinen yedekler unutulmaz.
        if let Some(Ok(pubsub::PubSub::Items(items))) = payload.map(pubsub::PubSub::try_from) {
            let found = items.items.into_iter().filter_map(pointer);
            self.spare.found = found.collect();
            self.spare.found.sort_by_key(|f| std::cmp::Reverse(f.0));
            self.spare.found.truncate(DEVICES_MOST);
        }
        self.show_spare();
    }
    /// Yeni kodla aç.
    pub(super) fn spare_on(&mut self) {
        if self.upload.is_none() {
            self.emit
                .failed("Sunucun dosya saklamayı desteklemiyor, otomatik yedek açılamaz.");
            return;
        }
        self.start_plan(new_code());
    }
    fn start_plan(&mut self, code: String) {
        let device = match std::mem::take(&mut self.spare.plan.device) {
            old if old.is_empty() => random(),
            old => old,
        };
        self.spare.plan = Plan {
            code,
            device,
            at: 0,
            changed: true,
        };
        // Saklanamayan kodla yedek alınırsa kullanıcı kodu bir daha göremez.
        if !self.keep_spare() {
            self.spare.plan = Plan::default();
            self.emit
                .failed("Otomatik yedek açılamadı. Boş alanı kontrol et.");
            self.show_spare();
            return;
        }
        self.spare_now();
    }
    pub(super) async fn spare_off(&mut self) {
        let device = self.spare.plan.device.clone();
        self.spare.plan = Plan {
            device: device.clone(),
            ..Plan::default()
        };
        (self.spare.since, self.spare.trouble) = (0, false);
        self.keep_spare();
        let retract = pubsub::PubSub::Retract(pubsub::Retract {
            node: NodeName(NODE.into()),
            notify: false,
            items: vec![pubsub::Item {
                id: Some(ItemId(device)),
                publisher: None,
                payload: None,
            }],
        });
        self.ask(None, IqRequest::Set(retract.into()), Ask::Ignore)
            .await;
        self.ask_spare().await;
    }
    /// Zamanı geldiyse yedek alır. Her olaydan sonra çağrılır.
    pub(super) fn spare_due(&mut self) {
        let (s, now) = (&self.spare, now());
        let wait = if s.plan.changed { DAILY } else { REFRESH };
        // Saat geri alındıysa da yedek durmasın.
        let old = |at: i64, wait: i64| !(0..wait).contains(&(now - at));
        if !s.plan.code.is_empty()
            && self.ready
            && self.upload.is_some()
            && s.since == 0
            && old(s.plan.at, wait)
            && old(s.tried, HOUR)
        {
            self.spare_now();
        }
    }
    pub(super) fn spare_now(&mut self) {
        if self.spare.plan.code.is_empty() || self.spare.since != 0 {
            return;
        }
        self.spare.since = now();
        self.spare.tried = self.spare.since;
        self.spare.plan.changed = false;
        let (inner, since) = (self.inner.clone(), self.spare.since);
        self.packed(self.spare.plan.code.clone(), move |data| {
            let _ = inner.send(Inner::Packed(since, data));
        });
        self.show_spare();
    }
    /// Kapatılıp yeniden açılan yedeğin eski işi sayılmaz.
    fn spare_runs(&self, since: i64) -> bool {
        since != 0 && self.spare.since == since
    }
    pub(super) async fn spare_packed(&mut self, since: i64, data: Option<Vec<u8>>) {
        if !self.spare_runs(since) {
            return;
        }
        let (Some(data), Some((service, max))) = (data, self.upload.clone()) else {
            return self.spare_done(since, false);
        };
        if data.len() as u64 > max {
            self.emit
                .failed("Yedek sunucunun dosya sınırını aşıyor. Dosyaya yedek al.");
            return self.spare_done(since, false);
        }
        let request = SlotRequest {
            filename: "turna.bin".into(),
            size: data.len() as u64,
            content_type: Some("application/octet-stream".into()),
        };
        let ask = Ask::SpareSlot(since, data);
        self.ask(Some(service), IqRequest::Get(request.into()), ask)
            .await;
    }
    pub(super) fn spare_slot(&self, since: i64, data: Vec<u8>, payload: Option<Element>) {
        let slot = payload.and_then(|p| SlotResult::try_from(p).ok());
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let url = slot.and_then(|slot| {
                photo::upload(&slot, &data, "application/octet-stream")
                    .inspect_err(|e| eprintln!("Turna: yedek yüklenemedi: {e}"))
                    .ok()?;
                Some(slot.get.url)
            });
            let _ = inner.send(Inner::Spared(since, url));
        });
    }
    pub(super) async fn spare_sent(&mut self, since: i64, url: Option<String>) {
        if !self.spare_runs(since) {
            return;
        }
        let Some(url) = url else {
            return self.spare_done(since, false);
        };
        let payload = Element::builder("yedek", NODE)
            .attr("url".try_into().unwrap(), url)
            .attr("at".try_into().unwrap(), since.to_string())
            .build();
        let device = self.spare.plan.device.clone();
        self.publish(NODE, device, payload, Ask::Spared(since))
            .await;
    }
    pub(super) fn spare_done(&mut self, since: i64, fine: bool) {
        if !self.spare_runs(since) {
            return;
        }
        self.spare.since = 0;
        self.spare.trouble = !fine;
        if fine {
            self.spare.plan.at = since;
        } else {
            self.spare.plan.changed = true;
        }
        self.keep_spare();
        self.show_spare();
    }
    /// Hesaptaki yedekleri kodla açar, geçmişe katar ve otomatik yedeği bu kodla sürdürür.
    pub(super) fn spare_back(&mut self, code: String) {
        let refuse = |why: &str| self.emit.emit(Update::SpareBack(Err(why.into())));
        let Some(code) = tidy(&code) else {
            return refuse("Kod 24 harf ve rakamdan oluşur. Eksik veya fazla yazdın.");
        };
        if self.spare.found.is_empty() {
            return refuse("Hesabında yedek bulunamadı.");
        }
        let (found, inner) = (self.spare.found.clone(), self.inner.clone());
        tokio::task::spawn_blocking(move || {
            let mut opened = vec![];
            let mut why = "Yedek dosyası indirilemedi. Sunucu silmiş olabilir.";
            for (_, url) in found {
                match photo::download(&url) {
                    Ok(data) => match store::unpack(&code, &data) {
                        Ok(plain) => opened.push(plain),
                        Err(_) => why = "Kod bu yedeği açmadı. Yazdığını kontrol et.",
                    },
                    Err(e) => eprintln!("Turna: yedek indirilemedi: {e}"),
                }
            }
            let result = if opened.is_empty() {
                Err(why)
            } else {
                Ok((code, opened))
            };
            let _ = inner.send(Inner::SpareOpened(result));
        });
    }
    pub(super) async fn spare_opened(
        &mut self,
        result: Result<(String, Vec<Vec<u8>>), &'static str>,
    ) {
        let done = match result {
            Ok((code, opened)) => self.restore_all(opened).await.map(|count| (code, count)),
            Err(e) => Err(e),
        };
        match done {
            Ok((code, count)) => {
                self.spare.fresh = false;
                self.emit.emit(Update::SpareBack(Ok(count)));
                self.start_plan(code);
            }
            Err(e) => self.emit.emit(Update::SpareBack(Err(e.into()))),
        }
    }
}

#[test]
fn codes_survive_handwriting() {
    let code = new_code();
    assert_eq!(code.len(), 29);
    assert_ne!(code, new_code());
    assert_eq!(tidy(&code).as_ref(), Some(&code));
    let messy = code.to_lowercase().replace('-', " ").replace('0', "o");
    assert_eq!(tidy(&messy.replace('1', "l")).as_ref(), Some(&code));
    assert_eq!(tidy(&code[1..]), None);
    assert_eq!(tidy(&format!("{code}A")), None);
    assert_eq!(tidy(&"ş".repeat(24)), None);
}
