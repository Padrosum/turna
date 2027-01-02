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

`cargo test --release` adres ve güncelleme testlerini çalıştırır. Linux Secret Service için `cargo test --release --lib keyring_cycle -- --ignored` ayrı deneme kaydıyla saklama, okuma ve silmeyi doğrular. `python3 server_test.py` Docker'da geçici bir Prosody sunucusu açar. STARTTLS, mesaj, grup kurma, davet, fotoğraf yükleme ve indirme, aynı hesabın iki cihazı arasında eşitleme, ağ kesilince kaçan mesajlar, sunucu yeniden başlayınca geri bağlanma, yanlış parola ve OMEMO'yu sınar. Her test kendi sunucusunda, hepsi aynı anda koşar. `only_authors_retract` sunucusuz koşar: `cargo test --lib --features tls-test only_authors`. Tek sunucu testi için adını ver: `python3 server_test.py encrypted_chats`. `foreign_client`, `tests/omemo_peer.py` içindeki bağımsız slixmpp-omemo istemcisiyle uyumu doğrular. `foreign_call`, `tests/call_peer.py` içindeki bağımsız slixmpp ve aiortc istemcisiyle iki yönde arama yapar. `python3 server_test.py serve` aynı sunucuyu elle deneme için açık tutar. Yalnız test derlemesi yerel sertifika deposunu etkinleştirir.

`TURNA_PREVIEW=chat cargo run --release --features preview` örnek konuşmayı gösterir, `target/preview.ppm` kaydeder ve kapanır. Giriş için `login` kullan. `chat-dark`, `chat-settings`, `chat-newgroup`, `chat-keys`, `chat-people`, `chat-find`, `chat-backup`, `chat-person`, `chat-spare1` (kapalı), `chat-spare2` (hesapta yedek var), `chat-spare3` (açık), `chat-call1` (gelen), `chat-call2` (çalan), `chat-call3` (süren) ve `mobile` sözcükleri birleştirilebilir.

## Yapı

- `src/net.rs` ayrı iş parçacığında XMPP oturumunu yürütür ve `Update` olayları yayar.
- Eşitleme `net.rs` içindedir. Canlı mesaj, diğer cihazın kopyası (Carbons) ve arşiv (MAM) tek yerden, `deliver` üzerinden geçer ve bir kez gösterilir. Okunma durumu hesabın özel `urn:xmpp:mds:displayed:0` kaydında (XEP-0490) arşiv kimliğiyle tutulur. Kopya ve arşiv yalnız kendi sunucumuzdan kabul edilir.
- `src/omemo.rs` OMEMO anahtarlarını, oturumlarını, güven kararlarını ve son 5000 çözülmüş metni tutar. Dosyalar AES-256-GCM ile şifrelidir, anahtarı `Login::key` alanında anahtarlıkta durur. Gönderimden önce kasa diske yazılır. `net.rs` mesajları `outbox` içinde bekletir, `plan` eksik cihaz listesi ve paketleri ister. Geçmişten gelen şifreliler sayfa bitince zaman sırasıyla çözülür.
- `src/store.rs` geçmişi tutar: kasanın yanında `<hash>.db` (SQLite, WAL). Anahtarlar kasa anahtarından HKDF ile türetilir. İçerik AES-256-GCM, sohbet ve mesaj kimlikleri anahtarlı HMAC etiketidir, açıkta yalnız zaman ve sıra kalır. Silinen satır içeriksiz bir iz bırakır, arşivdeki kopyası bu sayede geri gelmez. Yedek biçimi (`pack`, `unpack`) de buradadır.
- `src/net/past.rs` belleği depoya bağlar. Her olaydan sonra `commit` mesajları ve arşiv imlecini tek işlemde yazar. İmleç yalnız eksik kalmadığında ilerler. Açılışta imleçten sonrası istenir. Bağlantı yokken gelen komutlar `offline` içinden geçer.
- Otomatik yedek `src/net/spare.rs` içindedir. Yedek `store::pack` ile kurtarma koduyla şifrelenir, HTTP yükleme (XEP-0363) ile gönderilir. Adresi ve zamanı hesabın özel `urn:turna:yedek:0` kaydında, cihaz başına bir öğede durur (`whitelist`). Kod yalnız cihazın şifreli deposundaki `yedek` notundadır. Geri yükleme bütün cihazların yedeğini dener, kodun açtıklarını birleştirir. `spare_backup` sınaması kaybolan cihazı canlandırır.
- Kişi listesi `src/net/people.rs`, arayüzü, arama ve yedek sayfaları `src/people.rs` içindedir. Başka uygulamaların roster grupları korunur.
- Profil fotoğrafı (XEP-0084) `src/net/face.rs` içindedir. Önce görsel, sonra bilgisi yayımlanır, ikisi de `presence` erişimlidir. Gelen görselin SHA-1 özeti kimliğiyle karşılaştırılır. Fotoğraflar `Shelf` içinde `profil:<kimlik>` adıyla şifreli durur.
- Engelleme (XEP-0191) `src/net/people.rs` içindedir ve sunucuda uygulanır. Boş `unblock` isteği bütün engelleri kaldırır, hiç gönderilmez.
- Grup yönetimi `src/net/crew.rs` içindedir. Ad değişirken önce sunucudaki ayar formu alınır, diğer ayarlar aynen geri gönderilir. Ad önce grubun kendisinden, yoksa yer iminden okunur.
- Arama kutuları `query-heard` ve `target-heard` üzerinden okunur. Android klavyesindeki bitmemiş sözcük `query` içinde görünmez.
- Yanıt, düzenleme, tepki, yazıyor ve okundu bilgisi `src/net/about.rs` içindedir, arayüz tarafı `src/talk.rs`. `Change::fits` düzenlemenin yazandan geldiğini ve şifreli mesajın şifresiz değişmediğini denetler. Arşiv sondan başa geldiği için hedefi henüz gelmemiş değişiklik `later` içinde bekler. Bu bilgiler yalnız `knows` doğruysa gönderilir.
- Android’de yazı kutusunu Turna değiştirdiğinde `State::rewrite` kullanılır. Klavye yenilenmezse yarım kalan sözcüğünü sonraki mesaja yazar.
- Silme (XEP-0424) `net.rs` içinde `erase` ve `retracted` ile yapılır. `Gone::hits`, isteğin mesajı yazandan geldiğini denetler. Yalnız bu cihazdan silinenler kasada `hidden` kümesinde durur.
- Hesap açma (XEP-0077) `register` içindedir ve yalnız ad ile parola isteyen sunucularda çalışır. Önerilen sunucular `app.slint` içindeki `Servers` bileşenindedir. movim.eu uygulamadan kayıt kabul etmez, sitesi açılır. `cargo test --lib --features tls-test public_servers -- --ignored` ilk üçünün kayıt yanıtını denetler, hesap açmaz. TurnaChat’in adresi `app.slint` içindeki `Ours` altındadır. Davet kodu kayıttan önce `urn:xmpp:pars:0` ile gönderilir (XEP-0445). `joins_turnachat` iki davetle gerçek sunucuda hesap açar, açtığı hesapları sonra sil.
- Sunucu yönetimi `net/desk.rs` içindedir (XEP-0133 komutları, davet için XEP-0401). Yönetici olduğumuz, sunucunun bize gösterdiği komutlardan anlaşılır. Prosody kayıtlı üyeleri listelemez, bunu `server/mod_turna_users.lua` ekler: dosyayı `plugin_paths` klasörüne koy, `modules_enabled` içine `admin_adhoc`, `invites_adhoc` ve `turna_users` yaz, Prosody’yi yeniden başlat.
- Açık grup araması `net/places.rs` içindedir (XEP-0433, `api@search.jabber.network`; kendi sunucumuz için disco). Dizin yanıtı yabancıların metnidir, kısaltılıp tek satıra indirilir. `Meta.open` olan grupta yalnız adımız geçince bildirim gider. `finds_places` bir davetle gerçek dizinde arar, açtığı hesabı sonra sil.
- Emoji yazı tipleri `color_emoji` içinde seçilir. Android’de adı “emoji” geçen bütün sistem yazı tipleri kullanılır, çünkü bayraklar ayrı dosyadadır ve ad üreticiye göre değişir.
- Renkler ve yazı boyutu `app.slint` içindeki `Theme` üzerinden okunur. Bileşene sabit renk yazma. Seçimler `look.json` dosyasındadır.
- `src/shared.rs` arayüzü uyandırır ve kullanıcının hangi sohbete baktığını bilir. Yoklama zamanlayıcısı yoktur, boştayken işlemci kullanılmaz.
- `src/desktop.rs` (Linux), `src/windows.rs` ve `src/android.rs` aynı işlevlerin üç sürümüdür (bildirim, fotoğraf ve dosya seçimi, kaydetme, ses).
- Bağlantının türünü `photo::kind` uzantısından belirler. Uzantısı tanınmayan açık bağlantı, yalnız gönderen onu dosya (XEP-0066) olarak işaretlediyse dosya sayılır. Açılabilen türler `photo::opens` listesindedir, çalışabilen dosya eklenmez.
- Sesli mesajın kayıt ve çalma durumu `src/voice.rs` içindedir. Yükleme fotoğrafla aynı yoldan gider (`net.rs`, `Media`). Android’de `MediaRecorder` ve `MediaPlayer`, Linux’ta `ffmpeg` ve `ffplay` çalışır. Linux’ta çözücü dosya başlığından seçilir, çalma listeleri reddedilir.
- Linux ses denemesi gerçek mikrofonu açmadan boş bir aygıtla yapılır: `pactl load-module module-null-sink sink_name=turna_test`, ardından `PULSE_SOURCE=turna_test.monitor PULSE_SINK=turna_test cargo test --lib records_and_plays -- --ignored`. Bitince modülü `pactl unload-module` ile kaldır.
- Sesli arama üç parçadır. `src/net/call.rs` çaldırmayı (XEP-0353) ve Jingle oturumunu, `src/net/jingle.rs` SDP ile Jingle arasındaki çeviriyi, `src/call.rs` WebRTC bağlantısını ve sesi yürütür. Arayüzü `src/ring.rs` içindedir. Platform katmanı `Mixer` üzerinden yalnız 48 kHz tek kanal ses alıp verir (`call_on`, `call_mic`, `call_off`): Linux’ta `pacat`, Windows’ta `cpal`, Android’de `LinkService` içindeki `AudioRecord` ve `AudioTrack`. Mikrofon, bağlantı kurulmadan açılmaz.
- Görüntülü arama `src/lens.rs` içindeki `Lens` üzerinden yürür: kameradan gelen kare `filmed` ile sıkıştırılır, ağdan gelen `arrived` ile çözülür, ikisi de `faces` ile çizilir. Kareler `Update` kuyruğuna girmez, `shared::paint` yalnız iki resmi yeniler. Bilgisayarda OpenH264 (BSD-2, kaynaktan derlenir), Android’de `Lens.java` içindeki Camera2 ve MediaCodec çalışır. Kamera Linux’ta `ffmpeg`, Windows’ta `MediaFrameReader` ile açılır (`film`, `film_off`).
- `webrtc` 0.17 birden çok akışı ancak SSRC’leri Jingle’da bildirilmişse eşleştirir. Bildirmeyen istemciyle arama sese düşer (`foreign_video` sınar). Kayıp oranına göre hız 120 kbit ile 1,2 Mbit arasında değişir.
- Görüntü sınamaları gerçek kamerayı açmaz: `video_calls` ve `foreign_video` çizilmiş kare, `cargo test --lib films -- --ignored` ise ffmpeg’in deneme görüntüsünü kullanır. Arama ekranını `TURNA_PREVIEW=chat-video-call3` gösterir.
- STUN ve TURN adresleri yalnız hesabın sunucusundan alınır (XEP-0215), üçüncü taraf bir sunucuya düşülmez. Yankıyı Android’de sistem, diğerlerinde `sonora` siler.
- `webrtc` 0.17.1, `webrtc-data` ve `webrtc-sctp` 0.17.5 ile derlenmez. `Cargo.lock` içinde ikisi de 0.17.1’de durur, `cargo update` sonrasında `--precise 0.17.1` ile geri al.
- Arama sesi denemesi de boş aygıtla yapılır: yukarıdaki komutta `records_and_plays` yerine `call_sound` yaz.
- Android'de bağlantı `LinkService` ön plan servisiyle yaşar. Ekran kapanınca durum `PARKED` içinde bekler. Süreç ölürse servis kayıtlı hesapla arayüzsüz yeniden bağlanır.

Bağlanmayan aramayı `TURNA_CALL_LOG=1 turna` ile incele. Adımlar ve adres türleri hata çıktısına yazılır, IP, ad ve parola yazılmaz. `TURNA_TEST_TURN=adres:kapı` ile `relays_sound` yalnız aktarıcı üzerinden bağlanmayı sınar.

## Sürüm hazırlama

Sürümü Cargo.toml içinde artırıp Cargo.lock dosyasını güncelle. Android için aynı imza anahtarını kullan. Windows dosyaları `.github/workflows/windows.yml` ile GitHub’da derlenip sınanır, main’e gönderilen kodun `turna-windows` çıktısını indirip iki `.exe` dosyasını `dist` içine koy. `./package.sh` Docker ister: Linux dosyası eski glibc için `linux/build.sh` ile Ubuntu 22.04 içinde derlenir. `./package.sh` sonrasında `TURNA_SIGNING_KEY` ile depo dışında tutulan Ed25519 özel anahtarını seçip `./sign.sh` çalıştır. Yeni bir çatalda önce güncelleme deposu adresini ve `src/update.pub` içindeki 32 baytlık açık anahtarı değiştir. GitHub'da `vX.Y.Z` etiketine `dist` içindeki üç `.update` dosyasını, `turna`, `turna.exe`, `Turna-*` ve `SHA256SUMS` dosyalarını birlikte ekle. Windows ve AppImage ayrı `.update` dosyası kullanır, çünkü 0.8 ve öncesi `turna.update` içinde yeni alan kabul etmez. Yayından sonra `turna --verify-release` hepsini denetler.

## Diller

- Arayüzün kaynak dili Türkçedir. İngilizcesi [src/words.rs](../src/words.rs) tablosundadır: `app.slint` içinde `Lang.t("…")`, Rust’ta `tr("…")`, değerli metinde `say!("{} …", değer)`. Yeni metni tabloya eklemezsen `every_text_has_english` sınaması kalır. Kişilerin yazdığı metin `tr`’ye verilmez. İngilizce önizleme için `LANG=en_US.UTF-8` ve boş bir `XDG_DATA_HOME` kullan.
