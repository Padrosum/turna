# Turna

Rust ve Slint ile Linux ve Android için Türkçe bir XMPP istemcisi. Mevcut bir XMPP hesabı gerekir.

## Kullanım

[Son sürüm](https://github.com/Padrosum/turna/releases/latest) sayfasından Linux x86_64 arşivini indir. Boş bir klasöre açıp `./install.sh` çalıştır. Uygulama menüsünden veya `~/.local/bin/turna` ile başlat. Android 8 ve üstünde ARM64 için `Turna-arm64.apk` dosyasını kullan. Girişte tam adresi (`ad@ornek.org`) ve parolayı yaz. Listeden bir kişi seç veya yeni sohbet alanına bir XMPP adresi yazıp **Aç** düğmesine bas. Enter ile mesaj gönderebilirsin. Dar ekranda **Geri** ile listeye dön.

Linux otomatik olarak _xmpp-client._tcp SRV kaydını arar. Android hesap alan adını cihazın DNS çözümleyicisiyle çözer ve 5222 numaralı bağlantı noktasını kullanır. Servis sağlayıcın farklı bir sunucu kullanıyorsa **Sunucu ayarları** bölümüne örneğin `xmpp.ornek.org:5222` gir. El ile girilen sunucuda ilk IPv4 adresi, yoksa ilk IPv6 adresi kullanılır. Sertifika hesap alan adına göre denetlenir.

## Güncellemeler

Turna başlangıçta ve açıkken altı saatte bir GitHub Releases üzerinden kararlı sürümü kontrol eder. Giriş ekranında veya sohbet listesinde sürüm satırına dokunarak kontrolü yineleyebilirsin. Bu istekler GitHub'a gider. Hesap bilgileri ve sohbetler gönderilmez.

- Uygulamadaki açık anahtar, `turna.update` dosyasının Ed25519 imzasını doğrular. Yeni paketin SHA-256 özeti imzalı kayıtla karşılaştırılır.
- Linux'ta çalıştırılabilir dosyanın adı `turna` olmalı ve bulunduğu dizine yazabilmelisin. Yeni sürüm otomatik kurulur, uygulamayı kapatıp açınca etkinleşir. Açık sohbetlerin kapanmaması için yeniden başlatma sana bırakılır.
- Android 10 ve üstünde yeni APK indirilip doğrulanır. Kur düğmesi Android'in kurulum ekranını açar. Gerekirse Turna için uygulama yükleme izni ver. Android 8 ve 9'da düğme GitHub'daki APK bağlantısını tarayıcıda açar.
- Linux'ta `turna --check-update` yalnızca sürümü sorgular. `turna --verify-release` iki paketi de indirip doğrular, kurulum yapmaz.

## Kapsam

- STARTTLS ve sistemden bağımsız webpki kökleri kullanılır. Sunucuyla bağlantı şifrelidir. **Uçtan uca şifreleme yoktur.** Sunucu mesajları okuyabilir ve saklayabilir.
- Kişi listesi girişte alınır. Bire bir metin, okunmamış mesaj sayısı, sohbet başına ayrı taslak ve yerel saat desteklenir. Balon, mesajın bağlantıya yazıldığını gösterir. Teslim veya okundu makbuzu yoktur.
- Geçmiş ve parolalar diske yazılmaz. Her sohbette son 500 mesaj tutulur. Çıkışta, bağlantı kopunca veya uygulama kapanınca oturum verileri silinir. Arşiv eşitleme, otomatik yeniden bağlanma, arka plan servisi, grup sohbeti ve dosya gönderimi bu sürümde yoktur.
- İlk geliştirme sürümüdür. Gerçek cihazda ve harici hizmette kullanım doğrulanmadı. Önizlemelerdeki kişiler ve mesajlar kurgusaldır.

## Derleme

Linux x86_64 için Rust 1.100 ile `cargo build --release --locked`. Çıktı `target/release/turna`. Wayland veya X11 gerekir. Başka dağıtımlarda glibc uyumu için kaynaktan derleme gerekebilir.

Android için JDK, SDK Platform 35, Build Tools 35.0.0 ve NDK r27d kullanıldı. `JAVA_HOME`, `ANDROID_HOME`, `ANDROID_NDK_ROOT` yollarını tanımla.

```sh
rustup target add aarch64-linux-android
cargo install cargo-apk --version 0.11.0 --locked
./android.sh --release
```

Yerel test anahtarı `target/turna-test.keystore` altındadır. Yeniden üretirsen kurulu sürümün üzerine güncelleme yapılamaz. Dağıtım için ayrı anahtar ve `CARGO_APK_RELEASE_KEYSTORE`, `CARGO_APK_RELEASE_KEYSTORE_PASSWORD` gerekir.

## Doğrulama

`cargo test --release` adres testlerini çalıştırır. `python3 tls_test.py` OpenSSL yardımıyla geçici sertifika oluşturur ve yerel XMPP sunucusunda STARTTLS, SASL, kaynak bağlama, kişi listesi ve Türkçe mesaj alışverişini sınar. Yalnız test derlemesi yerel sertifika deposunu etkinleştirir.

`TURNA_PREVIEW=chat cargo run --release --features preview` örnek konuşmayı gösterir, `target/preview.ppm` kaydeder ve kapanır. Giriş için `login` kullan.

## Sürüm hazırlama

Sürümü Cargo.toml içinde artırıp Cargo.lock dosyasını güncelle. Android için aynı imza anahtarını kullan. `./package.sh` sonrasında `TURNA_SIGNING_KEY` ile depo dışında tutulan Ed25519 özel anahtarını seçip `./sign.sh` çalıştır. Yeni bir çatalda önce güncelleme deposu adresini ve `src/update.pub` içindeki 32 baytlık açık anahtarı değiştir. GitHub'da `vX.Y.Z` etiketine `turna.update`, `turna`, `Turna-arm64.apk`, iki tar.gz arşivi ve `SHA256SUMS` dosyasını birlikte ekle.
