package dev.padros.turna;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.app.Person;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioFocusRequest;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioRecord;
import android.media.AudioTrack;
import android.media.MediaRecorder;
import android.media.RingtoneManager;
import android.media.audiofx.AcousticEchoCanceler;
import android.net.Uri;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/** Uygulama kapalıyken XMPP bağlantısını açık tutar ve gelen mesajları bildirir. */
public final class LinkService extends Service {
    static { System.loadLibrary("turna"); }
    private static final String LINK = "link", CHATS = "chats", GROUPS = "groups", CALLS = "calls";
    private static final int RATE = 48000, STEP = 480, SPECIAL = 1 << 30, MIC = 1 << 7, CAMERA = 1 << 6;

    private native void bind();
    private native void unbind();
    /** Metnin seçili dildeki karşılığı, src/words.rs. */
    private static native String word(String turkish);
    /** Bağlantı yoksa kayıtlı hesapla kurar. Kayıtlı hesap yoksa false. */
    private native boolean resume();
    private native void hang();
    /** Hoparlörün çalacağı 10 ms'lik sesi doldurur. Arama bittiyse false. */
    private static native boolean speak(short[] pcm);
    private static native void heard(short[] pcm);

    @Override public void onCreate() {
        super.onCreate();
        bind();
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(
                LINK, word("Bağlantı"), NotificationManager.IMPORTANCE_MIN));
        manager.createNotificationChannel(new NotificationChannel(
                CHATS, word("Mesajlar"), NotificationManager.IMPORTANCE_HIGH));
        manager.createNotificationChannel(new NotificationChannel(
                GROUPS, word("Grup mesajları"), NotificationManager.IMPORTANCE_DEFAULT));
        NotificationChannel calls = new NotificationChannel(
                CALLS, word("Gelen aramalar"), NotificationManager.IMPORTANCE_HIGH);
        calls.setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE), new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build());
        calls.enableVibration(true);
        calls.setVibrationPattern(new long[] {0, 800, 1000, 800, 1000});
        manager.createNotificationChannel(calls);
    }
    /** Kalıcı bildirim. Mikrofon ve kamera türü yalnız kullanılırken açıktır. */
    private void front() {
        int use = (mic != null ? MIC : 0) | (lens != null ? CAMERA : 0);
        Notification.Builder ongoing = new Notification.Builder(this, LINK)
                .setSmallIcon(R.drawable.notify)
                .setContentTitle(talking ? word("Arama sürüyor") : word("Turna mesajlarını bekliyor"))
                .setContentIntent(launch(""))
                .setOngoing(true);
        if (talking) ongoing.addAction(new Notification.Action.Builder(null, word("Aramayı bitir"), hangIntent()).build());
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(1, ongoing.build(), SPECIAL | use);
        } else if (Build.VERSION.SDK_INT >= 30) {
            startForeground(1, ongoing.build(), use);
        } else {
            startForeground(1, ongoing.build());
        }
    }
    @Override public int onStartCommand(Intent intent, int flags, int id) {
        front();
        if (intent != null && "hang".equals(intent.getAction())) {
            hang();
            return START_STICKY;
        }
        new Thread(() -> { if (!resume()) stopSelf(id); }).start();
        return START_STICKY;
    }
    @Override public void onDestroy() {
        callOff();
        unbind();
        super.onDestroy();
    }
    @Override public IBinder onBind(Intent intent) { return null; }

    private PendingIntent launch(String chat) {
        Intent intent = new Intent(this, MainActivity.class)
                .setData(Uri.fromParts("turna", chat, null))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra("chat", chat);
        return PendingIntent.getActivity(this, 0, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }
    public void message(String chat, String title, String body, boolean group) {
        getSystemService(NotificationManager.class).notify(chat, 2,
                new Notification.Builder(this, group ? GROUPS : CHATS)
                        .setSmallIcon(R.drawable.notify)
                        .setColor(0xff103e40)
                        .setContentTitle(title)
                        .setContentText(body)
                        .setStyle(new Notification.BigTextStyle().bigText(body))
                        .setCategory(Notification.CATEGORY_MESSAGE)
                        .setContentIntent(launch(chat))
                        .setAutoCancel(true)
                        .build());
    }
    public void clear(String chat) {
        getSystemService(NotificationManager.class).cancel(chat, 2);
    }

    private PendingIntent hangIntent() {
        return PendingIntent.getForegroundService(this, 1,
                new Intent(this, LinkService.class).setAction("hang"), PendingIntent.FLAG_IMMUTABLE);
    }
    public void ring(String chat, String title, boolean video) {
        Intent open = new Intent(this, MainActivity.class)
                .setData(Uri.fromParts("turna-yanit", chat, null))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra("chat", chat).putExtra("answer", true);
        PendingIntent yes = PendingIntent.getActivity(this, 2, open,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification.Builder call = new Notification.Builder(this, CALLS)
                .setSmallIcon(R.drawable.notify)
                .setColor(0xff103e40)
                .setContentTitle(title)
                .setContentText(video ? word("Görüntülü arama") : word("Sesli arama"))
                .setCategory(Notification.CATEGORY_CALL)
                .setContentIntent(launch(chat))
                .setFullScreenIntent(launch(chat), true)
                .setOngoing(true);
        if (Build.VERSION.SDK_INT >= 31) {
            call.setStyle(Notification.CallStyle.forIncomingCall(
                    new Person.Builder().setName(title).setImportant(true).build(), hangIntent(), yes));
        } else {
            call.addAction(new Notification.Action.Builder(null, word("Reddet"), hangIntent()).build());
            call.addAction(new Notification.Action.Builder(null, word("Aramayı yanıtla"), yes).build());
        }
        Notification built = call.build();
        built.flags |= Notification.FLAG_INSISTENT; // Yanıtlanana kadar çalar.
        getSystemService(NotificationManager.class).notify("call", 3, built);
    }
    public void ringOff() {
        getSystemService(NotificationManager.class).cancel("call", 3);
    }

    private volatile boolean talking;
    private Thread speaker, mic;
    private AudioFocusRequest focus;
    private PowerManager.WakeLock awake, near;

    /** Hoparlörü açar. Mikrofon ancak karşı taraf yanıtlayınca açılır. */
    public synchronized void callOn() {
        if (talking) return;
        talking = true;
        front();
        AudioManager audio = getSystemService(AudioManager.class);
        AudioAttributes kind = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                .setAudioAttributes(kind).build();
        audio.requestAudioFocus(focus);
        audio.setMode(AudioManager.MODE_IN_COMMUNICATION);
        PowerManager power = getSystemService(PowerManager.class);
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "turna:arama");
        awake.acquire(6 * 3600 * 1000L);
        // Telefon kulağa götürülünce ekran kapanır, yanak düğmelere basmaz.
        if (power.isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)) {
            near = power.newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "turna:kulak");
            near.acquire(6 * 3600 * 1000L);
        }
        speaker = new Thread(() -> play(kind), "hoparlor");
        speaker.start();
    }
    private void play(AudioAttributes kind) {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO);
        int least = AudioTrack.getMinBufferSize(RATE, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT);
        AudioTrack track = new AudioTrack.Builder().setAudioAttributes(kind)
                .setAudioFormat(new AudioFormat.Builder().setSampleRate(RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .setBufferSizeInBytes(Math.max(least, STEP * 2 * 3)).build();
        try {
            track.play();
            short[] pcm = new short[STEP];
            while (talking && !Thread.interrupted() && speak(pcm) && track.write(pcm, 0, STEP) >= 0);
        } catch (IllegalStateException e) {
            android.util.Log.w("Turna", "Hoparlör açılamadı", e);
        } finally {
            track.release();
        }
    }
    public synchronized void callMic() {
        if (!talking || mic != null) return;
        mic = new Thread(this::listen, "mikrofon");
        try {
            front();
        } catch (RuntimeException e) {
            // Uygulama arka plandayken mikrofon türüne geçilemeyebilir, ses yine de denenir.
            android.util.Log.w("Turna", "Mikrofon servisi açılamadı", e);
        }
        mic.start();
    }
    private void listen() {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO);
        AudioRecord record = null;
        try {
            int least = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
            record = new AudioRecord(MediaRecorder.AudioSource.VOICE_COMMUNICATION, RATE,
                    AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, Math.max(least, STEP * 2 * 4));
            if (AcousticEchoCanceler.isAvailable()) {
                AcousticEchoCanceler echo = AcousticEchoCanceler.create(record.getAudioSessionId());
                if (echo != null) echo.setEnabled(true);
            }
            record.startRecording();
            short[] pcm = new short[STEP];
            while (talking && record.read(pcm, 0, STEP) == STEP) heard(pcm);
        } catch (IllegalStateException | IllegalArgumentException | SecurityException e) {
            android.util.Log.w("Turna", "Mikrofon açılamadı", e);
        } finally {
            if (record != null) record.release();
        }
    }
    public void loud(boolean on) {
        AudioManager audio = getSystemService(AudioManager.class);
        if (Build.VERSION.SDK_INT < 31) {
            audio.setSpeakerphoneOn(on);
            return;
        }
        audio.clearCommunicationDevice();
        if (!on) return;
        for (AudioDeviceInfo device : audio.getAvailableCommunicationDevices()) {
            if (device.getType() == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER) audio.setCommunicationDevice(device);
        }
    }
    public void callOff() {
        Thread[] threads;
        synchronized (this) {
            if (!talking) return;
            talking = false;
            threads = new Thread[] {speaker, mic};
            speaker = mic = null;
            loud(false);
            AudioManager audio = getSystemService(AudioManager.class);
            audio.setMode(AudioManager.MODE_NORMAL);
            audio.abandonAudioFocusRequest(focus);
            awake.release();
            if (near != null) near.release();
            near = null;
            front();
        }
        for (Thread t : threads) {
            try { if (t != null) t.join(500); } catch (InterruptedException e) { return; }
        }
    }
    /** Açık kamera ve görüntülü konuşurken ekranı açık tutan kilit. */
    private Lens lens;
    private PowerManager.WakeLock lit;

    public synchronized void film(boolean front) {
        if (lens == null) lens = new Lens(this);
        try {
            front();
        } catch (RuntimeException e) {
            // İzin yoksa veya uygulama arkadaysa kamera türüne geçilmez, kameranın kendi hatası bildirilir.
            android.util.Log.w("Turna", "Kamera servisi açılamadı", e);
        }
        lens.open(front);
    }
    public void filmOff() {
        Lens old;
        synchronized (this) {
            old = lens;
            lens = null;
        }
        if (old == null) return;
        old.close();
        front();
    }
    /** Karşı tarafın görüntüsünü çözer. */
    public void watch() {
        new Thread(() -> {
            Lens.watch();
            synchronized (this) {
                if (lit != null && !Lens.watching()) {
                    lit.release();
                    lit = null;
                }
            }
        }, "goruntu").start();
    }
    /** Görüntülü konuşma: ekran kulakta kapanmaz, kendiliğinden sönmez. */
    @SuppressWarnings("deprecation")
    public synchronized void look() {
        if (near != null) near.release();
        near = null;
        if (lit != null) return;
        lit = getSystemService(PowerManager.class).newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK, "turna:ekran");
        lit.acquire(6 * 3600 * 1000L);
    }
    public void finish() { stopSelf(); }
}
