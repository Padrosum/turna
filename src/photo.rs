use crate::words::tr;
use image::{
    DynamicImage, ImageDecoder, ImageReader, Limits, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use std::{io::Cursor, time::Duration};
use tokio_xmpp::parsers::http_upload::SlotResult;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub type Pixels = slint::SharedPixelBuffer<slint::Rgb8Pixel>;
/// Yuvarlak kesilmiş profil fotoğrafı.
pub type Face = slint::SharedPixelBuffer<slint::Rgba8Pixel>;
/// Yayımlanan profil fotoğrafının kenarı ve ekranda tutulan hâli.
pub const FACE: u32 = 192;
const ROUND: u32 = 144;

const SENT: u32 = 1920;
const SHOWN: u32 = 1280;
const LIMIT: u64 = 16 * 1024 * 1024;
/// Yalnız yerel sunucu sınaması şifresiz HTTP kullanır.
const SEALED: &str = "aesgcm://";
const SECURE: bool = !cfg!(feature = "tls-test");

fn decode(data: &[u8]) -> Result<DynamicImage> {
    decode_within(data, 16384, 400)
}
/// Kenarı ve açılınca kaplayacağı yer (MB) sınırlı görsel.
fn decode_within(data: &[u8], side: u32, size: u64) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(size * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}
fn shrink(image: DynamicImage, max: u32) -> DynamicImage {
    if image.width().max(image.height()) <= max {
        return image;
    }
    image.thumbnail(max, max)
}
/// Saydam alanları beyaz zemine oturtur, JPEG saydamlık taşımaz.
fn flatten(image: DynamicImage) -> image::RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let rgba = image.into_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| ((c as u16 * a as u16 + 255 * (255 - a as u16)) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}
fn pixels(image: DynamicImage) -> Pixels {
    let rgb = flatten(shrink(image, SHOWN));
    Pixels::clone_from_slice(rgb.as_raw(), rgb.width(), rgb.height())
}
/// Yeniden kodlamak konum ve cihaz bilgisini (EXIF) de siler.
pub fn prepare(data: &[u8]) -> Result<(Vec<u8>, Pixels)> {
    let rgb = flatten(shrink(decode(data)?, SENT));
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 85).encode_image(&rgb)?;
    Ok((jpeg, pixels(rgb.into())))
}
/// Kendi profil fotoğrafımız: ortadan kare, küçük ve gizli bilgisiz.
pub fn portrait(data: &[u8]) -> Result<Vec<u8>> {
    let square = decode(data)?.resize_to_fill(FACE, FACE, FilterType::Lanczos3);
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 88).encode_image(&flatten(square))?;
    Ok(jpeg)
}
/// Başkasından gelen profil fotoğrafı. Kenarları yumuşak bir daireye kesilir.
pub fn face(data: &[u8]) -> Result<Face> {
    let square = decode_within(data, 2048, 32)?;
    let rgb = flatten(square.resize_to_fill(ROUND, ROUND, FilterType::Triangle));
    let middle = ROUND as f32 / 2.;
    let round = image::RgbaImage::from_fn(ROUND, ROUND, |x, y| {
        let far = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
        let [r, g, b] = rgb.get_pixel(x, y).0;
        let alpha = (middle - far).clamp(0., 1.) * 255.;
        image::Rgba([r, g, b, alpha as u8])
    });
    Ok(Face::clone_from_slice(round.as_raw(), ROUND, ROUND))
}
const PICTURES: [&str; 5] = [".jpg", ".jpeg", ".png", ".webp", ".gif"];
const SOUNDS: [&str; 8] = [
    ".m4a", ".ogg", ".oga", ".opus", ".mp3", ".aac", ".wav", ".amr",
];
fn ends(link: &str, with: &[&str]) -> bool {
    let path = link.split(['?', '#']).next().unwrap_or_default();
    let path = path.to_ascii_lowercase();
    with.iter().any(|end| path.ends_with(end))
}
/// Gönderilen ve alınan en büyük dosya.
pub const LARGEST: usize = 100 << 20;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Photo,
    Voice,
    File,
}
pub fn kind(link: &str) -> Kind {
    if ends(link, &PICTURES) {
        Kind::Photo
    } else if ends(link, &SOUNDS) {
        Kind::Voice
    } else {
        Kind::File
    }
}
/// Sohbet listesinde ve bildirimde bağlantının yerine yazılan ad.
pub fn label(link: &str) -> &'static str {
    match kind(link) {
        Kind::Photo => tr("Fotoğraf"),
        Kind::Voice => tr("Sesli mesaj"),
        Kind::File if opens(link).is_some_and(|m| m.starts_with("video/")) => "Video",
        Kind::File => tr("Dosya"),
    }
}
/// Dokununca başka uygulamada açılabilecek türler. Program, betik ve web sayfası
/// gibi çalışabilen dosyalar listede yoktur, yalnız kaydedilir.
pub fn opens(name: &str) -> Option<&'static str> {
    const TYPES: [(&str, &str); 24] = [
        (".mp4", "video/mp4"),
        (".m4v", "video/mp4"),
        (".mov", "video/quicktime"),
        (".webm", "video/webm"),
        (".mkv", "video/x-matroska"),
        (".3gp", "video/3gpp"),
        (".avi", "video/x-msvideo"),
        (".pdf", "application/pdf"),
        (".txt", "text/plain"),
        (".md", "text/plain"),
        (".csv", "text/csv"),
        (".epub", "application/epub+zip"),
        (".zip", "application/zip"),
        (".odt", "application/vnd.oasis.opendocument.text"),
        (".ods", "application/vnd.oasis.opendocument.spreadsheet"),
        (".odp", "application/vnd.oasis.opendocument.presentation"),
        (
            ".docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        (
            ".xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
        (
            ".pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (".heic", "image/heic"),
        (".avif", "image/avif"),
        (".bmp", "image/bmp"),
        (".tiff", "image/tiff"),
        (".flac", "audio/flac"),
    ];
    let found = TYPES.iter().find(|(end, _)| ends(name, &[end]));
    found.map(|(_, mime)| *mime)
}
/// Karşıdan gelen adı güvenli bir dosya adına çevirir: klasör, gizli dosya ve yazı
/// yönünü değiştirerek uzantıyı saklayan işaretler kalmaz.
pub fn clean(name: &str) -> String {
    let bad = |c: char| {
        c.is_control()
            || "/\\:*?\"<>|".contains(c)
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let name = name.chars().filter(|c| !bad(*c)).collect::<String>();
    let name = name.trim().trim_matches('.').trim();
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) if end.chars().count() <= 10 => (stem, format!(".{end}")),
        _ => (name, String::new()),
    };
    let stem = stem.chars().take(80).collect::<String>();
    if stem.is_empty() && end.is_empty() {
        tr("dosya").into()
    } else {
        stem + &end
    }
}
/// Bağlantının sonundaki dosya adı.
pub fn name(link: &str) -> String {
    let path = link.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default().as_bytes();
    let hex = |b: &u8| (*b as char).to_digit(16).map(|d| d as u8);
    let (mut plain, mut at) = (vec![], 0);
    while at < last.len() {
        let pair = last
            .get(at + 1)
            .and_then(hex)
            .zip(last.get(at + 2).and_then(hex));
        if let (b'%', Some((a, b))) = (last[at], pair) {
            plain.push(a << 4 | b);
            at += 3;
        } else {
            plain.push(last[at]);
            at += 1;
        }
    }
    clean(&String::from_utf8_lossy(&plain))
}
/// Sunucuya verilecek ad. Şifreli dosyanın adı gizli kalır, yalnız uzantısı gider.
pub fn upload_name(name: &str, sealed: bool) -> String {
    let name = clean(name);
    match name.rsplit_once('.') {
        Some((_, end)) if sealed => format!("{}.{end}", tr("dosya")),
        None if sealed => tr("dosya").into(),
        _ => name,
    }
}
/// İleti yalnızca bir dosya bağlantısıysa o bağlantıyı verir. Türü bilinmeyen açık
/// bağlantı, gönderen uygulama dosya olduğunu belirttiyse (`file`) dosya sayılır.
pub fn link(text: &str, file: bool) -> Option<String> {
    let text = text.trim();
    let secure = text.starts_with("https://")
        || text.starts_with(SEALED)
        || (!SECURE && text.starts_with("http://"));
    if !secure || text.contains(char::is_whitespace) {
        return None;
    }
    (file || text.starts_with(SEALED) || kind(text) != Kind::File).then(|| text.to_owned())
}
/// Süre, yavaş bağlantıda bile dosyanın boyutuna yeter.
fn agent(size: usize) -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(SECURE)
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(120 + size as u64 / 30_000)))
            .build(),
    )
}
/// Dosya anahtarı bağlantının `#` sonrasında, yalnız şifreli mesajın içinde taşınır.
pub fn sealed_link(url: &str, secret: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    format!("{SEALED}{rest}#{secret}")
}
pub fn upload(slot: &SlotResult, data: &[u8], mime: &str) -> Result<()> {
    let mut request = agent(data.len())
        .put(&slot.put.url)
        .header("Content-Type", mime);
    for header in &slot.put.headers {
        request = request.header(header.name.as_str(), header.value.replace(['\r', '\n'], ""));
    }
    request.send(data)?;
    Ok(())
}
pub fn view(data: &[u8]) -> Result<Pixels> {
    Ok(pixels(decode(data)?))
}
pub fn download(url: &str) -> Result<Vec<u8>> {
    let sealed = url
        .strip_prefix(SEALED)
        .map(|rest| rest.split_once('#').ok_or("Dosya anahtarı yok"))
        .transpose()?;
    let scheme = if SECURE { "https" } else { "http" };
    let address = match sealed {
        Some((rest, _)) => format!("{scheme}://{rest}"),
        None => url.to_owned(),
    };
    let limit = match kind(url) {
        Kind::File => LARGEST + 1024,
        _ => LIMIT as usize,
    };
    let mut response = agent(limit)
        .get(&address)
        .header("User-Agent", "Turna")
        .call()?;
    let data = response
        .body_mut()
        .with_config()
        .limit(limit as u64)
        .read_to_vec()?;
    match sealed {
        Some((_, secret)) => crate::omemo::open_file(&data, secret),
        None => Ok(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links() {
        assert!(link("https://a.org/x/Kuş.JPG?k=1", false).is_some());
        assert!(link("bak https://a.org/x.jpg", true).is_none());
        assert!(link("https://a.org/x.pdf", false).is_none());
        assert!(link("https://a.org/x.pdf", true).is_some());
        assert!(link("aesgcm://a.org/x.pdf#00ff", false).is_some());
        let voice = link("aesgcm://a.org/x/ses.m4a#00ff", false).unwrap();
        assert_eq!(kind(&voice), Kind::Voice);
        assert_eq!(kind("https://a.org/x.jpg#.m4a"), Kind::Photo);
        assert_eq!(label("aesgcm://a.org/x/gezi.MP4#00"), "Video");
        assert!(link("file:///etc/x.jpg", true).is_none());
    }
    #[test]
    fn names() {
        assert_eq!(
            name("https://a.org/x/Gezi%20plan%C4%B1.pdf?k=1"),
            "Gezi planı.pdf"
        );
        assert_eq!(name("https://a.org/x/..%2F..%2F.bashrc"), "bashrc");
        assert_eq!(name("https://a.org/x/%"), "%");
        assert_eq!(name("https://a.org/"), "dosya");
        assert_eq!(clean("fatura\u{202e}fdp.exe"), "faturafdp.exe");
        assert_eq!(clean(&format!("{}.pdf", "a".repeat(300))).len(), 84);
        assert_eq!(upload_name("/gizli/Maaş.pdf", true), "dosya.pdf");
        assert_eq!(upload_name("Maaş.pdf", false), "Maaş.pdf");
        assert_eq!(opens("a.PDF"), Some("application/pdf"));
        for bad in ["a.apk", "a.desktop", "a.sh", "a.html", "a.svg", "pdf"] {
            assert_eq!(opens(bad), None);
        }
    }
    #[test]
    fn prepares_without_metadata() {
        let source = image::RgbImage::from_fn(3000, 1500, |x, _| image::Rgb([x as u8, 90, 40]));
        let mut jpeg = Vec::new();
        JpegEncoder::new(&mut jpeg).encode_image(&source).unwrap();
        // Yön 6 (90 derece) ve gizli kalması gereken bir metin taşıyan EXIF bölümü.
        let mut exif =
            b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
        exif.extend(b"GIZLI-KONUM");
        let mut tagged = vec![0xff, 0xd8, 0xff, 0xe1];
        tagged.extend(((exif.len() + 2) as u16).to_be_bytes());
        tagged.extend(exif);
        tagged.extend(&jpeg[2..]);
        let (out, shown) = prepare(&tagged).unwrap();
        assert!(!out.windows(11).any(|w| w == b"GIZLI-KONUM"));
        assert!(!out.windows(4).any(|w| w == b"Exif"));
        let sent = decode(&out).unwrap();
        assert_eq!((sent.width(), sent.height()), (960, 1920));
        assert_eq!((shown.width(), shown.height()), (640, 1280));
        assert!(prepare(b"bozuk").is_err());
    }
}
