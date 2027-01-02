<p align="center">
  <img src="src/bird.svg" alt="" width="88">
</p>
<h1 align="center">Turna</h1>
<p align="center"><strong>Linux’ta, Windows’ta ve Android’de XMPP hesabınla Türkçe sohbet et.</strong></p>
<p align="center">Türkçe · <a href="README.en.md">English</a></p>
<p align="center">
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-x86_64.AppImage"><strong>Linux için indir</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-windows-x86_64-kurulum.exe"><strong>Windows için indir</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-arm64.apk"><strong>Android için indir</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest">Sürüm notları</a>
</p>
<p align="center">
  <a href="https://rookieenough.github.io/Orion-Data/app/?id=turna"><img src="site/img/orion-store.webp" alt="Orion Store’dan indir" height="56"></a>
</p>

Turna, XMPP (Jabber) ile bire bir ve gruplarda yazışabileceğin, kişilerini sesli ve görüntülü arayabileceğin bir sohbet uygulaması. Hesabın yoksa uygulamanın içinden ücretsiz açabilirsin; önerilen sunucu [jabber.de](https://www.jabber.de). Başka bir sunucudaki hesabınla da girebilirsin. Kişi listen giriş yaptığında gelir. Yeni birine yazmak için adresini bilmen yeterli.

<p align="center">
  <img src="docs/chat.png" width="49%" alt="Aydınlık temada solda sohbet listesi, sağda Ada ile şifreli sohbet">
  <img src="docs/chat-dark.png" width="49%" alt="Aynı sohbet karanlık temada">
</p>

*Örnek konuşmalarla aydınlık ve karanlık tema.*

## Sohbet ederken

- **Taslaklarını kaybetmeden sohbet değiştir.** Birine cevap yazarken başka bir konuşmaya geçersen dönünce yazdığını bulursun.
- **Geçmişin hep yanında.** Mesajların cihazında şifreli saklanır, internet yokken de açılır. Eski bir mesajı arayıp bulur, yedeğini alırsın.
- **Kişilerini yönet.** Kişi ekle, gelen isteği kabul et veya geri çevir, adını değiştir, kimin çevrimiçi olduğunu gör.
- **Profil fotoğrafı koy.** Seni kişilerine ekleyenler görür. Onların fotoğrafı da sohbet listende çıkar.
- **İstemediğini engelle.** Engellediğin kişi sana yazamaz ve çevrimiçi olduğunu göremez. Engel bütün cihazlarında geçerlidir.
- **Yeni mesajları listeden takip et.** Son mesajı, saatini ve okunmamış mesaj sayısını bir arada gör. Önemli sohbetleri başa sabitle.
- **Uçtan uca şifreli yazış.** Karşı tarafın uygulaması OMEMO destekliyorsa mesajların, fotoğrafların, dosyaların ve sesli mesajların yalnız ikinizin cihazlarında açılır.
- **Grup kur, arkadaşlarını davet et.** Yeni gruplar listelenmez ve yalnızca davetle girilir. Katıldığın gruplar hesabında saklanır, yeniden giriş yapınca geri gelir. Üyeleri görür, yönetici atar, üye çıkarır ve grubun adını değiştirirsin.
- **Kaldığın yerden diğer cihazında devam et.** Yazdıkların, gelenler, okuduğun sohbetler ve grupların aynı hesaptaki cihazlar arasında eşitlenir.
- **Emoji ekle.** Mesaj alanının yanındaki gülen yüze dokunup seç. Yalnız emojiden oluşan mesajlar büyük görünür.
- **Yanıtla, kopyala, düzelt, tepki ver.** Mesaja dokun: emojiyle tepki ver, alıntılayarak yanıtla, metnini kopyala veya kendi mesajını düzenle.
- **Okunduğunu gör.** Karşı taraf yazarken “yazıyor…”, mesajların altında “İletildi” ve “Okundu” görünür. İstersen kendi bilgini göndermeyi kapatırsın.
- **Mesajını geri al.** Mesaja dokun, **Benden sil** veya **Herkesten sil**’i seç.
- **Dosya ve video gönder.** Ataşa dokun, 100 MB’a kadar her tür dosyayı seç. Gelen dosya İndirilenler’e kaydedilir ve oradan açılır.
- **Sesli mesaj gönder.** Mikrofona dokun, konuş, istersen önce dinle, sonra gönder. Gelen sesli mesaj sohbetin içinde çalar.
- **Sesli veya görüntülü ara.** Sohbetin üstündeki telefona ya da kameraya dokun. Ayrıntısı [Sesli arama](#sesli-arama) ve [Görüntülü arama](#görüntülü-arama) bölümlerinde.
- **Fotoğraf gönder.** Turna fotoğrafı küçültür ve konum gibi gizli bilgileri siler. Gelen fotoğraf sen dokununca iner.
- **Uygulama kapalıyken de haberdar ol.** Turna arka planda bağlı kalır, yeni mesajı bildirir ve kopan bağlantıyı kendisi kurar.
- **Görünümünü seç.** Aydınlık, karanlık veya sistemle aynı tema, dört renk ve dört yazı boyutu **Ayarlar**’da. Turna cihazın Türkçeyse Türkçe, değilse İngilizce açılır. Dili de oradan değiştirebilirsin.
- **Ekranına göre kullan.** Bilgisayarda kişiler ve sohbet yan yana durur. Telefonda konuşma tüm ekranı kaplar. **Geri** ile listeye dönersin.

## İlk mesajını gönder

1. **Turna’yı kur.** Dosyanı aşağıdaki [Kurulum](#kurulum) bölümünden seç.
2. **Giriş yap veya hesap aç.** Hesabın yoksa **Yeni hesap aç**’a dokun, sunucunu seç, bir ad ve parola belirle. Hesabın varsa adresini (`ad@ornek.org`) ve parolanı gir. Hesabın jabber.de, uuxo.net, movim.eu veya TurnaChat’teyse sunucuyu seçip yalnız adını yazman yeterli.
3. **Bir kişi seç.** **Kişiler**’e geç. Listede yoksa tam XMPP adresini yazıp **Kişilere ekle**’ye veya doğrudan **Sohbet aç**’a bas. Mesajını **Gönder** veya Enter ile yolla.

## Kurulum

| Cihaz | Ne yapacaksın? |
|---|---|
| **Linux** (x86_64) | [AppImage](https://github.com/Padrosum/turna/releases/latest/download/Turna-x86_64.AppImage)’ı indir, dosyaya çalıştırma izni ver ve aç: `chmod +x Turna-x86_64.AppImage`. Kurulum istemez. |
| **Linux**, menüye kurarak | [Arşivi](https://github.com/Padrosum/turna/releases/latest/download/Turna-linux-x86_64.tar.gz) boş bir klasöre çıkar, içinde `./install.sh` çalıştır. |
| **Windows** 10 (1809) ve üzeri, 64 bit | [Kurulum dosyasını](https://github.com/Padrosum/turna/releases/latest/download/Turna-windows-x86_64-kurulum.exe) indirip aç. Yönetici izni istemez. |
| **Android** 8 ve üzeri, ARM64 | [APK](https://github.com/Padrosum/turna/releases/latest/download/Turna-arm64.apk)’yı indirip aç ve kurulumu onayla. |

- Linux dosyaları glibc 2.35 ve sonrasıyla çalışır: Ubuntu 22.04, Debian 12 ve daha yenileri.
- Windows, yayıncıyı tanımadığını söyleyen mavi bir uyarı gösterebilir, çünkü kurulum dosyasında ücretli bir yayıncı sertifikası yok. **Ek bilgi**, sonra **Yine de çalıştır**’a bas. Dosyayı yalnız buradan indir.

## Kişiler

- **Ekle.** Adresini yazıp **Kişilere ekle**’ye bas. Karşı taraf onaylayana kadar “Onay bekleniyor” yazar. Onaylayınca birbirinizin çevrimiçi olduğunu görürsünüz.
- **İstekleri yanıtla.** Seni eklemek isteyenler listenin başında çıkar, **Kabul et** veya **Geri çevir**’i seç.
- **Adını değiştir veya çıkar.** Sohbetin üstündeki bilgi düğmesine dokun. Liste hesabında durur, diğer cihazların da aynısını görür.

Yeşil nokta çevrimiçi, turuncu nokta uzakta demektir.

## Sesli arama

Bir kişinin sohbetini açıp sağ üstteki telefona dokun. Arama sürerken üstte bir çubuk durur: süreyi görür, mikrofonunu susturur, telefonda hoparlöre geçer ve aramayı bitirirsin. Bu sırada yazışmaya devam edebilirsin.

- **Gelen arama** uygulama arka plandayken de çalar. Bildirimden yanıtlar veya reddedersin. Birden çok cihazın varsa hepsi çalar, birinde yanıtlayınca diğerleri susar.
- **Yalnız tanıdıkların çaldırabilir.** Kişilerinde olmayan ve yazışmadığın birinin araması sessizce “Cevapsız sesli arama” olarak yazılır.
- **Ses şifrelidir** (DTLS-SRTP) ve mümkünse iki cihaz arasında doğrudan akar. Aramanın anahtarı OMEMO ile doğrulanmaz, bu yüzden sunucunun araya girmeyeceğine güvenirsin.
- **IP adresin görünür.** Birini aradığında veya aramasını yanıtladığında karşı taraf ve sunucu IP adresini görebilir. Yanıtlamadığın aramada adresin karşı tarafa gitmez.
- **Farklı ağlarda sunucunun yardımı gerekebilir.** Örneğin biriniz mobil verideyken bağlantı, sunucunda arama aktarıcısı (STUN/TURN) yoksa kurulamayabilir. TurnaChat’te bu aktarıcı var.
- **Linux’ta** ses için `pacat` gerekir: Ubuntu ve Debian’da `pulseaudio-utils`, Arch’ta `libpulse` paketi.

Turna, Conversations ve Dino’nun da kullandığı arama standardını (Jingle) konuşur. Bu iki uygulamayla arama henüz denenmedi. Grup araması yok.

## Görüntülü arama

Sohbetin sağ üstündeki kameraya dokun. Karşı taraf yanıtlayana kadar yalnız kendini görürsün, görüntün ancak bağlantı kurulunca gider.

- **Görüntülü gelen aramayı** kamerayla veya yalnız sesle yanıtlayabilirsin. Bildirimdeki “Yanıtla” kamerayı da açar.
- **Kameranı arama sürerken** kapatıp açabilirsin. Telefonda ön ve arka kamera arasında geçebilirsin.
- **Sol üstteki ok** görüntüyü küçültür, sohbete dönersin. Üstteki çubuğa dokununca geri gelir.
- **Sesli arama sonradan görüntülüye çevrilemez.** Kapatıp kamerayla yeniden ara.
- **Kalite bağlantıya göre değişir.** En çok 640×480 ve saniyede 20 karedir. Bir saatlik görüşme her yönde yaklaşık 550 MB’a kadar veri harcar.
- **Karşı tarafın Turna’sı eskiyse** görüntülü araman çalmaz. Ya güncellemesini iste ya da sesli ara.
- **Linux’ta** kamera için `ffmpeg` gerekir.

Karşıdaki uygulama H.264 konuşmuyorsa veya görüntü akışını önceden bildirmiyorsa arama yalnız sesle sürer.

## Sohbet geçmişi ve yedek

Mesajlar bu cihazda, anahtarı parola anahtarlığında (Android’de Keystore korumasında) duran şifreli bir dosyada saklanır. Turna açılınca sohbetlerin bağlantı kurulmadan görünür, sonra yalnız kaçırdıkların iner.

- **Ara.** **Sohbetler**’deki kutuya yaz, sonuca dokununca o mesaja gidersin. Yalnız bu cihazda saklanan mesajlarda aranır.
- **Süreyi seç.** **Ayarlar**’da süresiz, 1 yıl veya 1 ay. Süresi dolan mesajlar yalnız bu cihazdan silinir.
- **Bir sohbetin geçmişini sil.** Bilgi düğmesindeki **Geçmişi sil** yalnız bu cihazı etkiler. Gruptan ayrılınca da o grubun bu cihazdaki geçmişi silinir.
- **Fotoğraflar.** Açtıkların da şifreli saklanır. Toplam 500 MB’ı aşınca en uzun süredir bakmadıkların silinir, sunucuda duruyorsa yeniden iner.

**Yedek al**, mesajlarını belirlediğin parolayla şifreleyip İndirilenler’e `.yedek` dosyası olarak yazar. **Yedekten yükle** onları aynı hesapla girdiğin başka bir cihaza taşır, oradakileri silmez. Yeni cihazda açılamayan eski şifreli mesajlar da böylece okunur.

- Parolayı unutursan yedek açılamaz.
- Fotoğraflar, dosyalar, hesap parolan ve şifreleme anahtarların yedeğe girmez.
- **Benden sil** ile sildiğin mesaj yedekten geri gelmez. **Geçmişi sil** ile temizlediğin sohbet gelir.
- Bu dosya sunucuya gönderilmez.

**Otomatik yedek**, telefonun kaybolduğunda mesajlarını geri getirir. **Ayarlar**’dan açarsın, başta kapalıdır. Turna sana 24 karakterlik bir kurtarma kodu verir, mesajlarını bu kodla cihazında şifreler ve günde bir kez sunucuna yükler. Yeni cihazında aynı hesapla girince kodu yazman yeter.

- **Kodu cihazının dışında sakla.** Kaybedersen yedek açılamaz.
- **Sunucun mesajlarını okuyamaz.** Yedeğin boyutunu ve zamanını görür.
- **Yedek sonsuza kadar durmaz.** Sunucular yüklenen dosyayı bir süre sonra siler, TurnaChat’te bu süre iki haftadır. Turna yedeği en geç dört günde bir yeniler. Cihazın bundan uzun kapalı kalırsa yedek silinmiş olabilir.
- Sunucunun dosya göndermeyi desteklemesi gerekir.

## Gruplar

**Yeni grup**’a bas, bir ad ver ve davet edeceklerini seç. Listende olmayan birini adresiyle ekleyebilirsin. Uçtan uca şifreleme baştan açıktır, istersen kapat. Grup listelenmez, yalnız davet edilenler girebilir.

Var olan bir gruba girmek için tam adresini (`grup@konferans.ornek.org`) yazıp **Gruba katıl**’a bas. Sonradan birini çağırmak için grubu açıp **Davet et**’i kullan. Parolalı gruplar henüz desteklenmiyor.

Üyeleri görmek için grubu açıp sağ üstteki bilgi düğmesine dokun.

| Yetki | Yapabilecekleri |
|---|---|
| **Kurucu** | Grubun adını değiştirir, yönetici ve kurucu atar, herkesi çıkarır. Kurucu başka bir kurucuyu Turna’dan çıkaramaz. |
| **Yönetici** | Üyeleri çıkarır. |
| **Üye** | Yazar ve üyeleri görür. |

- Yetkili olduğun üyeye dokununca seçenekler açılır.
- Çıkarılan kişi davet edilmeden geri giremez ve sonraki mesajları okuyamaz. Eski mesajlar onun cihazında kalır.

## Profil fotoğrafı

**Ayarlar**’ın başındaki **Fotoğraf seç**’e bas. Turna fotoğrafı ortasından kare keser, küçültür ve konum gibi gizli bilgileri siler. **Kaldır** ile silersin.

Fotoğrafını seni kişilerine ekleyenler görür (XEP-0084). Fotoğraf uçtan uca şifreli değildir, sunucun da görebilir.

## Kişi engelleme

Sohbeti aç, sağ üstteki bilgi düğmesine dokun, **Engelle**’yi seç ve onayla. Aynı yerden veya sohbetin altından engeli kaldırabilirsin.

- Engeli sunucun uygular (XEP-0191), bu yüzden diğer cihazlarında da geçerlidir. Sunucun desteklemiyorsa Turna bunu söyler.
- Karşı tarafa engellendiği bildirilmez ama mesajlarının iletilmediğini fark edebilir.
- Ortak gruplarda yazdıkları görünmeye devam eder.

## Sohbet sabitleme

Sohbeti aç, sağ üstteki bilgi düğmesine dokun ve **Sohbeti başa sabitle**’yi aç. Sabitlediğin sohbetler listenin başında, iğne simgesiyle durur. Sabitleme yalnız o cihazda geçerlidir.

## Açık gruplar

**Gruplar** sekmesine bir konu yaz ve **Ara**’ya bas. Turna, kendi sunucundaki ve diğer sunuculardaki herkese açık grupları listeler. Birine dokununca açıklamasını görür, **Gruba katıl** ile girersin.

- Aradığın sözcük, sunucun üzerinden [search.jabber.network](https://search.jabber.network) dizinine gider. Bu dizin Turna’ya ait değildir ve oraya kayıtlı olmayan grupları göstermez.
- Açık grupta yazdıkların şifrelenmez, herkes okuyabilir. Grubun yöneticileri adresini görebilir.
- Açık gruplarda yalnız adın geçince bildirim gelir. Kendi kurduğun davetli gruplarda her mesajda gelir.

## Sunucunu yönet

Hesabın sunucunun yöneticisiyse **Ayarlar**’da **Sunucuyu yönet** düğmesi çıkar. Oradan davet bağlantısı oluşturur, üyeleri ve kimin çevrimiçi olduğunu görür, parola sıfırlar veya hesap silersin. Normal üyeler bu bölümü görmez, isteklerini sunucu da reddeder. Prosody ile denendi; üyelerin tam listesi için sunucuya [küçük bir eklenti](server/mod_turna_users.lua) gerekir, yoksa yalnız çevrimiçi olanlar görünür.

## Uçtan uca şifreleme

Turna, Conversations, Gajim ve Dino’nun da kullandığı OMEMO’yu (XEP-0384, `eu.siacs.conversations.axolotl`) konuşur.

- Karşı tarafın OMEMO anahtarı varsa şifreleme ilk mesajda kendiliğinden açılır. Gruplarda bunun için bütün üyelerin anahtarı olmalı ve grup üyeye özel olmalıdır.
- Sohbetin üstündeki **kilit** durumu gösterir. Dokununca şifrelemeyi açıp kapatır, cihazların parmak izlerini görürsün.
- Şifreleme açıkken anahtar bulunamazsa Turna mesajı şifresiz göndermez, metni sana geri verir. Şifreli sohbetteki şifresiz mesajlar **şifresiz** diye işaretlenir.
- Yeni cihazlara ilk görüldüklerinde güvenilir. Emin olmak için parmak izlerini karşılaştırıp **Doğrula**’ya bas. Birini doğruladıktan sonra o kişinin yeni cihazları onayını bekler.
- Yeni giriş yaptığın cihaz, girişten önceki şifreli mesajları açamaz. OMEMO böyle çalışır. Onları [yedekle](#sohbet-geçmişi-ve-yedek) taşıyabilirsin.

**Neyi korumaz?** Sunucun kiminle, ne zaman ve ne kadar yazıştığını, grup adını ve üyelerini görür. Ayrıca şifrelemenin dayandığı [`rusty-ratchet`](https://crates.io/crates/rusty-ratchet) kitaplığı bağımsız bir güvenlik denetiminden geçmedi. Hayati gizlilik gerekiyorsa denetlenmiş bir uygulama kullan.

## Cihazların arasında

Cihazlarında aynı hesapla giriş yapman yeterli, ayrıca bir ayar yok.

- Bir cihazdan yazdığın mesaj diğerinde de görünür.
- Bir cihazda okuduğun sohbet diğerinde de okunmuş sayılır, bildirimi kalkar.
- Yeni cihazda son yazışmaların kendiliğinden gelir. Öncesi için sohbetin başındaki **Daha eski mesajlar**’a dokun.
- Katıldığın veya ayrıldığın grup diğer cihazda da açılır veya kapanır.

Bunun için sunucunun mesaj kopyalarını (XEP-0280), mesaj arşivini (XEP-0313) ve kişisel kayıtları (XEP-0163) desteklemesi gerekir. Yaygın sunucuların çoğunda bunlar vardır. Taslaklar cihazda kalır.

## Sesli mesaj

Yazı kutusu boşken sağdaki mikrofona dokun. **Durdur** kaydı bitirir ve önce dinlemene izin verir, **Gönder** hemen yollar, **Vazgeç** siler. Bir kayıt en çok 10 dakika sürer.

- Mikrofon yalnız kayıt sırasında açıktır. Android’de uygulamadan çıkarsan kayıt durur, o ana kadarki bölüm seni bekler.
- Gelen ses sen dokununca iner. Çözülmüş hâli cihazında dosya olarak saklanmaz.
- Kayıt AAC (`.m4a`) biçimindedir. Opus, MP3 ve AMR gibi biçimlerde gelen sesler de çalar.
- Linux’ta kayıt ve çalma için `ffmpeg` gerekir. Windows’ta ek bir şey gerekmez.

## Dosya ve video

Ataş düğmesi her tür dosyayı **olduğu gibi** gönderir. Dosya olarak seçtiğin fotoğraf küçültülmez ve konum bilgisi de içinde kalır, bunu istemiyorsan kamera düğmesini kullan.

- Sınır 100 MB’dır. Sunucunun sınırı daha düşükse o geçerlidir ve Turna bunu söyler.
- Gelen dosya sen dokununca iner. Video, belge ve benzeri dosyalar ikinci dokunuşta açılır. Program, betik ve web sayfası gibi çalışabilen dosyaları Turna açmaz, yalnız kaydeder.
- Şifreli sohbette dosyanın adı sunucuya verilmez, karşı taraf da onu `dosya.pdf` gibi görür. Sunucu yalnız boyutunu ve uzantısını öğrenir.
- Android’de dosya indirmek için Android 10 veya üstü gerekir.

## Yanıt, düzenleme ve tepki

Mesaja dokununca altında seçenekler çıkar. Açık fotoğrafta **Seçenekler** düğmesini kullan.

- **Kopyala** mesajın metnini panoya koyar. Fotoğraf, dosya ve sesli mesajda çıkmaz.
- **Yanıtla** mesajı alıntılar. Yanıtı (XEP-0461) desteklemeyen uygulamalar alıntıyı `>` ile başlayan satır olarak görür.
- **Düzenle** kendi metin mesajlarında vardır, değişen mesajda “düzenlendi” yazar. Düzenlemeyi (XEP-0308) desteklemeyen uygulamalarda yeni metin ayrı bir mesaj olarak görünür. Karşı taraf eski metni görmüş olabilir.
- **Tepki** için emojilerden birine dokun, aynısına yeniden dokununca geri alınır (XEP-0444). Mesaj başına bir tepkin olur.

Şifreli sohbette yanıtın ve düzenlemenin metni de şifrelidir. **Tepkinin emojisi ve hangi mesaja bağlı olduğu şifrelenmez**, sunucu bunları görebilir. Şifreli bir mesajın şifresiz gelen düzenlemesi uygulanmaz.

## Yazıyor, iletildi ve okundu

- **İletildi** mesajın karşı tarafın uygulamasına ulaştığını, **Okundu** sohbetin açıldığını gösterir. Yazının altında durduğu mesajdan öncekiler için de geçerlidir. Karşı tarafın uygulaması desteklemiyorsa veya bilgiyi kapattıysa hiçbir şey yazmaz.
- Gruplarda yalnız kimin yazdığı görünür, okundu bilgisi yoktur.
- **Ayarlar**’daki **Yazdığımı ve okuduğumu bildir**’i kapatırsan karşı taraf bunları görmez. Mesajın sana ulaştığı yine bildirilir.
- Listende olmayan ve hiç yazmadığın birine bu bilgilerin hiçbiri gitmez. Bu bilgiler şifrelenmez, sunucu görebilir.

## Mesaj silme

- **Herkesten sil** yalnız kendi mesajlarında vardır. Karşı tarafa ve diğer cihazlarına silme isteği (XEP-0424) gider, mesajın yerinde “Bu mesaj silindi” yazar. İsteği desteklemeyen uygulamalarda mesaj görünmeyi sürdürür. Karşı taraf mesajı silinmeden önce okumuş olabilir.
- **Benden sil** mesajı yalnız bu cihazdan kaldırır, yeniden açılışta da geri gelmez.

Sunucun mesajın kopyasını arşivinde tutmayı sürdürebilir. Gönderilmiş fotoğrafın dosyası da sunucunun saklama süresi dolana kadar kalır.

## Hesap açabileceğin sunucular

| Sunucu | Hesap açma | Gizlilik ve koşullar |
| --- | --- | --- |
| **jabber.de** (önerilen) | Turna’nın içinden | [jabber.de](https://www.jabber.de/datenschutz/) |
| **uuxo.net** | Turna’nın içinden | [uuxo.net](https://uuxo.net/datenschutz) |
| **movim.eu** | Kendi sitesinden, Turna sayfayı açar | [join.movim.eu](https://join.movim.eu/account/register) |
| **TurnaChat** (`turnachat.duckdns.org`) | Turna’nın içinden, yalnız davetle | Turna’nın kendi sunucusu |

Hepsi ücretsizdir. İlk üçü Turna’dan bağımsız işletilir. TurnaChat’te hesap açarken sana verilen tek kullanımlık davet bağlantısını **Davet** alanına yapıştır. TurnaChat adresleri `ad@turnachat.duckdns.org` biçimindedir. Eski `ad@151.145.60.84` hesapları çalışmayı sürdürür, onlarla tam adresini yazarak girersin. Farklı sunuculardaki hesaplar birbiriyle yazışabilir. Parolanı unutursan Turna geri getiremez, bu yüzden bir yere kaydet.

## Arka planda

- **Android** bağlantıyı açık tutmak için kalıcı, sessiz bir bildirim gösterir. Uygulamayı son kullanılanlardan silsen de mesajlar gelir. Telefon uyurken gecikme olmaması için **Ayarlar**’daki **Arka plana izin ver** düğmesine dokun. Telefonu yeniden başlatınca veya Turna güncellenince bağlantı kendiliğinden kurulur.
- **Linux** pencereyi kapattığında sistem tepsisinde çalışmayı sürdürür. Tamamen kapatmak için tepsi menüsündeki **Kapat**’ı veya **Ayarlar**’daki **Turna’yı kapat**’ı kullan. Bildirimler için `notify-send`, fotoğraf ve dosya seçmek için `zenity` veya `kdialog`, sesli mesaj için `ffmpeg`, renkli emoji için Noto Color Emoji yazı tipi gerekir.
- **Windows** pencereyi kapattığında görev çubuğundaki simgelerin arasında çalışmayı sürdürür. Kapatmak için simgeye sağ tıklayıp **Kapat**’ı seç.

## Bir sonraki açılışta

Başarılı bir girişten sonra Turna son hesabını hatırlar. Uygulamayı yeniden açtığında adresini ve parolanı yazmadan aynı sunucuya bağlanırsın. İnternet bağlantısının kesilmesi kayıtlı hesabını silmez.

- **Linux** giriş bilgilerini masaüstünün parola anahtarlığında tutar. Bunun için Secret Service ve `secret-tool` gerekir. Anahtarlığa erişilemezse Turna seni uyarır.
- **Windows** giriş bilgilerini Kimlik Bilgileri Yöneticisi’nde tutar. Turna’yı kaldırmak hesabını ve geçmişini silmez, önce **Çıkış** yap.
- **Android** giriş bilgilerini Android Keystore’daki bir anahtarla şifreleyerek uygulamanın özel alanına kaydeder.

Paylaşılan bir cihazda işin bittiğinde **Ayarlar**’dan **Çıkış**’a bas. Bağlantı kurulamadıysa giriş ekranındaki **Kayıtlı hesabı unut** ile de hesabı kaldırabilirsin.

## Mesajların nerede kalır?

Cihazında, **Ayarlar**’da seçtiğin süre boyunca şifreli olarak ([ayrıntılar](#sohbet-geçmişi-ve-yedek)). Dosyada mesajların zamanı ve sırası dışındaki bilgiler şifrelidir. Taslaklar saklanmaz.

Sunucun da bir kopyayı kendi belirlediği süre boyunca arşivinde tutabilir. Yeni bir cihazda ilk geçmiş oradan gelir.

**Çıkış** geçmişi, fotoğrafları ve şifreleme anahtarlarını bu cihazdan siler ve cihazını hesabının listesinden kaldırır. Saklamak istiyorsan önce yedek al.

Gönderdiğin fotoğraf, dosya ve sesli mesaj sunucunun dosya alanına yüklenir. Şifreli sohbette dosya da şifrelidir, sunucu içeriğini göremez. Şifresiz sohbette bağlantısını bilen herkes dosyayı açabilir.

Turna ile sunucun arasındaki bağlantı her zaman STARTTLS ile şifrelenir. Uçtan uca şifreleme kapalıysa sunucu mesajlarını okuyabilir ve saklayabilir.

## Sık sorulanlar

<details>
<summary>Giriş yapamıyorum. Sunucu adresini nereye yazmalıyım?</summary>

Giriş ekranındaki **Sunucu ayarları** bölümüne sağlayıcının verdiği adresi yaz. Örneğin `xmpp.ornek.org:5222`. XMPP adresin aynı kalsın. Linux ve Windows sunucuyu otomatik arar. Android varsayılan olarak hesabındaki alan adını ve 5222 bağlantı noktasını kullanır.

</details>

<details>
<summary>Yeni sürümleri nasıl alırım?</summary>

Turna açılışta ve açıkken altı saatte bir GitHub’da yeni sürüm arar. Giriş ekranından veya **Ayarlar**’dan elle de kontrol edebilirsin. Bu sorgu hesap bilgilerini ve mesajlarını içermez.

Linux ve Windows güncellemeyi doğrulayıp kurar, AppImage de kendini yeniler. Yeni sürüm bir sonraki açılışta çalışır. Android 10 ve üzeri cihazlarda Turna yeni APK’yı indirip doğrular. **Kur** düğmesine dokunup Android’in onay ekranını izle. Android 8 ve 9’da düğme indirme bağlantısını tarayıcıda açar.

Uygulama açılmıyorsa yukarıdaki bağlantıdan güncel APK’yı indirip mevcut kurulumun üzerine yükleyebilirsin.

</details>

<details>
<summary>Fotoğraf gönderemiyorum. Neden?</summary>

Sunucunun dosya yüklemeyi (XEP-0363) desteklemesi gerekir. Desteklemiyorsa Turna bunu sohbette söyler. Mesajın altında **İletildi** yazmıyorsa karşı tarafa ulaştığı bilinmiyor demektir.

</details>

## Lisans

Turna özgür yazılımdır, [GNU GPL 3.0](LICENSE) ile dağıtılır. Kullanabilir, inceleyebilir, değiştirebilir ve paylaşabilirsin. Değiştirdiğin sürümü dağıtırsan kaynak kodunu da aynı lisansla vermelisin. Yazı tipi [Padros](https://github.com/Padrosum/padros-font) da GPL 3.0 lisanslıdır. Bilgisayar sürümleri görüntülü aramada Cisco’nun [OpenH264](https://github.com/cisco/openh264) kütüphanesini kullanır, bildirimi [docs/OPENH264-LICENSE.txt](docs/OPENH264-LICENSE.txt) dosyasındadır.

---

[Bir sorun bildir](https://github.com/Padrosum/turna/issues) · [Geliştirici notları](docs/GELISTIRME.md) · [Tüm sürümler](https://github.com/Padrosum/turna/releases)
