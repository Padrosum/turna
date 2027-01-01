<p align="center">
  <img src="src/bird.svg" alt="" width="88">
</p>
<h1 align="center">Turna</h1>
<p align="center"><strong>Linux’ta ve Android’de XMPP hesabınla Türkçe sohbet et.</strong></p>
<p align="center">
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-linux-x86_64.tar.gz"><strong>Linux için indir</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-arm64.apk"><strong>Android için indir</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest">Sürüm notları</a>
</p>

Turna, mevcut XMPP (Jabber) hesabınla bire bir ve gruplarda yazışabileceğin bir sohbet uygulaması. Sunucunu sen seçersin. Kişi listen giriş yaptığında gelir. Yeni birine yazmak için adresini bilmen yeterli.

<p align="center">
  <img src="docs/chat.png" width="66%" alt="Linux’ta solda kişi listesi, sağda Ada ile sohbet">
  <img src="docs/mobilechat.png" width="31%" alt="Dar ekranda tek bir konuşma ve listeye dönüş düğmesi">
</p>

*Örnek konuşmalarla masaüstü ve dar ekran önizlemeleri.*

## Sohbet ederken

- **Taslaklarını kaybetmeden sohbet değiştir.** Birine cevap yazarken başka bir konuşmaya geçersen dönünce yazdığını bulursun.
- **Yeni mesajları listeden takip et.** Son mesajı, saatini ve okunmamış mesaj sayısını bir arada gör.
- **Grup kur, arkadaşlarını davet et.** Yeni gruplar listelenmez ve yalnızca davetle girilir. Katıldığın gruplar hesabında saklanır, yeniden giriş yapınca geri gelir.
- **Fotoğraf gönder.** Turna fotoğrafı küçültür ve konum gibi gizli bilgileri siler. Gelen fotoğraf sen dokununca iner.
- **Uygulama kapalıyken de haberdar ol.** Turna arka planda bağlı kalır, yeni mesajı bildirir ve kopan bağlantıyı kendisi kurar.
- **Ekranına göre kullan.** Bilgisayarda kişiler ve sohbet yan yana durur. Telefonda konuşma tüm ekranı kaplar. **Geri** ile listeye dönersin.

## İlk mesajını gönder

1. **Turna’yı kur.** Linux x86_64 arşivini boş bir klasöre çıkar. O klasörde terminal açıp `./install.sh` çalıştır ve uygulama menüsünden **Turna**’yı aç. Android 8 ve üzeri ARM64 telefonlarda APK’yı indirip aç ve kurulumu onayla.
2. **Hesabınla giriş yap.** XMPP adresini (`ad@ornek.org`) ve parolanı gir. Hesabın yoksa önce bir XMPP sağlayıcısından hesap edinmen gerekir.
3. **Bir kişi seç.** Listede yoksa adres alanına tam XMPP adresini yazıp **Sohbet aç**’a bas. Mesajını **Gönder** veya Enter ile yolla.

## Gruplar

Adres alanına bir grup adı yazıp **Gruba katıl**’a bas. O adda bir grup yoksa kendi sunucunda yenisi kurulur. Başka bir sunucudaki grup için tam adresini yaz (`grup@konferans.ornek.org`). Grubu açıp **Davet et** ile arkadaşını çağırabilirsin. Parolalı gruplar henüz desteklenmiyor.

## Arka planda

- **Android** bağlantıyı açık tutmak için kalıcı, sessiz bir bildirim gösterir. Uygulamayı son kullanılanlardan silsen de mesajlar gelir. Telefon uyurken gecikme olmaması için listedeki **Arka plana izin ver** düğmesine dokun. Telefonu yeniden başlattığında Turna’yı bir kez açman gerekir.
- **Linux** pencereyi kapattığında sistem tepsisinde çalışmayı sürdürür. Tamamen kapatmak için tepsi menüsündeki veya listedeki **Kapat**’ı kullan. Bildirimler için `notify-send`, fotoğraf seçmek için `zenity` veya `kdialog` gerekir.

## Bir sonraki açılışta

Başarılı bir girişten sonra Turna son hesabını hatırlar. Uygulamayı yeniden açtığında adresini ve parolanı yazmadan aynı sunucuya bağlanırsın. İnternet bağlantısının kesilmesi kayıtlı hesabını silmez.

- **Linux** giriş bilgilerini masaüstünün parola anahtarlığında tutar. Bunun için Secret Service ve `secret-tool` gerekir. Anahtarlığa erişilemezse Turna seni uyarır.
- **Android** giriş bilgilerini Android Keystore’daki bir anahtarla şifreleyerek uygulamanın özel alanına kaydeder.

Paylaşılan bir cihazda işin bittiğinde **Çıkış**’a bas. Bağlantı kurulamadıysa giriş ekranındaki **Kayıtlı hesabı unut** ile de hesabı kaldırabilirsin.

## Mesajların nerede kalır?

Turna her sohbetin son 500 mesajını yalnızca açık oturum boyunca bellekte tutar. **Çıkış yaptığında veya uygulama tamamen kapandığında mesajlar ve taslaklar silinir.** Sunucudaki eski bire bir yazışmalarını geri yüklemez. Gruplarda son 50 mesaj sunucudan gelir.

Gönderdiğin fotoğraf sunucunun dosya alanına yüklenir. Bağlantısını bilen herkes onu açabilir, saklama süresini sunucun belirler.

Turna ile sunucun arasındaki bağlantı STARTTLS ile şifrelenir. Bu sürümde uçtan uca şifreleme (OMEMO) yoktur. Sunucu mesajlarını okuyabilir ve saklayabilir.

## Sık sorulanlar

<details>
<summary>Giriş yapamıyorum. Sunucu adresini nereye yazmalıyım?</summary>

Giriş ekranındaki **Sunucu ayarları** bölümüne sağlayıcının verdiği adresi yaz. Örneğin `xmpp.ornek.org:5222`. XMPP adresin aynı kalsın. Linux sunucuyu otomatik arar. Android varsayılan olarak hesabındaki alan adını ve 5222 bağlantı noktasını kullanır.

</details>

<details>
<summary>Yeni sürümleri nasıl alırım?</summary>

Turna açılışta ve açıkken altı saatte bir GitHub’da yeni sürüm arar. Giriş ekranından veya sohbet listesinden elle de kontrol edebilirsin. Bu sorgu hesap bilgilerini ve mesajlarını içermez.

Linux güncellemeyi doğrulayıp kurar. Yeni sürüm bir sonraki açılışta çalışır. Android 10 ve üzeri cihazlarda Turna yeni APK’yı indirip doğrular. **Kur** düğmesine dokunup Android’in onay ekranını izle. Android 8 ve 9’da düğme indirme bağlantısını tarayıcıda açar.

Uygulama açılmıyorsa yukarıdaki bağlantıdan güncel APK’yı indirip mevcut kurulumun üzerine yükleyebilirsin.

</details>

<details>
<summary>Fotoğraf gönderemiyorum. Neden?</summary>

Sunucunun dosya yüklemeyi (XEP-0363) desteklemesi gerekir. Desteklemiyorsa Turna bunu sohbette söyler. Mesajın konuşmada görünmesi, karşı tarafın teslim aldığı veya okuduğu anlamına gelmez.

</details>

---

[Bir sorun bildir](https://github.com/Padrosum/turna/issues) · [Geliştirici notları](docs/GELISTIRME.md) · [Tüm sürümler](https://github.com/Padrosum/turna/releases)
