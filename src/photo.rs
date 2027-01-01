use image::{DynamicImage, ImageDecoder, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use std::{io::Cursor, time::Duration};
use tokio_xmpp::parsers::http_upload::SlotResult;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub type Pixels = slint::SharedPixelBuffer<slint::Rgb8Pixel>;

const SENT: u32 = 1920;
const SHOWN: u32 = 1280;
const LIMIT: u64 = 16 * 1024 * 1024;
/// Yalnız yerel sunucu sınaması şifresiz HTTP kullanır.
const SEALED: &str = "aesgcm://";
const SECURE: bool = !cfg!(feature = "tls-test");

fn decode(data: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(400 * 1024 * 1024);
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
/// İleti yalnızca bir görsel bağlantısıysa o bağlantıyı verir.
pub fn link(text: &str) -> Option<String> {
    let text = text.trim();
    let secure = text.starts_with("https://")
        || text.starts_with(SEALED)
        || (!SECURE && text.starts_with("http://"));
    if !secure || text.contains(char::is_whitespace) {
        return None;
    }
    let path = text.split(['?', '#']).next()?.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".gif"]
        .iter()
        .any(|end| path.ends_with(end))
        .then(|| text.to_owned())
}
fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(SECURE)
            .timeout_global(Some(Duration::from_secs(120)))
            .build(),
    )
}
/// Şifreli dosyanın türü sunucuya söylenmez.
pub fn mime(sealed: bool) -> &'static str {
    if sealed {
        "application/octet-stream"
    } else {
        "image/jpeg"
    }
}
/// Dosya anahtarı bağlantının `#` sonrasında, yalnız şifreli mesajın içinde taşınır.
pub fn sealed_link(url: &str, secret: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    format!("{SEALED}{rest}#{secret}")
}
pub fn upload(slot: &SlotResult, jpeg: &[u8], sealed: bool) -> Result<()> {
    let mut request = agent()
        .put(&slot.put.url)
        .header("Content-Type", mime(sealed));
    for header in &slot.put.headers {
        request = request.header(header.name.as_str(), header.value.replace(['\r', '\n'], ""));
    }
    request.send(jpeg)?;
    Ok(())
}
pub fn fetch(url: &str) -> Result<Pixels> {
    let sealed = url
        .strip_prefix(SEALED)
        .map(|rest| rest.split_once('#').ok_or("Dosya anahtarı yok"))
        .transpose()?;
    let scheme = if SECURE { "https" } else { "http" };
    let address = match sealed {
        Some((rest, _)) => format!("{scheme}://{rest}"),
        None => url.to_owned(),
    };
    let mut response = agent().get(&address).header("User-Agent", "Turna").call()?;
    let data = response
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_vec()?;
    let data = match sealed {
        Some((_, secret)) => crate::omemo::open_file(&data, secret)?,
        None => data,
    };
    Ok(pixels(decode(&data)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links() {
        assert!(link("https://a.org/x/Kuş.JPG?k=1").is_some());
        assert!(link("bak https://a.org/x.jpg").is_none());
        assert!(link("https://a.org/x.pdf").is_none());
        assert!(link("file:///etc/x.jpg").is_none());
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
