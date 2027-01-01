package dev.padros.turna;

import android.app.NativeActivity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ImageDecoder;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.MediaStore;
import android.provider.Settings;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;

/** Fotoğraf seçimi, izinler ve bildirimden açılış için ince Android katmanı. */
public final class MainActivity extends NativeActivity {
    static { System.loadLibrary("turna"); }
    private static final int PHOTO = 1;

    /** Boş veri, seçilen görselin okunamadığını bildirir. */
    private static native void photo(byte[] jpeg);
    private static native void open(String chat);

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state == null) handle(getIntent());
    }
    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        handle(intent);
    }
    private void handle(Intent intent) {
        String chat = intent == null ? null : intent.getStringExtra("chat");
        if (chat != null) open(chat);
    }

    /** Bağlantı servisini başlatır veya durdurur. */
    public void link(boolean on) {
        runOnUiThread(() -> {
            Intent service = new Intent(this, LinkService.class);
            if (!on) {
                stopService(service);
                return;
            }
            if (Build.VERSION.SDK_INT >= 33
                    && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != 0) {
                requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, 2);
            }
            try {
                startForegroundService(service);
            } catch (IllegalStateException e) {
                android.util.Log.w("Turna", "Servis arka planda başlatılamadı", e);
            }
        });
    }
    /** Pil tasarrufu uykuda ağı kesebiliyor mu? */
    public boolean restricted() {
        return !getSystemService(PowerManager.class).isIgnoringBatteryOptimizations(getPackageName());
    }
    public void exempt() {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                        Uri.parse("package:" + getPackageName())));
            } catch (RuntimeException e) {
                startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
            }
        });
    }

    public void pick() {
        runOnUiThread(() -> {
            Intent intent = Build.VERSION.SDK_INT >= 33
                    ? new Intent(MediaStore.ACTION_PICK_IMAGES)
                    : new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE);
            try {
                startActivityForResult(intent.setType("image/*"), PHOTO);
            } catch (RuntimeException e) {
                photo(new byte[0]);
            }
        });
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PHOTO || result != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        new Thread(() -> {
            byte[] jpeg = new byte[0];
            try {
                jpeg = read(uri);
            } catch (Exception | OutOfMemoryError e) {
                android.util.Log.w("Turna", "Görsel okunamadı", e);
            }
            photo(jpeg);
        }).start();
    }
    /** HEIC dahil telefonun açabildiği her görseli küçültülmüş JPEG yapar. */
    private byte[] read(Uri uri) throws Exception {
        Bitmap image;
        if (Build.VERSION.SDK_INT >= 28) {
            image = ImageDecoder.decodeBitmap(
                    ImageDecoder.createSource(getContentResolver(), uri), (decoder, info, source) -> {
                        decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                        int w = info.getSize().getWidth(), h = info.getSize().getHeight();
                        double scale = Math.min(1.0, 1920.0 / Math.max(w, h));
                        decoder.setTargetSize(Math.max(1, (int) (w * scale)), Math.max(1, (int) (h * scale)));
                    });
        } else {
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                BitmapFactory.decodeStream(in, null, options);
            }
            options.inJustDecodeBounds = false;
            options.inSampleSize = Math.max(1, Math.max(options.outWidth, options.outHeight) / 1920);
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                image = BitmapFactory.decodeStream(in, null, options);
            }
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        image.compress(Bitmap.CompressFormat.JPEG, 95, out);
        return out.toByteArray();
    }
}
