package dev.padros.turna;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ImageDecoder;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaDataSource;
import android.media.MediaPlayer;
import android.media.MediaRecorder;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.provider.Settings;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.InputStream;
import java.nio.file.Files;

/** Fotoğraf seçimi, ses, izinler ve bildirimden açılış için ince Android katmanı. */
public final class MainActivity extends NativeActivity {
    static { System.loadLibrary("turna"); }
    private static final int PHOTO = 1, NOTIFY = 2, MIC = 3, FILE = 4, CALL = 5;

    /** Boş veri, seçilen görselin okunamadığını bildirir. */
    private static native void photo(byte[] jpeg);
    private static native void file(String name, int fd);
    private static native void open(String chat);
    /** Gelen arama bildirimden yanıtlandı. */
    private static native void answer(String chat);
    /** Arama için sorulan mikrofon izninin sonucu. */
    private static native void mic(boolean allowed);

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
        if (chat == null) return;
        if (!intent.getBooleanExtra("answer", false)) {
            open(chat);
            return;
        }
        // Ekran yeniden kurulursa aynı niyet ikinci kez yanıtlamasın.
        intent.removeExtra("answer");
        answer(chat);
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
                requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, NOTIFY);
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
    /** Yazı kutusunu uygulama değiştirdi. Klavye yarım sözcüğünü unutmazsa sonraki mesaja yazar. */
    public void resetKeyboard() {
        runOnUiThread(() -> {
            android.view.View view = getCurrentFocus();
            if (view != null) getSystemService(android.view.inputmethod.InputMethodManager.class).restartInput(view);
        });
    }
    public void pickFile() {
        runOnUiThread(() -> {
            try {
                startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), FILE);
            } catch (RuntimeException e) {
                file("", -1);
            }
        });
    }
    /** Dosyayı Rust okur, büyük dosya Java belleğine alınmaz. */
    private void send(Uri uri) {
        String name = "";
        int fd = -1;
        try (Cursor c = getContentResolver().query(
                uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) name = c.getString(0);
            fd = getContentResolver().openFileDescriptor(uri, "r").detachFd();
        } catch (Exception e) {
            android.util.Log.w("Turna", "Dosya açılamadı", e);
        }
        file(name, fd);
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (result != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        if (request == FILE) new Thread(() -> send(uri)).start();
        if (request != PHOTO) return;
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

    private static final int STARTED = 0, TAKEN = 1, FAILED = 2, DENIED = 3, PLAYING = 4, ENDED = 5, BROKEN = 6;
    private static native void audio(int kind, int run, int length, byte[] data);
    private static void audio(int kind, int run, int length) { audio(kind, run, length, new byte[0]); }

    private MediaRecorder recorder;
    private File take;
    /** İzin sorulurken kayıttan vazgeçilmedi. */
    private boolean asking;
    private MediaPlayer player;
    private AudioFocusRequest focus;

    /** Arama için eksik izinleri sorar. Kamera verilmese de arama sesle başlar. */
    public void allowMic(boolean camera) {
        runOnUiThread(() -> {
            java.util.List<String> lacks = new java.util.ArrayList<>();
            for (String name : new String[] {"android.permission.RECORD_AUDIO", "android.permission.CAMERA"}) {
                boolean needed = camera || !name.endsWith("CAMERA");
                if (needed && checkSelfPermission(name) != 0) lacks.add(name);
            }
            if (lacks.isEmpty()) mic(true); else requestPermissions(lacks.toArray(new String[0]), CALL);
        });
    }
    public void record() {
        runOnUiThread(() -> {
            if (checkSelfPermission("android.permission.RECORD_AUDIO") == 0) {
                startRecord();
            } else {
                asking = true;
                requestPermissions(new String[] {"android.permission.RECORD_AUDIO"}, MIC);
            }
        });
    }
    @Override public void onRequestPermissionsResult(int request, String[] names, int[] results) {
        super.onRequestPermissionsResult(request, names, results);
        if (request == CALL) mic(checkSelfPermission("android.permission.RECORD_AUDIO") == 0);
        if (request != MIC || !asking) return;
        asking = false;
        if (results.length > 0 && results[0] == 0) startRecord(); else audio(DENIED, 0, 0);
    }
    private void startRecord() {
        dropRecord();
        try {
            take = File.createTempFile("ses", ".m4a", getCacheDir());
            recorder = Build.VERSION.SDK_INT >= 31 ? new MediaRecorder(this) : new MediaRecorder();
            recorder.setAudioSource(MediaRecorder.AudioSource.MIC);
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4);
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC);
            recorder.setAudioChannels(1);
            recorder.setAudioSamplingRate(44100);
            recorder.setAudioEncodingBitRate(48000);
            recorder.setOutputFile(take.getPath());
            recorder.prepare();
            recorder.start();
            audio(STARTED, 0, 0);
        } catch (Exception e) {
            android.util.Log.w("Turna", "Kayıt başlamadı", e);
            dropRecord();
            audio(FAILED, 0, 0);
        }
    }
    private void dropRecord() {
        if (recorder != null) recorder.release();
        recorder = null;
        if (take != null) take.delete();
        take = null;
    }
    public void recordStop(boolean keep) {
        runOnUiThread(() -> {
            asking = false;
            if (recorder == null) return;
            byte[] data = new byte[0];
            try {
                recorder.stop();
                if (keep) data = Files.readAllBytes(take.toPath());
            } catch (Exception e) {
                // Hiç ses gelmeden durdurulan kayıt hata verir, boş kayıt sayılır.
                android.util.Log.w("Turna", "Kayıt boş", e);
            }
            dropRecord();
            if (keep) audio(TAKEN, 0, 0, data);
        });
    }
    /** Arka planda mikrofon susar, o ana kadarki kayıt saklanır. */
    @Override protected void onStop() {
        recordStop(true);
        super.onStop();
    }
    @Override protected void onDestroy() {
        dropRecord();
        endPlay();
        super.onDestroy();
    }

    /** Çözülmüş ses diske yazılmadan bellekten çalınır. */
    public void play(int run, byte[] data, int from) {
        runOnUiThread(() -> {
            endPlay();
            AudioAttributes kind = new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build();
            focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                    .setAudioAttributes(kind).build();
            getSystemService(AudioManager.class).requestAudioFocus(focus);
            player = new MediaPlayer();
            player.setAudioAttributes(kind);
            player.setOnPreparedListener(p -> {
                if (from > 0) p.seekTo(from);
                p.start();
                audio(PLAYING, run, p.getDuration());
            });
            player.setOnCompletionListener(p -> { endPlay(); audio(ENDED, run, 0); });
            player.setOnErrorListener((p, what, extra) -> { endPlay(); audio(BROKEN, run, 0); return true; });
            try {
                player.setDataSource(new Memory(data));
                player.prepareAsync();
            } catch (Exception e) {
                android.util.Log.w("Turna", "Ses açılamadı", e);
                endPlay();
                audio(BROKEN, run, 0);
            }
        });
    }
    public void playStop() { runOnUiThread(this::endPlay); }
    private void endPlay() {
        if (player != null) player.release();
        player = null;
        if (focus != null) getSystemService(AudioManager.class).abandonAudioFocusRequest(focus);
        focus = null;
    }
    private static final class Memory extends MediaDataSource {
        private final byte[] data;
        Memory(byte[] data) { this.data = data; }
        @Override public int readAt(long at, byte[] into, int offset, int size) {
            if (at >= data.length) return -1;
            int count = (int) Math.min(size, data.length - at);
            System.arraycopy(data, (int) at, into, offset, count);
            return count;
        }
        @Override public long getSize() { return data.length; }
        @Override public void close() {}
    }
}
