package dev.padros.turna;

import android.content.Context;
import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.display.DisplayManager;
import android.media.Image;
import android.media.ImageReader;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaFormat;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.util.Log;
import android.util.Range;
import android.view.Display;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.util.Collections;

/** Görüntülü aramanın kamerası ve telefonun kendi H.264 kodlayıcısı. */
final class Lens {
    private static final String AVC = "video/avc";
    private static final int WIDE = 640, HIGH = 480, PACE = 20;

    /** Kareyi alır, çevirir, önizler. Gönderilecekse (en << 16 | boy), yoksa 0. */
    private static native int filmed(ByteBuffer y, ByteBuffer u, ByteBuffer v,
            int row, int half, int step, int wide, int high, int turn);
    /** Çevrilmiş kareyi kodlayıcının düzlemlerine yazar. */
    private static native boolean fill(ByteBuffer y, ByteBuffer u, ByteBuffer v, int row, int half, int step);
    /** İstenen hız (bit/sn). Tam kare de isteniyorsa eksi. */
    private static native int wish();
    private static native void coded(ByteBuffer data, int from, int size, boolean settings, boolean key);
    /** Çözülecek sıradaki kare. Arama bittiyse null, henüz yoksa boş. */
    private static native byte[] next();
    private static native void watched(ByteBuffer y, ByteBuffer u, ByteBuffer v,
            int row, int half, int step, int wide, int high);
    private static native void failed();
    /** Kamera açılamadı veya elinden alındı. */
    private static native void blind();

    /** Son başlayan çözücü çalışır, önceki aramanınki durur. */
    private static volatile int watches;
    private static volatile boolean busy;
    private final Context context;
    private HandlerThread thread;
    private Handler hand;
    private CameraDevice camera;
    private ImageReader reader;
    private MediaCodec coder;
    private int size, rate;
    private long last;
    /** Her açılışta artar, kapanan kameranın geç gelen olayları böyle ayrılır. */
    private volatile int run;

    Lens(Context context) { this.context = context; }

    synchronized void open(boolean front) {
        close();
        int mine = run;
        thread = new HandlerThread("kamera");
        thread.start();
        hand = new Handler(thread.getLooper());
        hand.post(() -> start(front, mine));
    }
    synchronized void close() {
        run++;
        if (thread == null) return;
        Handler old = hand;
        HandlerThread ending = thread;
        thread = null;
        hand = null;
        old.post(() -> { release(); ending.quitSafely(); });
        try { ending.join(1500); } catch (InterruptedException e) { Thread.currentThread().interrupt(); }
    }
    private void release() {
        if (camera != null) camera.close();
        if (reader != null) reader.close();
        dropCoder();
        camera = null;
        reader = null;
    }
    private void dropCoder() {
        if (coder != null) coder.release();
        coder = null;
        size = 0;
    }
    private void fail(int mine, String why, Exception e) {
        Log.w("Turna", why, e);
        if (mine == run) blind();
    }
    private void start(boolean front, int mine) {
        CameraManager manager = context.getSystemService(CameraManager.class);
        try {
            String chosen = null;
            int want = front ? CameraCharacteristics.LENS_FACING_FRONT : CameraCharacteristics.LENS_FACING_BACK;
            String[] all = manager.getCameraIdList();
            for (String id : all) {
                Integer facing = manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING);
                if (chosen == null && facing != null && facing == want) chosen = id;
            }
            if (chosen == null && all.length > 0) chosen = all[0];
            if (chosen == null) { fail(mine, "Kamera yok", null); return; }
            CameraCharacteristics about = manager.getCameraCharacteristics(chosen);
            Integer sensor = about.get(CameraCharacteristics.SENSOR_ORIENTATION);
            Integer facing = about.get(CameraCharacteristics.LENS_FACING);
            int sign = facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT ? 1 : -1;
            int base = sensor == null ? 0 : sensor;
            reader = ImageReader.newInstance(WIDE, HIGH, ImageFormat.YUV_420_888, 3);
            reader.setOnImageAvailableListener(r -> {
                try (Image image = r.acquireLatestImage()) {
                    if (image != null && mine == run) film(image, (base - turned() * sign + 360) % 360);
                } catch (IllegalStateException | IOException e) {
                    Log.w("Turna", "Kare işlenemedi", e);
                    dropCoder();
                }
            }, hand);
            manager.openCamera(chosen, new CameraDevice.StateCallback() {
                @Override public void onOpened(CameraDevice device) {
                    if (mine != run) { device.close(); return; }
                    camera = device;
                    try { capture(device, pace(about), mine); }
                    catch (CameraAccessException | IllegalStateException e) { fail(mine, "Kamera başlamadı", e); }
                }
                @Override public void onDisconnected(CameraDevice device) {
                    device.close();
                    fail(mine, "Kamera başka uygulamaya geçti", null);
                }
                @Override public void onError(CameraDevice device, int error) {
                    device.close();
                    fail(mine, "Kamera hatası " + error, null);
                }
            }, hand);
        } catch (CameraAccessException | SecurityException | IllegalArgumentException e) {
            fail(mine, "Kamera açılamadı", e);
        }
    }
    /** Loş ışıkta kare hızı düşebilsin, aydınlıkta boşuna yükselmesin. */
    private static Range<Integer> pace(CameraCharacteristics about) {
        Range<Integer>[] all = about.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES);
        Range<Integer> best = null;
        if (all != null) for (Range<Integer> r : all) {
            if (r.getUpper() < PACE || r.getUpper() > 30) continue;
            if (best == null || r.getLower() < best.getLower()) best = r;
        }
        return best;
    }
    private void capture(CameraDevice device, Range<Integer> pace, int mine) throws CameraAccessException {
        CaptureRequest.Builder ask = device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD);
        ask.addTarget(reader.getSurface());
        if (pace != null) ask.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, pace);
        device.createCaptureSession(Collections.singletonList(reader.getSurface()),
                new CameraCaptureSession.StateCallback() {
            @Override public void onConfigured(CameraCaptureSession session) {
                if (mine != run) return;
                try { session.setRepeatingRequest(ask.build(), null, hand); }
                catch (CameraAccessException | IllegalStateException e) { fail(mine, "Kamera akmadı", e); }
            }
            @Override public void onConfigureFailed(CameraCaptureSession session) {
                fail(mine, "Kamera ayarlanamadı", null);
            }
        }, hand);
    }
    /** Ekranın dönüklüğü, derece. */
    private int turned() {
        Display display = context.getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        return display == null ? 0 : display.getRotation() * 90;
    }

    private void film(Image image, int turn) throws IOException {
        long now = SystemClock.elapsedRealtime();
        if (now - last < 1000 / PACE - 8) return;
        last = now;
        Image.Plane[] p = image.getPlanes();
        int got = filmed(p[0].getBuffer(), p[1].getBuffer(), p[2].getBuffer(), p[0].getRowStride(),
                p[1].getRowStride(), p[1].getPixelStride(), image.getWidth(), image.getHeight(), turn);
        if (got == 0) return;
        int wish = wish(), pace = Math.abs(wish);
        boolean fresh = coder == null || size != got;
        if (fresh) {
            dropCoder();
            coder = coder(got >> 16, got & 0xffff, pace);
            size = got;
            rate = pace;
        } else {
            Bundle ask = new Bundle();
            if (wish < 0) ask.putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0);
            if (Math.abs(pace - rate) > rate / 20) {
                ask.putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, pace);
                rate = pace;
            }
            if (!ask.isEmpty()) coder.setParameters(ask);
        }
        int at = coder.dequeueInputBuffer(10_000);
        if (at >= 0) {
            Image to = coder.getInputImage(at);
            boolean ready = false;
            if (to != null) {
                Image.Plane[] q = to.getPlanes();
                ready = fill(q[0].getBuffer(), q[1].getBuffer(), q[2].getBuffer(),
                        q[0].getRowStride(), q[1].getRowStride(), q[1].getPixelStride());
            }
            coder.queueInputBuffer(at, 0, ready ? bytes(got) : 0, now * 1000, 0);
        }
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        // Telefon kodlayıcısı kareyi birkaç milisaniyede bitirir, yetişmeyen sonraki turda alınır.
        for (int out; (out = coder.dequeueOutputBuffer(info, 15_000)) != MediaCodec.INFO_TRY_AGAIN_LATER; ) {
            if (out < 0) continue;
            ByteBuffer data = coder.getOutputBuffer(out);
            if (data != null && info.size > 0) {
                coded(data, info.offset, info.size, (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0,
                        (info.flags & MediaCodec.BUFFER_FLAG_KEY_FRAME) != 0);
            }
            coder.releaseOutputBuffer(out, false);
            if (info.size > 0 && (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) break;
        }
    }
    private static int bytes(int size) { return (size >> 16) * (size & 0xffff) * 3 / 2; }
    private static MediaCodec coder(int wide, int high, int rate) throws IOException {
        MediaFormat format = MediaFormat.createVideoFormat(AVC, wide, high);
        format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible);
        format.setInteger(MediaFormat.KEY_BIT_RATE, rate);
        format.setInteger(MediaFormat.KEY_FRAME_RATE, PACE);
        format.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10);
        format.setInteger(MediaFormat.KEY_PRIORITY, 0);
        format.setInteger(MediaFormat.KEY_PROFILE, MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline);
        format.setInteger(MediaFormat.KEY_LEVEL, MediaCodecInfo.CodecProfileLevel.AVCLevel31);
        format.setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR);
        MediaCodec codec = MediaCodec.createEncoderByType(AVC);
        try {
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        } catch (IllegalArgumentException | IllegalStateException e) {
            // Sabit hızı desteklemeyen kodlayıcı.
            codec.release();
            codec = MediaCodec.createEncoderByType(AVC);
            format.setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_VBR);
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        }
        codec.start();
        return codec;
    }

    /** Karşı tarafın karelerini çözer, arama bitene kadar sürer. */
    static void watch() {
        int mine = ++watches;
        busy = true;
        MediaCodec codec = null;
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        long time = 0;
        try {
            for (byte[] data; mine == watches && (data = next()) != null; ) {
                try {
                    if (codec == null && data.length > 0) codec = decoder();
                    if (codec == null) continue;
                    if (data.length > 0) {
                        int at = codec.dequeueInputBuffer(100_000);
                        ByteBuffer to = at < 0 ? null : codec.getInputBuffer(at);
                        if (to == null || to.capacity() < data.length) {
                            if (at >= 0) codec.queueInputBuffer(at, 0, 0, time, 0);
                            failed();
                        } else {
                            to.clear();
                            to.put(data);
                            codec.queueInputBuffer(at, 0, data.length, time += 50_000, 0);
                        }
                    }
                    for (int out; (out = codec.dequeueOutputBuffer(info, 10_000)) != MediaCodec.INFO_TRY_AGAIN_LATER; ) {
                        if (out < 0) continue;
                        if (info.size > 0) show(codec.getOutputImage(out));
                        codec.releaseOutputBuffer(out, false);
                    }
                } catch (IllegalStateException | IOException e) {
                    Log.w("Turna", "Görüntü çözülemedi", e);
                    if (codec != null) codec.release();
                    codec = null;
                    failed();
                }
            }
        } finally {
            if (codec != null) codec.release();
            if (mine == watches) busy = false;
        }
    }
    static boolean watching() { return busy; }
    private static MediaCodec decoder() throws IOException {
        MediaFormat format = MediaFormat.createVideoFormat(AVC, WIDE, HIGH);
        format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible);
        format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 1 << 20);
        format.setInteger(MediaFormat.KEY_PRIORITY, 0);
        if (Build.VERSION.SDK_INT >= 30) format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
        MediaCodec codec = MediaCodec.createDecoderByType(AVC);
        try {
            codec.configure(format, null, null, 0);
            codec.start();
        } catch (IllegalArgumentException | IllegalStateException e) {
            codec.release();
            throw new IOException(e);
        }
        return codec;
    }
    private static void show(Image image) {
        if (image == null) return;
        Rect crop = image.getCropRect();
        Image.Plane[] p = image.getPlanes();
        watched(p[0].getBuffer(), p[1].getBuffer(), p[2].getBuffer(), p[0].getRowStride(),
                p[1].getRowStride(), p[1].getPixelStride(), crop.width(), crop.height());
        image.close();
    }
}
