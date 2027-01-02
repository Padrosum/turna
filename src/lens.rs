//! Görüntülü aramanın görüntüsü. Kamera karesi sıkıştırılıp ağa, ağdan gelen ekrana gider.
//! Bilgisayarda OpenH264, Android'de telefonun kendi kodlayıcısı (`Lens.java`) çalışır.
use crate::photo::Pixels;
use bytes::Bytes;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

/// Gönderilen görüntünün boyu. Dik tutulan telefonda yer değiştirir.
#[cfg(not(target_os = "android"))]
pub const WIDE: usize = 640;
#[cfg(not(target_os = "android"))]
pub const HIGH: usize = 480;
pub const PACE: u32 = 20;
/// Saniyede bit. Bağlantı kayıp verdikçe iner, düzelince çıkar.
const RATE: (u32, u32, u32) = (120_000, 600_000, 1_200_000);
/// Çözülmeyi bekleyen en çok kare. Aşılırsa gecikme büyümesin diye hepsi atılır.
const BACKLOG: usize = 12;
/// Bundan büyük kare açılmaz.
const WIDEST: usize = 1920;
/// Bu kadar süre kare gelmezse karşı tarafın kamerası kapalı sayılır.
const STILL: Duration = Duration::from_secs(3);

/// Sıkıştırılmış kare ve öncekinden geçen süre.
pub type Coded = (Bytes, Duration);

/// Dik duran ham kare, I420.
#[derive(Clone)]
pub struct Frame {
    pub wide: usize,
    pub high: usize,
    pub data: Vec<u8>,
}
/// Kameranın veya çözücünün bir renk düzlemi: veri, satır ve piksel aralığı.
#[derive(Clone, Copy)]
pub struct Plane<'a>(pub &'a [u8], pub usize, pub usize);

impl Frame {
    /// Düzlemleri okur ve saat yönünde `turn` derece çevirir. Boyutlar tutmazsa `None`.
    pub fn from_planes(wide: usize, high: usize, all: [Plane; 3], turn: u32) -> Option<Self> {
        let (wide, high) = (wide & !1, high & !1);
        if wide == 0 || high == 0 || wide > WIDEST || high > WIDEST {
            return None;
        }
        let side = turn % 180 == 90;
        let mut data = Vec::with_capacity(wide * high * 3 / 2);
        for (n, Plane(from, row, step)) in all.into_iter().enumerate() {
            let half = if n == 0 { 1 } else { 2 };
            let (w, h) = (wide / half, high / half);
            if step == 0 || from.len() < (h - 1) * row + (w - 1) * step + 1 {
                return None;
            }
            if turn.is_multiple_of(360) && step == 1 {
                for y in 0..h {
                    data.extend_from_slice(&from[y * row..y * row + w]);
                }
                continue;
            }
            let (out_w, out_h) = if side { (h, w) } else { (w, h) };
            for y in 0..out_h {
                for x in 0..out_w {
                    let (sx, sy) = match turn % 360 {
                        90 => (y, h - 1 - x),
                        180 => (w - 1 - x, h - 1 - y),
                        270 => (w - 1 - y, x),
                        _ => (x, y),
                    };
                    data.push(from[sy * row + sx * step]);
                }
            }
        }
        let (wide, high) = if side { (high, wide) } else { (wide, high) };
        Some(Self { wide, high, data })
    }
    fn planes(&self) -> [&[u8]; 3] {
        let (y, rest) = self.data.split_at(self.wide * self.high);
        let (u, v) = rest.split_at(rest.len() / 2);
        [y, u, v]
    }
    /// Bir düzlemi kodlayıcının tamponuna yazar.
    #[cfg(target_os = "android")]
    pub fn write(&self, plane: usize, to: &mut [u8], row: usize, step: usize) -> bool {
        let half = if plane == 0 { 1 } else { 2 };
        let (wide, high) = (self.wide / half, self.high / half);
        if step == 0 || to.len() < (high - 1) * row + (wide - 1) * step + 1 {
            return false;
        }
        let lines = self.planes()[plane].chunks_exact(wide);
        for (y, line) in lines.enumerate() {
            let to = &mut to[y * row..];
            if step == 1 {
                to[..wide].copy_from_slice(line);
            } else {
                for (x, v) in line.iter().enumerate() {
                    to[x * step] = *v;
                }
            }
        }
        true
    }
    /// Ekran rengi. Büyük kare yarıya iner, kendi görüntümüz aynadaki gibi döner.
    fn pixels(&self, skip: usize, mirror: bool) -> Pixels {
        let [luma, blue, red] = self.planes();
        let (wide, high) = (self.wide / skip, self.high / skip);
        let mut out = Pixels::new(wide as u32, high as u32);
        let rows = out.make_mut_slice().chunks_exact_mut(wide);
        for (y, row) in rows.enumerate() {
            let y = y * skip;
            let line = &luma[y * self.wide..][..self.wide];
            let half = y / 2 * (self.wide / 2);
            let (blue, red) = (&blue[half..], &red[half..]);
            for (x, to) in row.iter_mut().enumerate() {
                let x = if mirror { wide - 1 - x } else { x } * skip;
                let l = (line[x] as i32 - 16) * 298 + 128;
                let (b, r) = (blue[x / 2] as i32 - 128, red[x / 2] as i32 - 128);
                let fit = |v: i32| (v >> 8).clamp(0, 255) as u8;
                to.r = fit(l + 409 * r);
                to.g = fit(l - 100 * b - 208 * r);
                to.b = fit(l + 516 * b);
            }
        }
        out
    }
}

/// Pencere görünmüyorsa kareler boşuna çizilmez.
fn seen() -> bool {
    crate::shared::visible() || cfg!(any(test, feature = "preview"))
}
#[derive(Default)]
struct Shown {
    own: Option<Pixels>,
    theirs: Option<(Pixels, Instant)>,
}
/// Bir aramanın görüntüsü. Kamera, ağ ve ekran aynı nesneyi paylaşır.
pub struct Lens {
    out: mpsc::Sender<Coded>,
    /// Kamera açık.
    on: AtomicBool,
    /// Bağlantı kuruldu, kareler gönderilir. Önce yalnız kendi görüntümüz görünür.
    linked: AtomicBool,
    /// Ön kamera.
    front: AtomicBool,
    /// Sıradaki kare tek başına çözülebilmeli.
    key: AtomicBool,
    rate: AtomicU32,
    /// Son giden karenin anı.
    sent: Mutex<Option<Instant>>,
    shown: Mutex<Shown>,
    /// Ağdan gelen, çözülmeyi bekleyen kareler ve aramanın bitip bitmediği.
    queue: Mutex<(VecDeque<Bytes>, bool)>,
    ready: Condvar,
    /// Görüntü bozuldu, karşıdan tam kare istenmeli.
    lost: AtomicBool,
    /// Çözücü tam kare bekliyor.
    blind: AtomicBool,
    #[cfg(not(target_os = "android"))]
    coder: Mutex<Option<desk::Coder>>,
}
impl Lens {
    pub fn new() -> (Arc<Self>, mpsc::Receiver<Coded>) {
        let (out, frames) = mpsc::channel(4);
        let it = Arc::new(Self {
            out,
            on: AtomicBool::new(false),
            linked: AtomicBool::new(false),
            front: AtomicBool::new(true),
            key: AtomicBool::new(true),
            rate: AtomicU32::new(RATE.1),
            sent: Mutex::new(None),
            shown: Mutex::default(),
            queue: Mutex::default(),
            ready: Condvar::new(),
            lost: AtomicBool::new(false),
            blind: AtomicBool::new(true),
            #[cfg(not(target_os = "android"))]
            coder: Mutex::new(None),
        });
        #[cfg(not(target_os = "android"))]
        desk::watch(it.clone());
        #[cfg(target_os = "android")]
        crate::system::watch(&it);
        (it, frames)
    }
    pub fn on(&self) -> bool {
        self.on.load(SeqCst)
    }
    pub fn front(&self) -> bool {
        self.front.load(SeqCst)
    }
    pub fn turn_on(&self, on: bool) {
        self.on.store(on, SeqCst);
        self.key.store(true, SeqCst);
        if !on {
            self.shown.lock().unwrap().own = None;
            crate::shared::paint();
        }
    }
    pub fn flip(&self) {
        self.front.fetch_xor(true, SeqCst);
        self.key.store(true, SeqCst);
    }
    /// Arama bitti, çözücü durur.
    pub fn close(&self) {
        self.turn_on(false);
        self.queue.lock().unwrap().1 = true;
        self.ready.notify_all();
    }
    /// Ekrandaki iki görüntü: kendimiz ve karşı taraf. Uzun süredir gelmeyen gösterilmez.
    pub fn faces(&self) -> (Option<Pixels>, Option<Pixels>) {
        let shown = self.shown.lock().unwrap();
        let theirs = shown.theirs.as_ref().filter(|t| t.1.elapsed() < STILL);
        (shown.own.clone(), theirs.map(|t| t.0.clone()))
    }

    /// Kameradan gelen kareyi küçük ekranda gösterir. Gönderilecekse `true`.
    pub fn preview(&self, frame: &Frame) -> bool {
        if !self.on() {
            return false;
        }
        if seen() {
            let skip = if frame.wide.max(frame.high) > 400 {
                2
            } else {
                1
            };
            let pixels = frame.pixels(skip, self.front());
            self.shown.lock().unwrap().own = Some(pixels);
            crate::shared::paint();
        }
        self.linked.load(SeqCst)
    }
    /// Kodlayıcıdan istenen: saniyede bit ve tam kare gerekip gerekmediği.
    pub fn wish(&self) -> (u32, bool) {
        (self.rate.load(SeqCst), self.key.swap(false, SeqCst))
    }
    /// Sıkıştırılmış kareyi ağa verir. Ağ yetişemezse atılır ve sıradaki tam istenir.
    pub fn send(&self, data: Bytes) {
        let now = Instant::now();
        let last = self.sent.lock().unwrap().replace(now);
        let gap = last.map_or(Duration::from_millis(1000 / PACE as u64), |l| now - l);
        if self.out.try_send((data, gap)).is_err() {
            self.key.store(true, SeqCst);
        }
    }
    /// Karşı taraf tam kare istedi veya bağlantı yeni kuruldu.
    pub fn refresh(&self) {
        self.linked.store(true, SeqCst);
        self.key.store(true, SeqCst);
    }
    /// Karşı tarafın bildirdiği kayıp oranına (0-1) göre hızı ayarlar.
    pub fn loss(&self, part: f32) {
        let rate = self.rate.load(SeqCst);
        let next = match part {
            p if p > 0.1 => (rate as f32 * (1. - p / 2.)) as u32,
            p if p < 0.02 => rate + rate / 20 + 1000,
            _ => rate,
        };
        self.rate.store(next.clamp(RATE.0, RATE.2), SeqCst);
    }

    /// Ağdan gelen sıkıştırılmış kare. `gap`, öncesinde kayıp olduğunu söyler.
    pub fn arrived(&self, data: Bytes, gap: bool) {
        if gap {
            self.lost.store(true, SeqCst);
        }
        let key = has_key(&data);
        // Tam kare gelmeden çözülen görüntü bozuk çıkar.
        if self.blind.load(SeqCst) && !key {
            self.lost.store(true, SeqCst);
            return;
        }
        let mut queue = self.queue.lock().unwrap();
        if queue.0.len() >= BACKLOG {
            queue.0.clear();
            if !key {
                self.blind.store(true, SeqCst);
                self.lost.store(true, SeqCst);
                return;
            }
        }
        self.blind.store(false, SeqCst);
        queue.0.push_back(data);
        drop(queue);
        self.ready.notify_one();
    }
    /// Karşıdan tam kare istenecek mi. Okununca sıfırlanır.
    pub fn lacks(&self) -> bool {
        self.lost.swap(false, SeqCst)
    }
    #[cfg(target_os = "android")]
    pub fn closed(&self) -> bool {
        self.queue.lock().unwrap().1
    }
    /// Çözülecek sıradaki kare. Arama bittiyse `Err`, süre dolduysa boş.
    pub fn next(&self, wait: Duration) -> Result<Option<Bytes>, ()> {
        let queue = self.queue.lock().unwrap();
        let empty = |q: &mut (VecDeque<Bytes>, bool)| q.0.is_empty() && !q.1;
        let (mut queue, _) = self.ready.wait_timeout_while(queue, wait, empty).unwrap();
        if queue.1 {
            return Err(());
        }
        Ok(queue.0.pop_front())
    }
    /// Çözücü kareyi açamadı.
    pub fn failed(&self) {
        self.blind.store(true, SeqCst);
        self.lost.store(true, SeqCst);
    }
    /// Karşı tarafın çözülmüş karesi.
    pub fn watched(&self, frame: &Frame) {
        if !seen() {
            return;
        }
        let skip = if frame.wide * frame.high > 1_000_000 {
            2
        } else {
            1
        };
        let pixels = frame.pixels(skip, false);
        self.shown.lock().unwrap().theirs = Some((pixels, Instant::now()));
        crate::shared::paint();
    }
}
/// H.264 karesinde tek başına çözülebilen bölüm (IDR) veya ayarları (SPS) var mı.
fn has_key(data: &[u8]) -> bool {
    let starts = data.windows(4).filter(|w| w[..3] == [0, 0, 1]);
    starts.map(|w| w[3] & 31).any(|kind| kind == 5 || kind == 7)
}

#[cfg(not(target_os = "android"))]
mod desk {
    use super::*;
    use openh264::{
        OpenH264API,
        decoder::Decoder,
        encoder::{BitRate, Encoder, EncoderConfig, FrameRate, RateControlMode, UsageType},
        formats::{YUVSlices, YUVSource},
    };
    /// Kodlayıcı ile kurulduğu boy ve hız.
    pub struct Coder(Encoder, (usize, usize), u32);

    impl Lens {
        /// Kameradan gelen kare: gösterilir, sıkıştırılır, gönderilir.
        pub fn filmed(&self, frame: &Frame) {
            if !self.preview(frame) {
                return;
            }
            let (rate, key) = self.wish();
            let size = (frame.wide, frame.high);
            let mut coder = self.coder.lock().unwrap();
            // Küçük hız değişiklikleri için kodlayıcı yeniden kurulmaz.
            let fits = |c: &Coder| c.1 == size && c.2.abs_diff(rate) < c.2 / 6;
            if !coder.as_ref().is_some_and(fits) {
                let config = EncoderConfig::new()
                    .bitrate(BitRate::from_bps(rate))
                    .max_frame_rate(FrameRate::from_hz(PACE as f32))
                    .rate_control_mode(RateControlMode::Bitrate)
                    .usage_type(UsageType::CameraVideoRealTime);
                match Encoder::with_api_config(OpenH264API::from_source(), config) {
                    Ok(it) => *coder = Some(Coder(it, size, rate)),
                    Err(e) => return eprintln!("Turna: görüntü kodlayıcı: {e}"),
                }
            }
            let coder = &mut coder.as_mut().unwrap().0;
            if key {
                coder.force_intra_frame();
            }
            let [y, u, v] = frame.planes();
            let half = frame.wide / 2;
            let yuv = YUVSlices::new((y, u, v), size, (frame.wide, half, half));
            match coder.encode(&yuv) {
                Ok(out) => {
                    let out = out.to_vec();
                    if !out.is_empty() {
                        self.send(out.into());
                    }
                }
                Err(e) => eprintln!("Turna: görüntü sıkıştırılamadı: {e}"),
            }
        }
    }
    /// Karşı tarafın karelerini çözer. Arama bitince kendiliğinden durur.
    pub fn watch(lens: Arc<Lens>) {
        let weak = Arc::downgrade(&lens);
        drop(lens);
        std::thread::spawn(move || {
            let mut decoder = None;
            while let Some(lens) = weak.upgrade() {
                let data = match lens.next(Duration::from_millis(500)) {
                    Ok(Some(data)) => data,
                    Ok(None) => continue,
                    Err(()) => return,
                };
                if decoder.is_none() {
                    decoder = Decoder::new().ok();
                }
                let Some(it) = &mut decoder else { return };
                match it.decode(&data) {
                    Ok(Some(out)) => {
                        let ((w, h), (a, b, c)) = (out.dimensions(), out.strides());
                        let all = [
                            Plane(out.y(), a, 1),
                            Plane(out.u(), b, 1),
                            Plane(out.v(), c, 1),
                        ];
                        if let Some(frame) = Frame::from_planes(w, h, all, 0) {
                            lens.watched(&frame);
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {
                        decoder = None;
                        lens.failed();
                    }
                }
            }
        });
    }
}

/// Kayan parlak şerit, `tint` ile iki uç ayırt edilir.
#[cfg(any(test, feature = "preview"))]
pub fn pattern(at: usize, tint: u8) -> Frame {
    let (wide, high) = (320, 240);
    let mut data = vec![60; wide * high];
    for row in data.chunks_exact_mut(wide) {
        let from = at * 8 % (wide - 40);
        row[from..from + 40].fill(200);
    }
    data.extend(vec![tint; wide * high / 4]);
    data.extend(vec![128; wide * high / 4]);
    Frame { wide, high, data }
}

#[cfg(test)]
pub mod fake {
    use super::*;
    /// Sınamalarda kamera yerine geçer.
    pub fn film(lens: &Arc<Lens>, _: bool) {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let tint = [40, 220][COUNT.fetch_add(1, SeqCst) as usize % 2];
        let weak = Arc::downgrade(lens);
        std::thread::spawn(move || {
            for at in 0.. {
                let Some(lens) = weak.upgrade().filter(|l| l.on()) else {
                    return;
                };
                lens.filmed(&pattern(at, tint));
                drop(lens);
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    pub fn film_off() {}
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_and_colors() {
        // 4x2, sol üst köşe parlak. Düzlemler satır sonu boşluğu ve aralıklı renk taşır.
        let y = [235, 16, 16, 16, 0, 0, 16, 16, 16, 16, 0, 0];
        let uv = [90, 240, 90, 240];
        let all = [Plane(&y, 6, 1), Plane(&uv, 4, 2), Plane(&uv[1..], 4, 2)];
        let at = |turn| {
            let f = Frame::from_planes(4, 2, all, turn).unwrap();
            let bright = f.data.iter().position(|v| *v == 235).unwrap();
            (f.wide, f.high, bright % f.wide, bright / f.wide)
        };
        assert_eq!(at(0), (4, 2, 0, 0));
        assert_eq!(at(90), (2, 4, 1, 0));
        assert_eq!(at(180), (4, 2, 3, 1));
        assert_eq!(at(270), (2, 4, 0, 3));
        let f = Frame::from_planes(4, 2, all, 0).unwrap();
        let red = f.pixels(1, true).as_slice()[3];
        assert!(red.r > 200 && red.b < red.r, "{red:?}");
        assert!(Frame::from_planes(4, 4, all, 0).is_none());
        assert!(Frame::from_planes(4000, 2, all, 0).is_none());
    }
    #[test]
    fn coded_frames_come_back() {
        let (from, mut out) = Lens::new();
        let (to, _keep) = Lens::new();
        from.turn_on(true);
        // Bağlantıdan önce yalnız önizleme vardır.
        from.filmed(&pattern(0, 220));
        assert!(out.try_recv().is_err() && from.faces().0.is_some());
        from.refresh();
        let mut sizes = vec![];
        for at in 0..30 {
            from.filmed(&pattern(at, 220));
            let (data, _) = out.try_recv().unwrap();
            sizes.push(data.len());
            // İlk kare kaybolursa gerisi çözülmez, tam kare istenir.
            if at == 0 {
                continue;
            }
            to.arrived(data, at == 1);
            if to.lacks() {
                from.refresh();
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let theirs = to.faces().1.expect("görüntü çözülmedi");
        assert_eq!((theirs.width(), theirs.height()), (320, 240));
        let p = theirs.as_slice()[320 * 120 + 300];
        assert!(p.b > p.r, "{p:?}");
        // Kapanan kamera kare göndermez.
        from.turn_on(false);
        from.filmed(&pattern(1, 220));
        assert!(out.try_recv().is_err() && from.faces().0.is_none());
        to.close();
        assert!(to.next(Duration::ZERO).is_err());
    }
    #[test]
    fn rate_follows_the_link() {
        let (lens, _keep) = Lens::new();
        let start = lens.wish().0;
        for _ in 0..40 {
            lens.loss(0.5);
        }
        assert_eq!(lens.wish().0, RATE.0);
        for _ in 0..200 {
            lens.loss(0.);
        }
        assert_eq!(lens.wish().0, RATE.2);
        assert!(start > RATE.0);
    }
    #[test]
    fn broken_video_is_refused() {
        let (lens, _keep) = Lens::new();
        for n in 0..300usize {
            let mut junk = vec![0, 0, 0, 1, 0x67];
            junk.extend((0..n).map(|i| (i * 31 + n) as u8));
            junk.extend([0, 0, 1, 0x65, n as u8, 7]);
            lens.arrived(junk.into(), false);
        }
        std::thread::sleep(Duration::from_millis(500));
        assert!(lens.lacks());
    }
}
