# Turna geliştirici notları

## Derleme

Linux x86_64 için Rust 1.100 ile `cargo build --release --locked`. Çıktı `target/release/turna`. Wayland veya X11 gerekir. Başka dağıtımlarda glibc uyumu için kaynaktan derleme gerekebilir.

Android için JDK, SDK Platform 35, Build Tools 35.0.0 ve NDK r30 kullanıldı. `JAVA_HOME`, `ANDROID_HOME`, `ANDROID_NDK_ROOT` yollarını tanımla.

```sh
rustup target add aarch64-linux-android
./android.sh aarch64
```

Betik Rust kitaplığını derler, `android/` altındaki Java katmanını ve manifesti ekleyip APK'yı imzalar. Çıktı `target/release/apk/turna-aarch64.apk`. Öykünücü için `x86_64` kullan.

Yerel test anahtarı `target/turna-test.keystore` altındadır. Yeniden üretirsen kurulu sürümün üzerine güncelleme yapılamaz. Dağıtım için ayrı anahtar ve `CARGO_APK_RELEASE_KEYSTORE`, `CARGO_APK_RELEASE_KEYSTORE_PASSWORD` gerekir.

Android grafik kitaplığının gerektirdiği C++ işlevleri için NDK r30 kullan. Eski araç takımıyla 0.2.0 açılırken `__hash_memory` çözümlenemedi. `build.rs` Android üzerinde çözümlenemeyen işlevler varsa derlemeyi durdurur.

## Doğrulama

`cargo test --release` adres ve güncelleme testlerini çalıştırır. Linux Secret Service için `cargo test --release --lib keyring_cycle -- --ignored` ayrı deneme kaydıyla saklama, okuma ve silmeyi doğrular. `python3 server_test.py` Docker'da geçici bir Prosody sunucusu açar. STARTTLS, mesaj, grup kurma, davet, fotoğraf yükleme ve indirme, sunucu yeniden başlayınca geri bağlanma ve yanlış parolayı sınar. `python3 server_test.py serve` aynı sunucuyu elle deneme için açık tutar. Yalnız test derlemesi yerel sertifika deposunu etkinleştirir.

`TURNA_PREVIEW=chat cargo run --release --features preview` örnek konuşmayı gösterir, `target/preview.ppm` kaydeder ve kapanır. Giriş için `login` kullan.

## Yapı

- `src/net.rs` ayrı iş parçacığında XMPP oturumunu yürütür ve `Update` olayları yayar.
- `src/shared.rs` arayüzü uyandırır ve kullanıcının hangi sohbete baktığını bilir. Yoklama zamanlayıcısı yoktur, boştayken işlemci kullanılmaz.
- `src/desktop.rs` ve `src/android.rs` aynı işlevlerin iki sürümüdür (bildirim, fotoğraf seçimi).
- Android'de bağlantı `LinkService` ön plan servisiyle yaşar. Ekran kapanınca durum `PARKED` içinde bekler. Süreç ölürse servis kayıtlı hesapla arayüzsüz yeniden bağlanır.

## Sürüm hazırlama

Sürümü Cargo.toml içinde artırıp Cargo.lock dosyasını güncelle. Android için aynı imza anahtarını kullan. `./package.sh` sonrasında `TURNA_SIGNING_KEY` ile depo dışında tutulan Ed25519 özel anahtarını seçip `./sign.sh` çalıştır. Yeni bir çatalda önce güncelleme deposu adresini ve `src/update.pub` içindeki 32 baytlık açık anahtarı değiştir. GitHub'da `vX.Y.Z` etiketine `turna.update`, `turna`, `Turna-arm64.apk`, iki tar.gz arşivi ve `SHA256SUMS` dosyasını birlikte ekle.
