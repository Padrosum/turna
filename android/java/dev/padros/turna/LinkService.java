package dev.padros.turna;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.IBinder;

/** Uygulama kapalıyken XMPP bağlantısını açık tutar ve gelen mesajları bildirir. */
public final class LinkService extends Service {
    static { System.loadLibrary("turna"); }
    private static final String LINK = "link", CHATS = "chats", GROUPS = "groups";

    private native void bind();
    private native void unbind();
    /** Bağlantı yoksa kayıtlı hesapla kurar. Kayıtlı hesap yoksa false. */
    private native boolean resume();

    @Override public void onCreate() {
        super.onCreate();
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(
                LINK, "Bağlantı", NotificationManager.IMPORTANCE_MIN));
        manager.createNotificationChannel(new NotificationChannel(
                CHATS, "Mesajlar", NotificationManager.IMPORTANCE_HIGH));
        manager.createNotificationChannel(new NotificationChannel(
                GROUPS, "Grup mesajları", NotificationManager.IMPORTANCE_DEFAULT));
        bind();
    }
    @Override public int onStartCommand(Intent intent, int flags, int id) {
        Notification ongoing = new Notification.Builder(this, LINK)
                .setSmallIcon(R.drawable.notify)
                .setContentTitle("Turna mesajlarını bekliyor")
                .setContentIntent(launch(""))
                .setOngoing(true)
                .build();
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(1, ongoing, 1 << 30); // FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            startForeground(1, ongoing);
        }
        new Thread(() -> { if (!resume()) stopSelf(id); }).start();
        return START_STICKY;
    }
    @Override public void onDestroy() {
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
    public void finish() { stopSelf(); }
}
