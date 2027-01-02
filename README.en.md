<p align="center">
  <img src="src/bird.svg" alt="" width="88">
</p>
<h1 align="center">Turna</h1>
<p align="center"><strong>Chat with your XMPP account on Linux, Windows and Android.</strong></p>
<p align="center"><a href="README.md">Türkçe</a> · English</p>
<p align="center">
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-x86_64.AppImage"><strong>Download for Linux</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-windows-x86_64-kurulum.exe"><strong>Download for Windows</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest/download/Turna-arm64.apk"><strong>Download for Android</strong></a>
  &nbsp; · &nbsp;
  <a href="https://github.com/Padrosum/turna/releases/latest">Release notes</a>
</p>

Turna is a chat app for XMPP (Jabber). You can write to people one to one or in groups, and call your contacts with voice or video. If you don't have an account, you can open one for free inside the app; the suggested server is [jabber.de](https://www.jabber.de). An account on any other server works too. Your contact list appears when you sign in. To write to someone new, all you need is their address.

> **The app itself is in Turkish for now.** An English interface is planned. Until then this page gives the English name of each button, followed by the Turkish text you will see on screen, like **Settings** (*Ayarlar*). Release notes are also in Turkish. *Turna* is Turkish for crane, the bird.

<p align="center">
  <img src="docs/chat.png" width="49%" alt="Light theme: the chat list on the left, an encrypted chat with Ada on the right">
  <img src="docs/chat-dark.png" width="49%" alt="The same chat in the dark theme">
</p>

*The light and dark themes, with sample conversations.*

## While you chat

- **Switch chats without losing your draft.** Leave a half-written reply, and it is still there when you come back.
- **Keep your history with you.** Messages are stored encrypted on your device and open without internet. You can search old messages and back them up.
- **Manage your contacts.** Add people, accept or decline requests, rename contacts and see who is online.
- **Set a profile photo.** People who have you as a contact can see it, and their photos appear in your chat list.
- **Block people.** Someone you block can't write to you or see that you are online. The block applies on all your devices.
- **Follow new messages from the list.** See the last message, its time and the unread count together. Pin important chats to the top.
- **Write with end-to-end encryption.** If the other person's app supports OMEMO, your messages, photos, files and voice messages can only be opened on your devices and theirs.
- **Start a group and invite friends.** New groups are unlisted and open by invitation only. Your groups are saved in your account and come back when you sign in again. You can see members, appoint admins, remove members and rename the group.
- **Carry on from another device.** Sent and received messages, read chats and groups stay in sync between devices on the same account.
- **Add emoji.** Tap the smiley next to the message box. Messages made only of emoji appear larger.
- **Reply, copy, edit, react.** Tap a message to react with an emoji, quote it in a reply, copy its text or edit your own message.
- **See what was read.** You see when the other person is typing, and when your messages were delivered and read. You can stop sending this information yourself.
- **Take a message back.** Tap the message and choose **Delete for me** (*Benden sil*) or **Delete for everyone** (*Herkesten sil*).
- **Send files and videos.** Tap the paperclip and pick any file up to 100 MB. Files you receive are saved to Downloads and open from there.
- **Send voice messages.** Tap the microphone, speak, listen first if you like, then send. Voice messages you receive play inside the chat.
- **Call with voice or video.** Tap the phone or the camera at the top of the chat. See [Voice calls](#voice-calls) and [Video calls](#video-calls).
- **Send photos.** Turna shrinks the photo and removes hidden details such as location. Photos you receive download when you tap them.
- **Hear about messages when the app is closed.** Turna stays connected in the background, notifies you and reconnects by itself.
- **Choose the look.** Light, dark or system theme, four colours and four text sizes are in **Settings** (*Ayarlar*).
- **Use any screen size.** On a computer, contacts and chat sit side by side. On a phone, the chat fills the screen and **Back** (*Geri*) returns to the list.

## Send your first message

1. **Install Turna.** Pick your file under [Installation](#installation).
2. **Sign in or open an account.** Without an account, tap **New account** (*Yeni hesap aç*), pick a server, then choose a name and password. With an account, enter your address (`name@example.org`) and password. If your account is on jabber.de, uuxo.net, movim.eu or TurnaChat, pick the server and type only your name.
3. **Pick a person.** Go to **Contacts** (*Kişiler*). If they are not listed, type their full XMPP address and press **Add to contacts** (*Kişilere ekle*), or go straight to **Open chat** (*Sohbet aç*). Send your message with **Send** (*Gönder*) or Enter.

## Installation

| Device | What to do |
|---|---|
| **Linux** (x86_64) | Download the [AppImage](https://github.com/Padrosum/turna/releases/latest/download/Turna-x86_64.AppImage), make it executable and open it: `chmod +x Turna-x86_64.AppImage`. There is nothing to install. |
| **Linux**, in your app menu | Extract the [archive](https://github.com/Padrosum/turna/releases/latest/download/Turna-linux-x86_64.tar.gz) into an empty folder and run `./install.sh` there. |
| **Windows** 10 (1809) or later, 64-bit | Download and open the [installer](https://github.com/Padrosum/turna/releases/latest/download/Turna-windows-x86_64-kurulum.exe). It doesn't ask for administrator rights. |
| **Android** 8 or later, ARM64 | Download and open the [APK](https://github.com/Padrosum/turna/releases/latest/download/Turna-arm64.apk), then confirm the installation. |

- The Linux files need glibc 2.35 or later: Ubuntu 22.04, Debian 12 and newer.
- Windows may show a blue warning about an unknown publisher, because the installer has no paid publisher certificate. Press **More info**, then **Run anyway**. Only download the file from here.

## Contacts

- **Add.** Type an address and press **Add to contacts** (*Kişilere ekle*). The contact shows as awaiting approval (*Onay bekleniyor*) until the other person accepts. After that you can see when each other is online.
- **Answer requests.** People who want to add you appear at the top of the list. Choose **Accept** (*Kabul et*) or **Decline** (*Geri çevir*).
- **Rename or remove.** Tap the info button at the top of the chat. The list lives in your account, so your other devices show the same one.

A green dot means online, an orange dot means away.

## Voice calls

Open a person's chat and tap the phone at the top right. During the call, a bar at the top shows the duration and lets you mute your microphone, switch to the loudspeaker on a phone, and hang up. You can keep writing meanwhile.

- **Incoming calls** ring even when the app is in the background. Answer or decline from the notification. If you have several devices, they all ring, and answering on one stops the others.
- **Only people you know can make it ring.** A call from someone who is not a contact and whom you have never written to is silently noted as a missed call.
- **The sound is encrypted** (DTLS-SRTP) and flows directly between the two devices when possible. The call's key is not verified with OMEMO, so you are trusting your server not to interfere.
- **Your IP address is visible.** When you call someone or answer their call, they and the server can see your IP address. If you don't answer, the caller doesn't receive it.
- **Different networks may need help from the server.** If one of you is on mobile data, for example, the call may fail to connect unless your server has a call relay (STUN/TURN). TurnaChat has one.
- **On Linux** sound needs `pacat`: the `pulseaudio-utils` package on Ubuntu and Debian, `libpulse` on Arch.

Turna speaks Jingle, the same calling standard that Conversations and Dino use. Calls with those two apps have not been tried yet. There are no group calls.

## Video calls

Tap the camera at the top right of a chat. Until the other person answers you only see yourself. Your picture is sent only once the call is connected.

- **Answer a video call** with your camera or with voice only. Answering from the notification turns the camera on.
- **Turn your camera** off and on during the call. On a phone you can switch between the front and back cameras.
- **The arrow at the top left** shrinks the video and takes you back to the chat. Tap the bar at the top to bring it back.
- **A voice call can't be turned into a video call.** Hang up and call again with the camera.
- **Quality follows your connection.** The maximum is 640×480 at 20 frames per second. An hour-long call can use up to about 550 MB in each direction.
- **If the other person has an older Turna**, your video call won't ring. Ask them to update, or call with voice.
- **On Linux** the camera needs `ffmpeg`.

If the other app doesn't speak H.264 or doesn't announce its video stream in advance, the call continues with voice only.

## History and backup

Messages are stored on your device in an encrypted file. Its key is kept in your password keyring (protected by the Keystore on Android). When Turna opens, your chats appear before it connects, then only what you missed is downloaded.

- **Search.** Type in the box under **Chats** (*Sohbetler*) and tap a result to jump to that message. Only messages stored on this device are searched.
- **Choose how long to keep messages.** Forever, 1 year or 1 month, in **Settings** (*Ayarlar*). Expired messages are deleted only from this device.
- **Delete one chat's history.** **Delete history** (*Geçmişi sil*), behind the info button, only affects this device. Leaving a group also deletes that group's history from this device.
- **Photos.** The ones you open are stored encrypted too. Above 500 MB in total, those you haven't looked at for longest are deleted. They download again if the server still has them.

**Back up** (*Yedek al*) encrypts your messages with a password you choose and saves them to Downloads as a `.yedek` file. **Restore from backup** (*Yedekten yükle*) moves them to another device signed in to the same account, without deleting what is already there. This also makes old encrypted messages readable on a new device.

- If you forget the password, the backup can't be opened.
- Photos, files, your account password and your encryption keys are not included.
- Messages you removed with **Delete for me** don't come back from a backup. Chats you cleared with **Delete history** do.
- This file is never sent to the server.

**Automatic backup** (*Otomatik yedek*) brings your messages back if you lose your phone. It is off until you turn it on in **Settings** (*Ayarlar*). Turna gives you a 24-character recovery code, encrypts your messages on your device with it, and uploads them to your server once a day. On a new device, sign in to the same account and enter the code.

- **Keep the code somewhere other than your device.** Without it the backup can't be opened.
- **Your server can't read your messages.** It sees the size and time of the backup.
- **The backup doesn't last forever.** Servers delete uploaded files after a while; TurnaChat does so after two weeks. Turna renews the backup at least every four days. If your device stays off for longer than your server keeps files, the backup may be gone.
- Your server must support file uploads.

## Groups

Press **New group** (*Yeni grup*), give it a name and choose whom to invite. You can add someone who is not in your list by their address. End-to-end encryption is on from the start, and you can turn it off. The group is unlisted, and only people you invite can join.

To join an existing group, type its full address (`group@conference.example.org`) and press **Join group** (*Gruba katıl*). To invite someone later, open the group and use **Invite** (*Davet et*). Password-protected groups are not supported yet.

To see the members, open the group and tap the info button at the top right.

| Role | Can do |
|---|---|
| **Owner** (*Kurucu*) | Rename the group, appoint admins and owners, remove anyone. An owner can't remove another owner from within Turna. |
| **Admin** (*Yönetici*) | Remove members. |
| **Member** (*Üye*) | Write and see the members. |

- Tap a member you have authority over to see the options.
- Someone who was removed can't return without an invitation and can't read later messages. Earlier messages stay on their device.

## Profile photo

Press **Choose photo** (*Fotoğraf seç*) at the top of **Settings** (*Ayarlar*). Turna crops a square from the middle, shrinks it and removes hidden details such as location. **Remove** (*Kaldır*) deletes it.

People who have you as a contact can see your photo (XEP-0084). It is not end-to-end encrypted, so your server can see it too.

## Blocking

Open the chat, tap the info button at the top right, choose **Block** (*Engelle*) and confirm. You can unblock from the same place or from the bottom of the chat.

- Your server enforces the block (XEP-0191), so it also applies on your other devices. Turna tells you if your server doesn't support it.
- The other person isn't told, but they may notice that their messages aren't delivered.
- You still see what they write in groups you share.

## Pinning chats

Open the chat, tap the info button at the top right and turn on **Pin chat to top** (*Sohbeti başa sabitle*). Pinned chats stay at the top of the list with a pin icon. Pins apply only to that device.

## Public groups

Type a topic in the **Groups** (*Gruplar*) tab and press **Search** (*Ara*). Turna lists public groups on your own server and on others. Tap one to read its description, and join with **Join group** (*Gruba katıl*).

- Your search term goes through your server to the [search.jabber.network](https://search.jabber.network) directory. Turna doesn't run this directory, and groups not registered there don't appear.
- What you write in a public group is not encrypted and anyone can read it. The group's admins may see your address.
- In public groups you are notified only when your name is mentioned. In invitation-only groups you created, every message notifies you.

## Running your server

If your account is an admin on its server, **Settings** (*Ayarlar*) shows **Manage server** (*Sunucuyu yönet*). There you can create invitation links, see the members and who is online, reset passwords and delete accounts. Ordinary members don't see this section, and the server refuses such requests from them. It was tested with Prosody. Listing every member needs [a small module](server/mod_turna_users.lua) on the server; without it only those online are shown.

## End-to-end encryption

Turna speaks OMEMO (XEP-0384, `eu.siacs.conversations.axolotl`), as do Conversations, Gajim and Dino.

- If the other person has an OMEMO key, encryption turns on by itself with the first message. In groups, every member needs a key and the group must be members-only.
- The **lock** at the top of the chat shows the state. Tap it to turn encryption on or off and to see the devices' fingerprints.
- If encryption is on and no key can be found, Turna doesn't send the message unencrypted. It gives the text back to you. Unencrypted messages in an encrypted chat are marked *şifresiz* (unencrypted).
- New devices are trusted when first seen. To be certain, compare fingerprints and press **Verify** (*Doğrula*). Once you have verified someone, their new devices wait for your approval.
- A device you have just signed in on can't open encrypted messages from before that. This is how OMEMO works. You can carry them over with a [backup](#history-and-backup).

**What doesn't it protect?** Your server sees whom you write to, when and how much, as well as group names and members. Also, [`rusty-ratchet`](https://crates.io/crates/rusty-ratchet), the library the encryption relies on, has not had an independent security audit. If your safety depends on privacy, use an audited app.

## Between your devices

Just sign in to the same account on each device. There is nothing else to set up.

- A message you write on one device appears on the others.
- A chat you read on one device counts as read on the others, and its notification goes away.
- Recent conversations arrive by themselves on a new device. For earlier ones, tap **Older messages** (*Daha eski mesajlar*) at the top of the chat.
- Groups you join or leave open or close on your other devices too.

Your server needs to support message copies (XEP-0280), the message archive (XEP-0313) and personal storage (XEP-0163). Most common servers do. Drafts stay on the device.

## Voice messages

When the message box is empty, tap the microphone on the right. **Stop** (*Durdur*) ends the recording and lets you listen first, **Send** (*Gönder*) sends it right away, and **Cancel** (*Vazgeç*) deletes it. A recording can last up to 10 minutes.

- The microphone is on only while recording. On Android, leaving the app stops the recording, and what you recorded so far waits for you.
- Voice messages you receive download when you tap them. The decrypted version is not saved as a file on your device.
- Recordings are AAC (`.m4a`). Voice messages in formats such as Opus, MP3 and AMR also play.
- On Linux, recording and playback need `ffmpeg`. Windows needs nothing extra.

## Files and videos

The paperclip sends any file **exactly as it is**. A photo you pick as a file is not shrunk and keeps its location details. If you don't want that, use the camera button.

- The limit is 100 MB. If your server's limit is lower, that one applies and Turna tells you.
- Files you receive download when you tap them. Videos, documents and similar files open on the second tap. Turna doesn't open files that can run, such as programs, scripts and web pages. It only saves them.
- In an encrypted chat the file name isn't given to the server, and the other person also sees a name like `dosya.pdf`. The server learns only the size and extension.
- Downloading files on Android needs Android 10 or later.

## Replies, edits and reactions

Tap a message to see the options below it. In an open photo, use the **Options** (*Seçenekler*) button.

- **Copy** (*Kopyala*) puts the message text on the clipboard. It isn't shown for photos, files and voice messages.
- **Reply** (*Yanıtla*) quotes the message. Apps that don't support replies (XEP-0461) show the quote as a line starting with `>`.
- **Edit** (*Düzenle*) is available on your own text messages, and an edited message is marked *düzenlendi* (edited). In apps that don't support editing (XEP-0308) the new text appears as a separate message. The other person may have seen the old text.
- To **react**, tap one of the emoji. Tap it again to take it back (XEP-0444). You have one reaction per message.

In an encrypted chat, the text of replies and edits is encrypted too. **The reaction emoji and which message it belongs to are not encrypted**, so the server can see them. An unencrypted edit to an encrypted message is not applied.

## Typing, delivered and read

- **Delivered** (*İletildi*) means the message reached the other person's app, and **Read** (*Okundu*) means they opened the chat. Each also covers the messages above it. If their app doesn't support this or they turned it off, nothing is shown.
- In groups you only see who is typing. There are no read receipts.
- If you turn off **Share typing and read status** (*Yazdığımı ve okuduğumu bildir*) in **Settings** (*Ayarlar*), others don't see these. They are still told that the message reached you.
- None of this is sent to someone who isn't in your list and whom you have never written to. It isn't encrypted, so the server can see it.

## Deleting messages

- **Delete for everyone** (*Herkesten sil*) is available only on your own messages. A deletion request (XEP-0424) goes to the other person and to your other devices, and a note saying the message was deleted takes its place. In apps that don't support the request the message stays visible. The other person may have read it before it was deleted.
- **Delete for me** (*Benden sil*) removes the message only from this device, and it doesn't come back when you reopen the app.

Your server may keep a copy of the message in its archive. The file of a photo you sent also stays until the server's retention period ends.

## Servers where you can open an account

| Server | Opening an account | Privacy and terms |
| --- | --- | --- |
| **jabber.de** (suggested) | Inside Turna | [jabber.de](https://www.jabber.de/datenschutz/) |
| **uuxo.net** | Inside Turna | [uuxo.net](https://uuxo.net/datenschutz) |
| **movim.eu** | On its own site; Turna opens the page | [join.movim.eu](https://join.movim.eu/account/register) |
| **TurnaChat** (`turnachat.duckdns.org`) | Inside Turna, by invitation only | Turna's own server |

All of them are free. The first three are run independently of Turna. To open an account on TurnaChat, paste the single-use invitation link you were given into the **Invitation** (*Davet*) field. TurnaChat addresses look like `name@turnachat.duckdns.org`. Older `name@151.145.60.84` accounts still work; sign in to them with your full address. Accounts on different servers can write to each other. Turna can't recover a forgotten password, so write it down somewhere.

## In the background

- **Android** shows a permanent, silent notification to keep the connection open. Messages arrive even if you swipe the app away from recent apps. To avoid delays while the phone sleeps, tap **Allow in background** (*Arka plana izin ver*) in **Settings** (*Ayarlar*). Turna reconnects by itself after the phone restarts or the app updates.
- **Linux** keeps running in the system tray when you close the window. To quit, use **Close** (*Kapat*) in the tray menu or **Quit Turna** (*Turna'yı kapat*) in **Settings** (*Ayarlar*). Notifications need `notify-send`, choosing photos and files needs `zenity` or `kdialog`, voice messages need `ffmpeg`, and colour emoji need the Noto Color Emoji font.
- **Windows** keeps running among the taskbar icons when you close the window. To quit, right-click the icon and choose **Close** (*Kapat*).

## Next time you open it

After you sign in successfully, Turna remembers your last account. When you open it again, it connects to the same server without asking for your address and password. Losing your internet connection doesn't delete the saved account.

- **Linux** keeps your sign-in details in the desktop's password keyring. This needs a Secret Service and `secret-tool`. Turna warns you if the keyring can't be reached.
- **Windows** keeps them in Credential Manager. Uninstalling Turna doesn't delete your account or history, so choose **Sign out** (*Çıkış*) first.
- **Android** encrypts them with a key in the Android Keystore and saves them in the app's private storage.

On a shared device, press **Sign out** (*Çıkış*) in **Settings** (*Ayarlar*) when you are done. If Turna couldn't connect, you can also remove the account with **Forget saved account** (*Kayıtlı hesabı unut*) on the sign-in screen.

## Where do your messages stay?

On your device, encrypted, for as long as you chose in **Settings** (*Ayarlar*) ([details](#history-and-backup)). Everything in the file is encrypted except the time and order of the messages. Drafts are not saved.

Your server may also keep a copy in its archive for a period it decides. That is where the first history on a new device comes from.

**Sign out** (*Çıkış*) deletes the history, photos and encryption keys from this device and removes the device from your account's list. Make a backup first if you want to keep them.

Photos, files and voice messages you send are uploaded to the server's file storage. In an encrypted chat the file is encrypted too, and the server can't see its contents. In an unencrypted chat, anyone who knows the link can open the file.

The connection between Turna and your server is always encrypted with STARTTLS. If end-to-end encryption is off, the server can read and store your messages.

## Common questions

<details>
<summary>I can't sign in. Where do I enter the server address?</summary>

Enter the address your provider gave you under **Server settings** (*Sunucu ayarları*) on the sign-in screen, for example `xmpp.example.org:5222`. Your XMPP address stays the same. Linux and Windows look up the server automatically. Android uses the domain in your address and port 5222 by default.

</details>

<details>
<summary>How do I get new versions?</summary>

Turna checks GitHub for a new version when it opens and every six hours while it runs. You can also check by hand from the sign-in screen or **Settings** (*Ayarlar*). The check contains no account details or messages.

On Linux and Windows, Turna verifies and installs the update, and the AppImage renews itself too. The new version runs the next time you open it. On Android 10 and later, Turna downloads and verifies the new APK. Tap **Install** (*Kur*) and follow Android's confirmation screen. On Android 8 and 9 the button opens the download link in your browser.

If the app won't open, download the current APK from the link above and install it over the existing one.

</details>

<details>
<summary>Why can't I send photos?</summary>

Your server must support file uploads (XEP-0363). If it doesn't, Turna says so in the chat. If **Delivered** (*İletildi*) doesn't appear under a message, it isn't known whether it reached the other person.

</details>

## License

Turna is free software, released under the [GNU GPL 3.0](LICENSE). You may use, study, change and share it. If you distribute a changed version, you must provide its source code under the same license. The [Padros](https://github.com/Padrosum/padros-font) typeface is also licensed under GPL 3.0. The computer versions use Cisco's [OpenH264](https://github.com/cisco/openh264) library for video calls; its notice is in [docs/OPENH264-LICENSE.txt](docs/OPENH264-LICENSE.txt).

---

[Report a problem](https://github.com/Padrosum/turna/issues) · [Developer notes (Turkish)](docs/GELISTIRME.md) · [All releases](https://github.com/Padrosum/turna/releases)
