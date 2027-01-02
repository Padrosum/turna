//! Arayüzün dili. Kaynak dil Türkçedir, tablo her metnin İngilizcesini verir.
//! `{}` yerine değer gelir. Tabloda olmayan metin olduğu gibi gösterilir.
use std::{
    collections::HashMap,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

#[cfg(not(test))]
static ENGLISH: AtomicBool = AtomicBool::new(false);
// Aynı anda koşan sınamalar birbirinin dilini değiştirmesin.
#[cfg(test)]
thread_local! {
    static ENGLISH: AtomicBool = const { AtomicBool::new(false) };
}
static TABLE: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| PAIRS.iter().copied().collect());

pub fn english() -> bool {
    #[cfg(test)]
    return ENGLISH.with(|on| on.load(Ordering::Relaxed));
    #[cfg(not(test))]
    ENGLISH.load(Ordering::Relaxed)
}
/// Seçim 0 cihazın dili, 1 Türkçe, 2 İngilizce. Cihaz Türkçe değilse İngilizce kullanılır.
pub fn choose(choice: i32, device: &str) {
    let turkish = device.to_lowercase();
    let turkish = turkish == "tr" || turkish.starts_with("tr-") || turkish.starts_with("tr_");
    let on = choice == 2 || choice != 1 && !turkish && !device.is_empty();
    #[cfg(test)]
    ENGLISH.with(|it| it.store(on, Ordering::Relaxed));
    #[cfg(not(test))]
    ENGLISH.store(on, Ordering::Relaxed);
}
pub fn tr(text: &str) -> &str {
    if english() { find(text) } else { text }
}
fn find(text: &str) -> &str {
    TABLE.get(text).copied().unwrap_or(text)
}
/// " · " ile birleşen parçaları ayrı ayrı çevirir.
pub fn parts(text: &str) -> String {
    text.split(" · ").map(tr).collect::<Vec<_>>().join(" · ")
}
/// Değerleri sırayla yerine koyar. Değerin içindeki `{}` metin sayılır.
pub fn fill(text: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut values = values.iter();
    for (i, piece) in tr(text).split("{}").enumerate() {
        if i > 0
            && let Some(value) = values.next()
        {
            out += &value.to_string();
        }
        out += piece;
    }
    out
}
/// Sayılı metin. İngilizcede bir tane için ayrı karşılık vardır.
pub fn count(n: usize, text: &str) -> String {
    if n == 1 && english() {
        return find(&text.replacen("{}", "1", 1)).into();
    }
    fill(text, &[&n])
}
macro_rules! say {
    ($text:literal $(, $value:expr)+ $(,)?) => {
        $crate::words::fill($text, &[$(&$value),+])
    };
}
pub(crate) use say;

#[rustfmt::skip]
const PAIRS: &[(&str, &str)] = &[
    // Genel
    ("Vazgeç", "Cancel"), ("Geri", "Back"), ("Kapat", "Close"), ("Kopyala", "Copy"), ("Kopyalandı", "Copied"),
    ("Gönder", "Send"), ("Kaydet", "Save"), ("Sil", "Delete"), ("Ekle", "Add"), ("Ara", "Search"), ("Durdur", "Stop"),
    ("Turna'yı aç", "Open Turna"), ("Aç", "Open"), ("Sen", "You"),
    // Emoji rafları
    ("Yüzler", "Faces"), ("Eller ve kişiler", "Hands and people"), ("Kalpler", "Hearts"), ("Doğa", "Nature"),
    ("Yiyecek", "Food"), ("Etkinlik ve eşya", "Activities and objects"),
    // Arama
    ("Görüntülü arama, ", "Video call, "), ("Sesli arama, ", "Voice call, "),
    ("Görüntülü arama", "Video call"), ("Sesli arama", "Voice call"),
    ("Mikrofonu aç", "Unmute microphone"), ("Mikrofonu sustur", "Mute microphone"),
    ("Hoparlörü aç", "Turn on speaker"), ("Hoparlörü kapat", "Turn off speaker"),
    ("Kamerayı aç", "Turn on camera"), ("Kamerayı kapat", "Turn off camera"), ("Diğer kameraya geç", "Switch camera"),
    ("Reddet", "Decline"), ("Yanıtla", "Reply"), ("Aramayı yanıtla", "Answer"), ("Aramayı bitir", "End call"),
    ("Yalnız sesle yanıtla", "Answer with voice only"), ("Kamerayla yanıtla", "Answer with camera"),
    ("Kamerası kapalı", "Their camera is off"), ("Sohbete dön", "Back to chat"),
    ("Sesli ara", "Voice call"), ("Görüntülü ara", "Video call"),
    ("Aranıyor…", "Calling…"), ("Çalıyor…", "Ringing…"), ("Görüntülü arıyor", "Incoming video call"),
    ("Seni arıyor", "Incoming call"), ("Bağlantı koptu, bekleniyor…", "Connection lost, waiting…"), ("Bağlanıyor…", "Connecting…"),
    ("Cevapsız sesli arama", "Missed voice call"), ("Cevapsız görüntülü arama", "Missed video call"),
    ("Reddedilen sesli arama", "Declined voice call"), ("Reddedilen görüntülü arama", "Declined video call"),
    ("Sesli arama kurulamadı", "Voice call failed"), ("Görüntülü arama kurulamadı", "Video call failed"),
    ("{} meşgul.", "{} is busy."), ("{} aramayı reddetti.", "{} declined the call."),
    ("Yanıtlanmayan sesli arama", "Unanswered voice call"), ("Yanıtlanmayan görüntülü arama", "Unanswered video call"),
    ("{} aranamadı.", "Couldn't call {}."), ("{} yanıt vermedi.", "{} didn't answer."), ("Arama kesildi.", "The call was cut off."),
    ("Arama bağlantısı kurulamadı. Farklı ağlardaysanız sunucunun arama aktarıcısı (TURN) gerekebilir.", "Couldn't connect the call. If you're on different networks, your server may need a call relay (TURN)."),
    ("Karşı taraf görüntülü aramayı desteklemiyor, sesle sürüyor.", "The other person's app doesn't support video. The call continues with voice."),
    ("{} sesi olmayan bir arama başlattı, Turna bunu açamıyor.", "{} started a call without audio. Turna can't open it."),
    ("Karşı taraf aramayı reddetti.", "The other person declined the call."),
    ("Karşı tarafla arama bağlantısı kurulamadı.", "Couldn't connect the call."),
    ("Önce süren aramayı bitir.", "End the current call first."),
    ("Arama için telefon ayarlarından Turna'ya mikrofon izni ver.", "To call, allow Turna to use the microphone in your phone's settings."),
    ("Kamera açılamadı. Turna'nın kamera iznini kontrol et.", "Couldn't open the camera. Check Turna's camera permission."),
    ("Kamera açılamadı. Başka bir program kullanıyor olabilir.", "Couldn't open the camera. Another program may be using it."),
    ("Kamera açılamadı. Windows gizlilik ayarlarını kontrol et.", "Couldn't open the camera. Check Windows privacy settings."),
    ("Kamera kapandı.", "The camera stopped."),
    ("Görüntülü arama için ffmpeg kur.", "Install ffmpeg for video calls."),
    ("Arama sesi için pulseaudio-utils (Arch'ta libpulse) kur.", "For call audio, install pulseaudio-utils (libpulse on Arch)."),
    ("Mikrofon kapandı. Ses ayarlarını kontrol et.", "The microphone stopped. Check your sound settings."),
    ("Hoparlör açılamadı. Windows ses ayarlarını kontrol et.", "Couldn't open the speaker. Check Windows sound settings."),
    // Giriş
    ("Ücretsiz hesap aç.", "Open a free account."), ("Hesabınla oturum aç.", "Sign in with your account."),
    ("Sunucu", "Server"),
    ("Önerilen sunucu. Hesabın burada, hemen açılır.", "Suggested server. Your account opens right here."),
    ("Turna'nın kendi sunucusu. Hesap açmak için davet gerekir.", "Turna's own server. You need an invitation to open an account."),
    ("Hesabını movim.eu'nun sitesinde aç, sonra buradan giriş yap.", "Open your account on movim.eu's site, then sign in here."),
    ("Hesabın burada, hemen açılır.", "Your account opens right here."),
    ("Davet", "Invitation"), ("Davet bağlantısını yapıştır", "Paste the invitation link"),
    ("Kullanıcı adı", "Username"), ("Kullanıcı adı veya XMPP adresi", "Username or XMPP address"),
    ("ör. deniz", "e.g. alex"), ("ad veya ad@sunucu.org", "name or name@example.org"),
    ("Parola", "Password"), ("En az 10 karakter", "At least 10 characters"), ("Hesap parolan", "Your account password"),
    ("Parola tekrar", "Repeat password"),
    ("Parolanı unutursan Turna geri getiremez.", "Turna can't recover a forgotten password."),
    ("{}, Turna'dan bağımsız işletilir. Parolanı unutursan Turna geri getiremez.", "{} is run independently of Turna. Turna can't recover a forgotten password."),
    ("Yalnız ad yazarsan seçtiğin sunucu kullanılır:", "If you type only a name, this server is used:"),
    ("Sunucu (ör. xmpp.ornek.org:5222)", "Server (e.g. xmpp.example.org:5222)"),
    ("Kayıtlı hesabı unut", "Forget saved account"), ("Hesap siliniyor…", "Removing account…"),
    ("Bağlanıyor…   İptal et", "Connecting…   Cancel"), ("movim.eu'yu aç", "Open movim.eu"),
    ("Hesabı aç", "Open account"), ("Giriş yap", "Sign in"), ("Zaten hesabım var", "I already have an account"),
    ("Yeni hesap aç", "New account"), ("Sunucu ayarını gizle", "Hide server settings"), ("Sunucu ayarları", "Server settings"),
    ("Kullanıcı adını veya ad@sunucu.org biçiminde adresini yaz.", "Enter your username, or your address like name@example.org."),
    ("Parolanı gir.", "Enter your password."),
    ("Davet bağlantısını yapıştır. Davetin yoksa TurnaChat yöneticisinden iste.", "Paste the invitation link. If you don't have one, ask the TurnaChat admin."),
    ("Ad 2-32 karakter olmalı. Küçük harf, rakam, nokta, tire ve alt çizgi kullan.", "The name must be 2–32 characters. Use lowercase letters, digits, dots, hyphens and underscores."),
    ("Parola en az 10 karakter olmalı.", "The password must be at least 10 characters."),
    ("Parolalar aynı değil.", "The passwords don't match."),
    ("Tarayıcı açılamadı. Adres: {}", "Couldn't open the browser. Address: {}"),
    ("Sunucuya bağlanılamadı. Adını ve bağlantını kontrol et.", "Couldn't reach the server. Check its name and your connection."),
    ("Davet geçersiz, kullanılmış veya süresi dolmuş. Yeni bir davet iste.", "The invitation is invalid, used or expired. Ask for a new one."),
    ("Bu sunucu uygulamadan hesap açtırmıyor. Hesabını sunucunun sitesinden aç.", "This server doesn't open accounts from apps. Open one on its website."),
    ("Bu kullanıcı adı alınmış. Başka bir ad dene.", "That username is taken. Try another one."),
    ("Sunucu şu an yeni hesap açmıyor. Bir süre sonra tekrar dene.", "The server isn't opening new accounts right now. Try again later."),
    ("Sunucu hesabı açmadı. Başka bir ad veya daha güçlü bir parola dene.", "The server didn't open the account. Try another name or a stronger password."),
    ("Bağlanılamadı. Hesabını, parolanı ve sunucu adresini kontrol et.", "Couldn't connect. Check your account, password and server address."),
    ("Bağlantı kesildi. Yeniden giriş yap.", "Disconnected. Sign in again."),
    ("Bağlanılamadı. Hesabını ve sunucu adresini kontrol et.", "Couldn't connect. Check your account and server address."),
    ("Bağlantı sonlandı.", "The connection ended."),
    ("Kayıtlı hesap okunamadı. Tekrar giriş yapabilirsin.", "Couldn't read the saved account. You can sign in again."),
    ("Hesap kaydedilemedi. Cihazın anahtarlığını kontrol et.", "Couldn't save the account. Check your device's keyring."),
    ("Kayıt silinemedi. Anahtarlığı kontrol edip tekrar dene.", "Couldn't remove the account. Check the keyring and try again."),
    // Listeler
    ("Yeni grup", "New group"), ("Ayarlar", "Settings"), ("Bağlantı bekleniyor…", "Waiting for connection…"),
    ("Pil tasarrufu, telefon uyurken bildirimleri geciktirebilir.", "Battery saving can delay notifications while the phone sleeps."),
    ("Arka plana izin ver", "Allow in background"),
    ("Sohbetler", "Chats"), ("Kişiler", "Contacts"), ("Kişiler · ", "Contacts · "), ("Gruplar", "Groups"),
    ("Sohbetlerde ara", "Search chats"), ("Ara veya adres yaz", "Search or enter an address"),
    ("Kişilere ekle", "Add to contacts"), ("Sohbet aç", "Open chat"), ("Gruba katıl", "Join group"),
    ("Açık gruplarda ara", "Search public groups"), ("Aranıyor", "Searching"), ("Dizinde aranıyor…", "Searching…"),
    ("Kalabalık grupları göster", "Show popular groups"),
    ("Henüz sohbet yok. Kişiler bölümünden birini seç veya adresini yaz.", "No chats yet. Pick someone under Contacts or enter their address."),
    ("Sonuç yok. Yalnız bu cihazda saklanan mesajlarda aranır.", "No results. Only messages stored on this device are searched."),
    ("Bütün sunuculardaki açık gruplarda arar, ör. linux. Aradığın sözcük search.jabber.network dizinine gider.", "Searches public groups on all servers, e.g. linux. Your search term is sent to the search.jabber.network directory."),
    ("Böyle bir açık grup bulunamadı. Başka bir sözcük dene.", "No public group found. Try another word."),
    ("Kişi eklemek için adresini yaz, ör. deniz@jabber.de", "To add someone, enter their address, e.g. alex@jabber.de"),
    ("Listende böyle biri yok.", "No one like that in your list."),
    ("Mesajlar", "Messages"), ("Getiriliyor…", "Loading…"), ("Daha fazla göster", "Show more"),
    (", çevrimiçi", ", online"), ("Geri çevir", "Decline"), ("Kabul et", "Accept"),
    ("Bir sohbet seç", "Pick a chat"), ("Mesajların diğer cihazlarınla eşitlenir.", "Your messages stay in sync with your other devices."),
    ("Çevrimiçi", "Online"), ("Uzakta", "Away"), ("Meşgul", "Busy"), ("Çevrimdışı", "Offline"),
    ("Engellendi · {}", "Blocked · {}"), ("Seni eklemek istiyor", "Wants to add you"), ("Onay bekleniyor · {}", "Awaiting approval · {}"),
    ("{} kişi · {}", "{} people · {}"), ("{} kişi", "{} people"), ("1 kişi", "1 person"), ("Senin sunucunda", "On your server"),
    ("Mesaj silindi", "Message deleted"), ("Fotoğraf", "Photo"), ("Dosya", "File"), ("Video", "Video"), ("Sesli mesaj", "Voice message"),
    ("yazıyor…", "typing…"), ("{} yazıyor…", "{} typing…"), ("{} kişi yazıyor…", "{} people typing…"),
    // Sohbet
    ("Uçtan uca şifreli", "End-to-end encrypted"), ("Şifresiz", "Not encrypted"), ("Grup bilgisi", "Group info"), ("Kişi bilgisi", "Contact info"),
    ("Davet et", "Invite"), ("Gruptan ayrıl", "Leave group"), ("Ayrıl", "Leave"),
    ("Ayrılınca grubun bu cihazdaki geçmişi de silinir.", "Leaving also deletes this group's history from this device."),
    ("Seni kişilerine eklemek istiyor.", "Wants to add you as a contact."),
    ("Davet edilecek kişi · ad@sunucu", "Who to invite · name@server"),
    ("Henüz mesaj yok.", "No messages yet."),
    ("Henüz mesaj yok. Sunucun geçmişi saklamıyorsa eski mesajlar burada görünmez.", "No messages yet. If your server doesn't keep history, older messages won't appear here."),
    ("Eski mesajlar yükleniyor…", "Loading older messages…"), ("Daha eski mesajlar", "Older messages"),
    ("{} tepkisini geri al", "Take back {} reaction"), ("{} tepkisi ver", "React with {}"),
    ("Düzenle", "Edit"), ("Benden sil", "Delete for me"), ("Herkesten sil", "Delete for everyone"),
    ("Yanıt: ", "Reply: "), ("Yanıt: {}", "Reply: {}"), ("Mesajı düzenle", "Edit message"), ("kendine", "yourself"), ("dosya", "file"),
    ("Fotoğrafı büyüt", "Enlarge photo"), ("Gönderiliyor…", "Sending…"),
    ("Bu kişiyi engelledin. Yazışamazsınız.", "You blocked this person. You can't message each other."),
    ("Engeli kaldır", "Unblock"), ("Dosya veya video gönder", "Send a file or video"), ("Fotoğraf gönder", "Send a photo"),
    ("Emojileri kapat", "Close emoji"), ("Emoji ekle", "Add emoji"), ("Şifreli mesaj yaz", "Write an encrypted message"), ("Mesaj yaz", "Write a message"),
    ("Sesli mesaj kaydet", "Record a voice message"), ("Duraklat", "Pause"), ("Sesli mesajı dinle", "Play voice message"),
    ("Seçenekler", "Options"), ("Bu mesaj silindi", "This message was deleted"), ("şifresiz", "not encrypted"), ("düzenlendi", "edited"),
    ("Okundu", "Read"), ("İletildi", "Delivered"), ("İndir", "Download"), ("İndirildi · Aç", "Downloaded · Open"),
    ("İndirilenler klasöründe", "In your Downloads folder"), ("Fotoğrafı göster", "Show photo"), ("Yükleniyor…", "Loading…"),
    ("Alınamadı. Tekrar dene", "Couldn't get it. Try again"), ("Gönderilemedi. Tekrar dene.", "Couldn't send. Try again."),
    ("Eski bir mesaj", "An earlier message"), ("Silinen mesaj", "Deleted message"), ("{} · yalnızca sana", "{} · only to you"),
    ("Şifreli mesaj. Bu cihazda açılamıyor.", "Encrypted message. It can't be opened on this device."),
    ("Bu mesajı bu cihazdan gönderdin ama metni saklanmamış.", "You sent this message from this device, but its text wasn't kept."),
    ("Bu mesaj bu cihaz için şifrelenmemiş.", "This message wasn't encrypted for this device."),
    ("Şifreli mesajın göndereni bilinmiyor.", "The sender of this encrypted message is unknown."),
    ("Engellediğin bir cihazdan mesaj geldi.", "A message came from a device you blocked."),
    ("Bu mesaj çözülemedi.", "This message couldn't be decrypted."),
    ("Diğer cihazın", "Your other device"), ("{} seni bu gruba davet etti.", "{} invited you to this group."),
    ("{} seni gruba davet etti.", "{} invited you to the group."), ("{} yeni mesaj · {}", "{} new messages · {}"), ("Bir mesaj silindi", "A message was deleted"),
    ("Bu mesaj OMEMO ile şifreli. Okumak için OMEMO destekleyen bir uygulama gerekir.", "This message is encrypted with OMEMO. You need an app that supports OMEMO to read it."),
    ("Bir mesaj silindi, ama uygulaman silmeyi desteklemiyor.", "A message was deleted, but your app doesn't support deletion."),
    ("Adresi ad@sunucu.org biçiminde yaz.", "Enter the address like name@example.org."),
    ("Bu dosyayı açacak bir uygulama bulunamadı.", "No app found to open this file."),
    ("Bağlantı yok. Bağlanınca tekrar dene.", "No connection. Try again once you're connected."),
    ("Bağlantı yok. Bağlanınca tekrar gönder.", "No connection. Send again once you're connected."),
    ("Bu gruptan başka bir cihazında ayrıldın.", "You left this group on another device."),
    ("Grup adresini veya yeni grubun adını yaz.", "Enter a group's address or a name for a new group."),
    ("Davet edeceğin kişiyi ad@sunucu.org biçiminde yaz.", "Enter who to invite, like name@example.org."),
    ("Kişiyi ad@sunucu.org biçiminde yaz.", "Enter the person like name@example.org."),
    ("Gruba bir ad ver.", "Give the group a name."),
    ("Dosya indirilemedi. Bağlantını ve boş alanını kontrol et.", "Couldn't download the file. Check your connection and free space."),
    ("Bu dosya boş.", "This file is empty."), ("Dosya çok büyük. En çok 100 MB gönderebilirsin.", "The file is too big. You can send up to 100 MB."),
    ("Dosya okunamadı. Başka bir dosya dene.", "Couldn't read the file. Try another one."),
    ("Turna arka planda açık", "Turna is still running"),
    ("Mesajların gelmeye devam eder. Kapatmak için tepsi menüsünü veya listedeki Kapat düğmesini kullan.", "You'll keep getting messages. To quit, use the tray menu or Quit Turna in Settings."),
    ("Fotoğraf okunamadı. Başka bir görsel dene.", "Couldn't read the photo. Try another image."),
    ("Fotoğraf okunamadı. En çok 64 MB'lık bir görsel seç.", "Couldn't read the photo. Pick an image up to 64 MB."),
    ("Dosya veya video seç", "Choose a file or video"), ("Görseller", "Images"),
    ("Dosya seçmek için zenity veya kdialog kur.", "Install zenity or kdialog to choose files."),
    // Sesli mesaj
    ("Ses kaydedilemedi. Mikrofonu başka bir uygulama kullanıyor olabilir.", "Couldn't record. Another app may be using the microphone."),
    ("Sesli mesaj için telefon ayarlarından Turna'ya mikrofon izni ver.", "To record, allow Turna to use the microphone in your phone's settings."),
    ("Ses çalınamadı.", "Couldn't play the sound."), ("Sesli mesaj için ffmpeg kur.", "Install ffmpeg for voice messages."),
    ("Mikrofon açılamadı. Ses ayarlarını kontrol et.", "Couldn't open the microphone. Check your sound settings."),
    ("Mikrofon açılamadı. Windows ses ve gizlilik ayarlarını kontrol et.", "Couldn't open the microphone. Check Windows sound and privacy settings."),
    ("Ses kaydedilemedi. Tekrar dene.", "Couldn't record. Try again."), ("Bu ses dosyası desteklenmiyor.", "This audio file isn't supported."),
    ("Ses açılamadı.", "Couldn't open the sound."), ("Hazırlanıyor…", "Preparing…"),
    ("Arama sürerken sesli mesaj kaydedilemez.", "You can't record a voice message during a call."),
    ("Önce {} sohbetindeki kaydı gönder veya sil.", "First send or delete the recording in your chat with {}."),
    ("Arama bitince dinleyebilirsin.", "You can listen once the call ends."),
    ("Kayıt çok kısa. En az bir saniye konuş.", "The recording is too short. Speak for at least a second."),
    // Ayarlar
    ("Profil fotoğrafı", "Profile photo"), ("Değiştir", "Change"), ("Fotoğraf seç", "Choose photo"), ("Kaldır", "Remove"),
    ("Seni kişilerine ekleyenler görür.", "People who have you as a contact can see it."),
    ("Dil", "Language"), ("Tema", "Theme"), ("Sistem", "System"), ("Aydınlık", "Light"), ("Karanlık", "Dark"),
    ("Renk", "Colour"), ("Petrol yeşili", "Petrol green"), ("Göl mavisi", "Lake blue"), ("Kiremit", "Brick"), ("Menekşe", "Violet"),
    ("Yazı boyutu", "Text size"), ("Küçük", "Small"), ("Normal", "Normal"), ("Büyük", "Large"), ("Dev", "Huge"),
    ("Gizlilik", "Privacy"), ("Yazdığımı ve okuduğumu bildir", "Share typing and read status"),
    ("Kapalıyken kimse yazdığını ve mesajını okuduğunu görmez. Mesajın sana ulaştığı yine bildirilir.", "When off, no one sees that you're typing or have read their message. They are still told it was delivered."),
    ("Sohbet geçmişi", "Chat history"), ("Mesajlar ve açtığın fotoğraflar bu cihazda şifreli saklanır.", "Messages and photos you open are stored encrypted on this device."),
    ("Süresiz", "Forever"), ("1 yıl", "1 year"), ("1 ay", "1 month"),
    ("1 yıldan eski mesajlar bu cihazdan hemen silinir. Diğer cihazların etkilenmez.", "Messages older than 1 year are deleted from this device right away. Your other devices aren't affected."),
    ("1 aydan eski mesajlar bu cihazdan hemen silinir. Diğer cihazların etkilenmez.", "Messages older than 1 month are deleted from this device right away. Your other devices aren't affected."),
    ("Eskileri sil", "Delete old ones"),
    ("Otomatik yedek: kapalı", "Automatic backup: off"), ("Otomatik yedek: son deneme başarısız", "Automatic backup: last try failed"), ("Otomatik yedek: açık", "Automatic backup: on"),
    ("Yedek al", "Back up"), ("Yedekten yükle", "Restore from backup"),
    ("Bu sunucunun yöneticisisin.", "You are an admin of this server."), ("Sunucuyu yönet", "Manage server"), ("Uygulama", "App"),
    ("Turna'yı kapat", "Quit Turna"),
    ("Çıkış; hesabı, sohbet geçmişini ve şifreleme anahtarlarını bu cihazdan siler. Geçmişi saklamak için önce yedek al. Otomatik yedek açıksa kurtarma kodun sende olsun.", "Signing out deletes the account, chat history and encryption keys from this device. To keep your history, back up first. If automatic backup is on, make sure you have your recovery code."),
    ("Çıkış", "Sign out"), ("Evet, sil ve çık", "Yes, delete and sign out"),
    // Yedek
    ("Otomatik yedek", "Automatic backup"), ("Hesabında yedek var", "Your account has a backup"),
    ("Son yedek: {}. Kurtarma kodunu yaz, mesajların bu cihaza gelsin. Otomatik yedek aynı kodla burada da sürer.", "Last backup: {}. Enter your recovery code to bring your messages to this device. Automatic backup continues here with the same code."),
    ("Kurtarma kodun", "Your recovery code"),
    ("Bu kodu telefonunun dışında bir yere yaz. Cihazını kaybedersen mesajların yalnız bu kodla açılır. Kodu kaybedersen kimse geri getiremez.", "Write this code down somewhere other than your phone. If you lose your device, only this code opens your messages. If you lose the code, no one can recover it."),
    ("Yedekleniyor…", "Backing up…"), ("Son yedek alınamadı, Turna yeniden deneyecek.", "The last backup failed. Turna will try again."),
    (" Önceki yedek: ", " Previous backup: "), ("Son yedek: ", "Last backup: "),
    ("Mesajların bu cihazda bir kurtarma koduyla şifrelenir ve günde bir kez sunucuna yüklenir. Telefonun kaybolursa yeni cihazında aynı hesapla girip kodu yazman yeter.", "Your messages are encrypted on this device with a recovery code and uploaded to your server once a day. If you lose your phone, sign in to the same account on a new device and enter the code."),
    ("Sunucun mesajlarını okuyamaz; yedeğin boyutunu ve zamanını görür. Fotoğraflar, dosyalar ve hesap parolan yedeğe girmez.", "Your server can't read your messages. It sees the backup's size and time. Photos, files and your account password are not included."),
    ("Sunucular yüklenen dosyaları bir süre sonra siler. Turna yedeği birkaç günde bir yeniler. Cihazın uzun süre kapalı kalırsa yedek silinmiş olabilir.", "Servers delete uploaded files after a while. Turna renews the backup every few days. If your device stays off for long, the backup may be gone."),
    ("Geri yükle", "Restore"), ("Kodum yok, yeni yedek başlat", "I don't have the code, start a new backup"), ("Yeni kodla başlat", "Start with a new code"),
    ("Otomatik yedeği aç", "Turn on automatic backup"), ("Şimdi yedekle", "Back up now"), ("Otomatik yedeği kapat", "Turn off automatic backup"), ("Evet, kapat", "Yes, turn off"),
    ("Mesajların parolayla şifrelenip İndirilenler klasörüne yazılır. Fotoğraflar, dosyalar ve hesap parolan yedeğe girmez.", "Your messages are encrypted with a password and saved to your Downloads folder. Photos, files and your account password are not included."),
    ("Yedek parolası", "Backup password"), ("Parolayı unutursan yedek açılamaz, kimse geri getiremez.", "If you forget the password, the backup can't be opened and no one can recover it."),
    ("Yedeği oluştur", "Create backup"), ("Yedekteki mesajlar bu cihazdakilere eklenir, hiçbir şey silinmez.", "Messages in the backup are added to those on this device. Nothing is deleted."),
    ("Yedek hazırlanamadı.", "Couldn't prepare the backup."), ("Yedek İndirilenler klasöründe: {}", "Backup saved to your Downloads folder: {}"),
    ("Yedek kaydedilemedi. Boş alanı kontrol et.", "Couldn't save the backup. Check your free space."),
    ("Yedekteki bütün mesajlar zaten bu cihazda.", "Every message in the backup is already on this device."),
    ("{} mesaj geri yüklendi.", "{} messages restored."), ("1 mesaj geri yüklendi.", "1 message restored."),
    ("Yedek parolası en az 10 karakter olmalı.", "The backup password must be at least 10 characters."),
    ("Yedeğin parolasını gir.", "Enter the backup's password."), ("Kurtarma kodunu yaz.", "Enter your recovery code."),
    ("Bu dosya bir Turna yedeği değil.", "This file isn't a Turna backup."), ("Parola yanlış veya yedek bozuk.", "The password is wrong or the backup is damaged."),
    ("Yedek dosyası eksik veya bozuk.", "The backup file is incomplete or damaged."),
    ("Yedek okunamadı. Daha yeni bir Turna sürümüyle alınmış olabilir.", "Couldn't read the backup. It may come from a newer version of Turna."),
    ("Bu yedek başka bir hesaba ait.", "This backup belongs to another account."), ("Bu cihazda geçmiş saklanamıyor.", "History can't be stored on this device."),
    ("Sunucun dosya saklamayı desteklemiyor, otomatik yedek açılamaz.", "Your server doesn't store files, so automatic backup can't be turned on."),
    ("Otomatik yedek açılamadı. Boş alanı kontrol et.", "Couldn't turn on automatic backup. Check your free space."),
    ("Yedek sunucunun dosya sınırını aşıyor. Dosyaya yedek al.", "The backup is over your server's file size limit. Back up to a file instead."),
    ("Kod 24 harf ve rakamdan oluşur. Eksik veya fazla yazdın.", "The code has 24 letters and digits. You entered too few or too many."),
    ("Hesabında yedek bulunamadı.", "No backup found in your account."), ("Yedek dosyası indirilemedi. Sunucu silmiş olabilir.", "Couldn't download the backup. The server may have deleted it."),
    ("Kod bu yedeği açmadı. Yazdığını kontrol et.", "That code didn't open the backup. Check what you typed."),
    // Kişi ve grup sayfası
    ("Sohbeti başa sabitle", "Pin chat to top"), ("Grubun adı", "Group name"), ("ör. Hafta sonu gezisi", "e.g. Weekend trip"), ("Adı kaydet", "Save name"),
    ("Üyeler", "Members"), ("Üyeler · ", "Members · "), ("Yetkisini değiştirmek veya gruptan çıkarmak için üyeye dokun.", "Tap a member to change their role or remove them."),
    ("Yöneticiliği al", "Remove as admin"), ("Yönetici yap", "Make admin"), ("Kurucu yap", "Make owner"), ("Evet, tam yetki ver", "Yes, give full control"),
    ("Gruptan çıkar", "Remove from group"), ("Evet, çıkar", "Yes, remove"),
    ("Ekleme isteğini henüz onaylamadı. Yine de yazabilirsin.", "They haven't accepted your request yet. You can still write to them."),
    ("Listendeki adı", "Name in your list"), ("ör. Deniz", "e.g. Alex"),
    ("Eklediğin kişi onaylarsa birbirinizin çevrimiçi olduğunu görürsünüz.", "If they accept, you can see when each other is online."),
    ("Kişilerden çıkar", "Remove from contacts"), ("Engelle", "Block"), ("Evet, engelle", "Yes, block"),
    ("Engellediğin kişi sana yazamaz, çevrimiçi olduğunu göremez. Ortak gruplarda yazdıkları görünmeye devam eder.", "Someone you block can't write to you or see that you're online. You still see what they write in groups you share."),
    ("Yalnız bu cihazdan silinir. Sunucuda, diğer cihazlarında ve karşı tarafta kalır.", "Deleted only from this device. It stays on the server, your other devices and the other person's side."),
    ("Geçmişi sil", "Delete history"), ("Evet, sil", "Yes, delete"),
    ("Davet edilecekler", "People to invite"), ("Başka biri · ad@sunucu", "Someone else · name@server"), ("Uçtan uca şifrele", "End-to-end encryption"),
    ("Mesajları yalnız üyeler okuyabilir. Üyelerin uygulaması OMEMO desteklemeli.", "Only members can read messages. Their apps must support OMEMO."), ("Sunucu mesajları okuyabilir.", "The server can read messages."),
    ("Grubu kur", "Create group"), ("Grup listelenmez, yalnız davet edilenler girebilir.", "The group is unlisted. Only invited people can join."),
    ("Konuk", "Guest"), ("Üye", "Member"), ("Yönetici", "Admin"), ("Kurucu", "Owner"),
    ("Ekleme isteği gönderildi.", "Request sent."), ("Ad kaydedildi.", "Name saved."),
    // Açık gruplar
    ("Açık grup", "Public group"), ("Sohbeti aç", "Open chat"),
    ("Açık grupta yazdıklarını herkes okuyabilir, uçtan uca şifrelenmez. Grubun yöneticileri adresini görebilir. Yalnız adın geçince bildirim gelir.", "Anyone can read what you write in a public group. It isn't end-to-end encrypted. The group's admins may see your address. You're notified only when your name is mentioned."),
    ("En az üç harf yaz.", "Type at least three letters."),
    ("Açık grup dizini yanıt vermedi. Biraz sonra veya başka bir sözcükle dene.", "The public group directory didn't respond. Try later or with another word."),
    ("Gruba katılınıyor…", "Joining group…"),
    ("Türkçe", "Turkish"), ("İngilizce", "English"), ("Almanca", "German"), ("Fransızca", "French"), ("İspanyolca", "Spanish"), ("İtalyanca", "Italian"),
    ("Rusça", "Russian"), ("Lehçe", "Polish"), ("Felemenkçe", "Dutch"), ("Portekizce", "Portuguese"), ("Arapça", "Arabic"),
    // Sunucu yönetimi
    ("Sunucu yönetimi", "Server management"), ("Bağlantıyı gönderdiğin kişi bu sunucuda bir hesap açabilir. Her davet tek kullanımlıktır.", "Whoever you send the link to can open one account on this server. Each invitation works once."),
    ("Davet oluştur", "Create invitation"), ("Yeni davet oluştur", "Create new invitation"), ("Parolasını sıfırlamak veya hesabını silmek için üyeye dokun.", "Tap a member to reset their password or delete their account."),
    ("Yeni parolası aşağıda. Ona güvenli bir yoldan ilet, sayfayı kapatınca bir daha görünmez.", "Their new password is below. Share it with them safely. It won't be shown again once you close this page."),
    ("Parolasını sıfırla", "Reset password"), ("Evet, sıfırla", "Yes, reset"), ("Hesabı sil", "Delete account"), ("Evet, kalıcı olarak sil", "Yes, delete permanently"),
    ("Sunucu isteği kabul etmedi. Yönetici yetkin kalkmış olabilir.", "The server refused the request. You may no longer be an admin."),
    ("Sunucu davet bağlantısı vermedi.", "The server didn't give an invitation link."), ("{} hesabı silindi.", "The account {} was deleted."),
    // Şifreleme
    ("Şifreleme", "Encryption"), ("Mesajları, fotoğrafları ve sesleri yalnız aşağıdaki cihazlar açabilir. Sunucu kiminle ve ne zaman yazıştığını yine görür.", "Only the devices below can open messages, photos and voice messages. The server still sees whom you write to and when."),
    ("Bu sohbetteki mesajları sunucular okuyabilir.", "Servers can read the messages in this chat."), ("Bu cihazın parmak izi", "This device's fingerprint"),
    ("Emin olmak için parmak izlerini yüz yüze veya telefonda karşılaştır. Aynıysa Doğrula'ya bas.", "To be certain, compare fingerprints in person or by phone. If they match, press Verify."),
    ("Karşı tarafın anahtarı henüz bilinmiyor.", "The other person's key isn't known yet."),
    ("Engelli", "Blocked"), ("Güveniliyor", "Trusted"), ("Doğrulandı", "Verified"), ("Onay bekliyor", "Awaiting approval"),
    ("Doğrula", "Verify"), ("Doğrulamayı geri al", "Undo verification"),
    ("Şifreleme anahtarları açılamadı. Mesajların şifrelenmez.", "Couldn't open your encryption keys. Your messages won't be encrypted."),
    ("Şifreleme anahtarları bu cihazda açılamadı.", "Couldn't open the encryption keys on this device."), ("Şifreleme ayarı kaydedilemedi.", "Couldn't save the encryption setting."),
    ("Güven kararı kaydedilemedi.", "Couldn't save your trust decision."),
    ("Sunucun şifreleme anahtarını yayımlamadı. Sana şifreli mesaj gelmeyebilir.", "Your server didn't publish your encryption key. You may not receive encrypted messages."),
    ("Şifreleme kapatıldığı için dosya gönderilmedi. Yeniden dene.", "The file wasn't sent because encryption was turned off. Try again."),
    ("Bu grup şifrelemeye uygun değil. Üyeye özel olmalı ve üye adreslerini göstermeli.", "This group can't be encrypted. It must be members-only and show member addresses."),
    ("Şifreleme anahtarları alınamadı. Birazdan tekrar gönder.", "Couldn't get the encryption keys. Send again in a moment."),
    ("{} şifreli mesaj alamıyor. Şifresiz yazmak için kilit düğmesinden şifrelemeyi kapat.", "{} can't receive encrypted messages. To write without encryption, turn it off with the lock button."),
    ("Karşı tarafın şifreleme anahtarı alınamadı. Birazdan tekrar gönder.", "Couldn't get the other person's encryption key. Send again in a moment."),
    ("Karşı tarafın güvendiğin bir cihazı yok. Kilit düğmesinden anahtarlarına bak.", "You don't trust any of the other person's devices. Check their keys with the lock button."),
    ("{} bu gruptaki şifreli mesajları okuyamıyor.", "{} can't read encrypted messages in this group."),
    ("Bu mesaj şifreliydi. Şifreleme kapalıyken düzenlenemez.", "This message was encrypted. It can't be edited while encryption is off."),
    ("Mesaj şifrelenemediği için gönderilmedi.", "The message couldn't be encrypted, so it wasn't sent."),
    // Ağ iletileri
    ("Eski mesajlar alınamadı. Tekrar dene.", "Couldn't get older messages. Try again."), ("Sunucun dosya göndermeyi desteklemiyor.", "Your server doesn't support sending files."),
    ("Sunucun grup kurmayı desteklemiyor.", "Your server doesn't support groups."), ("Grubu ad@konferans.sunucu.org biçiminde yaz.", "Enter the group like name@conference.example.org."),
    ("{} gruba davet edildi.", "{} was invited to the group."), ("Davet gönderilemedi.", "Couldn't send the invitation."),
    ("Gruba bağlı değilsin. Bağlanınca tekrar gönder.", "You aren't connected to the group. Send again once you are."),
    ("Bağlantı zayıf. Mesaj, bağlantı geri gelince gönderilecek.", "Weak connection. Your message will be sent when it's back."),
    ("{} yanıt vermedi. Grup adresini kontrol et.", "{} didn't respond. Check the group's address."), ("Bu görsel açılamadı. JPEG, PNG veya WebP dene.", "Couldn't open this image. Try JPEG, PNG or WebP."),
    ("{} şifrelenemedi, gönderilmedi.", "{} couldn't be encrypted, so it wasn't sent."), ("{} sunucunun boyut sınırını aşıyor.", "{} is over the server's size limit."),
    ("{} yüklenemedi. Tekrar dene.", "{} couldn't be uploaded. Try again."), ("Sunucu isteği kabul etmedi. Tekrar dene.", "The server refused the request. Try again."),
    ("{} kaydedilemedi. Tekrar dene.", "Couldn't save {}. Try again."), ("{} gizli grup olarak ayarlanamadı. Sunucunun kurallarını kontrol et.", "{} couldn't be made private. Check the server's rules."),
    ("Sunucun grubu kaydetmedi. Uygulamayı yeniden açınca tekrar katılman gerekir.", "Your server didn't save the group. You'll need to join again after restarting the app."),
    ("Bu mesaj artık silinemiyor.", "This message can't be deleted any more."), ("Silme kaydedilemedi. Mesaj yeniden açılışta geri gelebilir.", "Couldn't save the deletion. The message may come back after a restart."),
    ("Bu mesaj herkesten silinemiyor. Yalnız kendinden silebilirsin.", "This message can't be deleted for everyone. You can only delete it for yourself."),
    ("Silme isteği gönderildi. Desteklemeyen uygulamalarda mesaj görünmeyi sürdürür.", "Deletion request sent. The message stays visible in apps that don't support it."),
    ("Bağlantı zayıf. Silme isteği, bağlantı geri gelince gönderilecek.", "Weak connection. The deletion request will be sent when it's back."),
    ("{} grubundan çıkarılmışsın. Yeniden girmek için davet iste.", "You were removed from {}. Ask for an invitation to return."),
    ("{} yalnızca üyelere açık. Bir üyeden davet iste.", "{} is members-only. Ask a member for an invitation."), ("{} parola istiyor. Turna parolalı grupları desteklemiyor.", "{} needs a password. Turna doesn't support password-protected groups."),
    ("{} seni engellemiş.", "{} has banned you."), ("{} katılma isteğini kabul etmedi.", "{} refused your request to join."),
    ("{} grubundan çıkarıldın veya grup kapandı.", "You were removed from {}, or the group was closed."), ("{} adresine iletilemedi.", "Couldn't deliver to {}."),
    ("Bu mesaj artık düzenlenemiyor.", "This message can't be edited any more."), ("Bu mesaj artık yanıtlanamıyor.", "This message can't be replied to any more."),
    ("Bu mesaja tepki verilemiyor.", "You can't react to this message."), ("Bağlantı zayıf. Tepki, bağlantı geri gelince gönderilecek.", "Weak connection. Your reaction will be sent when it's back."),
    ("Sunucu bu değişikliği kabul etmedi. Yetkin yetmiyor olabilir.", "The server refused this change. You may not have permission."),
    ("{} gruptan çıkarıldı.", "{} was removed from the group."), ("{} artık yönetici değil.", "{} is no longer an admin."), ("{} artık yönetici.", "{} is now an admin."), ("{} artık kurucu.", "{} is now an owner."),
    ("Grubun adı değiştirilemedi. Adı yalnız kurucu değiştirebilir.", "Couldn't rename the group. Only an owner can rename it."), ("Grubun adı değiştirildi.", "Group renamed."),
    ("Sunucun profil fotoğrafını kaydetmedi. Tekrar dene.", "Your server didn't save your profile photo. Try again."), ("Profil fotoğrafın kaldırıldı.", "Profile photo removed."), ("Profil fotoğrafın güncellendi.", "Profile photo updated."),
    ("Saklanan sohbet geçmişi açılamadı. Yeni mesajlar saklanmıyor.", "Couldn't open your stored chat history. New messages aren't being stored."),
    ("Mesajlar bu cihaza kaydedilemiyor. Boş alanı kontrol et.", "Messages can't be stored on this device. Check your free space."), ("Ayar kaydedilemedi.", "Couldn't save the setting."),
    ("Geçmiş silinemedi. Tekrar dene.", "Couldn't delete the history. Try again."), ("Bu mesaj çok geride kaldı, sohbette açılamıyor.", "This message is too far back to open in the chat."), ("Bu mesaj artık yok.", "This message no longer exists."),
    ("Kendi adresini ekleyemezsin.", "You can't add your own address."), ("Bu bir grup adresi. Gruba katıl'ı kullan.", "This is a group address. Use Join group."),
    ("Sunucun kişi engellemeyi desteklemiyor.", "Your server doesn't support blocking."),
    // Güncelleme
    ("Güncel", "Up to date"), ("Güncelleme ara", "Check for updates"), ("Tekrar dene", "Try again"), ("v{} kuruldu · Yeniden aç", "v{} installed · Restart"),
    ("v{} sürümünü kur", "Install v{}"), ("Kurulum açılmadı", "The installer didn't open"), ("Güncelleme aranıyor…", "Checking for updates…"),
    // Android bildirimleri
    ("Bağlantı", "Connection"), ("Grup mesajları", "Group messages"), ("Gelen aramalar", "Incoming calls"),
    ("Arama sürüyor", "Call in progress"), ("Turna mesajlarını bekliyor", "Turna is waiting for messages"),
];

#[cfg(test)]
mod tests {
    use super::*;
    /// Koddaki metinler: yorum, günlük ve sınama satırları sayılmaz.
    fn texts(path: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                texts(&path, out);
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let known = ["rs", "slint", "java"].iter().any(|e| name.ends_with(e));
            if !known || ["words.rs", "server_test.rs"].contains(&name.as_str()) {
                continue;
            }
            // Windows'ta git satır sonlarını CRLF yapar.
            let all = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            let all = all.split("\n#[cfg(test)]\nmod ").next().unwrap();
            // lib.rs içinde sınamadan sonra da uygulama kodu var.
            let end = if name == "lib.rs" {
                "\nmod tests"
            } else {
                "\n#[test]\n"
            };
            let all = all.split(end).next().unwrap();
            let all = all.split("\nfn sample(").next().unwrap();
            for line in all.lines().map(str::trim) {
                let skip = [
                    "//",
                    "*",
                    "/*",
                    "eprintln!",
                    "android.util.Log",
                    "Log.",
                    "trace(",
                ];
                let inner = [
                    "eprintln!",
                    "Log.w",
                    "fail(mine",
                    "trace(",
                    "println!",
                    "ignore =",
                ];
                if skip.iter().any(|s| line.starts_with(s))
                    || inner.iter().any(|s| line.contains(s))
                {
                    continue;
                }
                let pieces = line.split('"').skip(1).step_by(2);
                out.extend(pieces.map(|t| (name.clone(), t.to_owned())));
            }
        }
    }
    /// Kullanıcıya gösterilmeyen iç metinler.
    const INSIDE: &[&str] = &[
        "IPv4 operatör ağı",
        "karşı taraf bitirdi: {}",
        "sunucu yanıtı: {}, {seen:?}",
        "türkçe",
        "Türkçe",
        "bağlantı {state}",
        "sesli",
        "görüntülü",
        "Görüntülü",
        " · yalnızca sana",
        // Yalnız günlüğe yazılan hatalar.
        "Beklenmeyen IV uzunluğu",
        "Kayıt geçersiz",
        "Dosya açılamadı",
        "Onaltılık veri bozuk",
        "Şifrelenemedi",
        "IV uzunluğu geçersiz",
        "Çözülemedi",
        "Anahtar uzunluğu geçersiz",
        "Dosya anahtarı geçersiz",
        "ön anahtar yok",
        "imzalı ön anahtar yok",
        "İmzalı anahtar yok",
        "Bu cihaz için şifrelenmemiş",
        "İleti anahtarı kısa",
        "Dosya anahtarı yok",
        "Anahtarlığa erişilemedi",
        "Kayıt başarısız",
        "Kayıt silinemedi",
        "Anahtar türetilemedi",
        "Kayıt kısa",
        "Geçersiz sürüm imzası",
        "Kararlı sürüm gerekli",
        "Sürüm bilgisi geçersiz",
        "Dosya özeti uyuşmuyor",
        "Yalnızca Linux x86_64 destekleniyor",
        "Çalıştırılabilir dosya adı turna olmalı",
        "Uygulama değişti",
    ];
    #[test]
    fn every_text_has_english() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut all = vec![];
        texts(&root.join("src"), &mut all);
        texts(&root.join("android/java"), &mut all);
        assert!(all.len() > 1000);
        let turkish = |t: &str| t.chars().any(|c| "çğıöşüÇĞİÖŞÜ".contains(c));
        // Türkçe harfi olmayan cümleler de sayılır, ör. "Kamera durdu."
        let sentence = |t: &str| {
            t.contains(' ') && t.ends_with(['.', '…']) && t.starts_with(|c: char| c.is_uppercase())
        };
        let known = |t: &str| {
            let t = t.replace("v{CURRENT} · ", "");
            INSIDE.contains(&t.as_str())
                || t.split(" · ").all(|p| TABLE.contains_key(p))
                || TABLE.contains_key(t.as_str())
        };
        let missing = all
            .iter()
            .filter(|(_, t)| (turkish(t) || sentence(t)) && !known(t))
            .collect::<Vec<_>>();
        assert!(missing.is_empty(), "İngilizcesi yok: {missing:#?}");
        // Arayüzün istediği her anahtar tabloda, tablodaki her anahtar kullanılıyor.
        let slint = include_str!("app.slint");
        for part in slint
            .split("Lang.t(\"")
            .skip(1)
            .chain(slint.split("Lang.fill(\"").skip(1))
        {
            let key = part.split('"').next().unwrap();
            assert!(TABLE.contains_key(key), "tabloda yok: {key}");
        }
        assert_eq!(TABLE.len(), PAIRS.len(), "aynı anahtar iki kez yazılmış");
        for (from, to) in PAIRS {
            assert_eq!(
                from.matches("{}").count(),
                to.matches("{}").count(),
                "{from}"
            );
            assert!(!turkish(to) && !to.is_empty(), "{to}");
        }
    }
    #[test]
    fn language_follows_choice() {
        for (choice, device, expected) in [
            (0, "tr-TR", false),
            (0, "tr_TR.UTF-8", false),
            (0, "en-US", true),
            (0, "de", true),
            (0, "", false),
            (1, "en-US", false),
            (2, "tr-TR", true),
            (0, "trv-TW", true),
        ] {
            choose(choice, device);
            assert_eq!(english(), expected, "{choice} {device}");
        }
        choose(2, "");
        assert_eq!(tr("Geri"), "Back");
        assert_eq!(tr("Tabloda olmayan"), "Tabloda olmayan");
        assert_eq!(
            say!("{} gruba davet edildi.", "a{}b"),
            "a{}b was invited to the group."
        );
        assert_eq!(
            (count(1, "{} kişi"), count(3, "{} kişi")),
            ("1 person".into(), "3 people".into())
        );
        assert_eq!(parts("Sesli arama · 3:12"), "Voice call · 3:12");
        choose(1, "");
        assert_eq!(count(1, "{} kişi"), "1 kişi");
    }
}
