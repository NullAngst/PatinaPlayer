package dev.patina.player;

import android.app.Activity;
import android.content.Context;
import android.media.AudioDeviceCallback;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.net.wifi.WifiManager;
import android.os.Handler;
import android.os.Looper;

import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.List;

/**
 * The line between Java and the Rust library. Calls into Rust are the
 * native methods; Rust calls the static methods below, from its own
 * threads, and they hop to the main thread where Android needs it.
 */
final class Native {
    /** What the media session asks the player to do. Rust has the same list. */
    static final int PLAY = 1;
    static final int PAUSE = 2;
    static final int TOGGLE = 3;
    static final int NEXT = 4;
    static final int BACK = 5;
    static final int STOP = 6;
    static final int SEEK = 7;
    /** The car's heart and shuffle buttons. */
    static final int LOVE = 8;
    static final int SHUFFLE = 9;
    // A song picked in the car's queue screen; arg is its queue id.
    static final int QUEUE_ITEM = 10;

    /** What's being picked. Rust has the same numbers. */
    static final int PICK_FOLDER = 1;
    static final int PICK_EQ_FILE = 2;
    static final int PICK_IMAGE = 3;
    static final int PICK_SAVE = 4;
    /** Any file, copied where Rust can read it: a playlist or smart playlist to import. */
    static final int PICK_DOCUMENT = 5;

    /** Playback state, as Rust reports it. */
    static final int STOPPED = 0;
    static final int PLAYING = 1;
    static final int PAUSED = 2;

    static Context app;
    static Handler main;
    // The Rust library is loaded and listening. A service Android starts
    // on its own (Android Auto, a widget tap) can run in a process where
    // the activity, and so the library, never started.
    private static volatile boolean ready;
    private static WeakReference<Activity> activity = new WeakReference<>(null);
    private static WifiManager.MulticastLock multicast;

    private Native() {}

    /** Called by MainActivity before android_main starts. */
    static void init(Activity a) {
        activity = new WeakReference<>(a);
        initCommon(a.getApplicationContext());
    }

    /**
     * Called by PlaybackService when Android starts it with no window: a
     * car connected with the app closed. Starts the player without the
     * window; opening the app later takes the same player over. Does
     * nothing while there's a player already.
     */
    static void initWithoutWindow(Context c) {
        if (ready) {
            // The window ran in this process, and may have closed since.
            startHeadless(c.getFilesDir().getPath());
            return;
        }
        System.loadLibrary("patina_android");
        initCommon(c.getApplicationContext());
        String audio = android.os.Build.VERSION.SDK_INT >= 33
            ? android.Manifest.permission.READ_MEDIA_AUDIO
            : android.Manifest.permission.READ_EXTERNAL_STORAGE;
        permissionsDone(c.checkSelfPermission(audio)
            == android.content.pm.PackageManager.PERMISSION_GRANTED);
        startHeadless(c.getFilesDir().getPath());
    }

    private static synchronized void initCommon(Context c) {
        if (ready) {
            return;
        }
        app = c;
        main = new Handler(Looper.getMainLooper());
        nativeInit();
        ready = true;
        // DLNA servers are found by a multicast search, which Android drops
        // unless an app holds this.
        if (multicast == null) {
            WifiManager wifi = (WifiManager) app.getSystemService(Context.WIFI_SERVICE);
            if (wifi != null) {
                multicast = wifi.createMulticastLock("patinaplayer-dlna");
                multicast.setReferenceCounted(false);
                multicast.acquire();
            }
        }
        watchDevices();
    }

    static boolean ready() {
        return ready;
    }

    // ----- Into Rust -----

    /**
     * What the car can browse under an id ("root" for the top): five
     * strings a row, the id, title, subtitle, flags ("b" browsable, "p"
     * playable, "g" show its rows as a grid of covers), and the heading
     * the row goes under, empty for none.
     */
    static native String[] browse(String parent);

    /** Play something the car picked, by its browse id. */
    static native void playMediaId(String id);

    /**
     * A cover's file for the car, by the key its browse row carried; null
     * for a key never given out. ArtProvider calls it.
     */
    static native String carArt(String key);

    /**
     * The system's Back: a gesture or the button. `edge` is 1 for a swipe
     * in from the left, 2 from the right, 0 when unknown.
     */
    static native void backPressed(int edge);

    /** What Android draws over the window, in pixels, as it changes. WindowBars calls it. */
    static native void insets(int left, int top, int right, int bottom);

    /** Keeps this class, so Rust's threads can find it. */
    static native void nativeInit();

    /** Start the player without the window, keeping things in this folder. */
    static native void startHeadless(String filesDir);

    /** The permission question is answered; true if music can be read. */
    static native void permissionsDone(boolean audio);

    /** One of the constants above; arg is the position in ms for SEEK. */
    static native void command(int cmd, long arg);

    /** The output devices there are now. */
    static native void devicesChanged(int[] ids, String[] names, boolean[] usb);

    /**
     * A pick's answer: the path, or null with why not (error), or null and
     * null when it was closed without picking.
     */
    static native void pickDone(int what, String path, String error);

    /** A text dialog's answer: each field's text, or null for cancel. */
    static native void promptDone(long id, String[] values);

    /** Search: a field's text as it's being typed. */
    static native void promptEdited(long id, int field, String text);

    // ----- From Rust -----

    /**
     * What's playing, for the media session and the notification. loved is
     * 0 when the song can't be hearted (nothing playing, radio), 1 not
     * hearted, 2 hearted. linked: the music comes from another device, or
     * goes to one. here: it comes out of this one.
     */
    static void onState(String title, String artist, String album, String artPath,
                        long durationMs, long positionMs, int state, int loved,
                        boolean shuffle, boolean linked, boolean here) {
        main.post(() -> PlaybackService.update(app, title, artist, album, artPath,
            durationMs, positionMs, state, loved, shuffle, linked, here));
    }

    /**
     * Put a USB DAC's mixer into bit-perfect mode at this format. Returns
     * null once it's set, or why not. rate 0 clears it again.
     */
    /**
     * What's queued, for the car's queue screen and the widget: ids, then
     * title, artist and cover key for each song in turn, and the id playing
     * (-1 none).
     */
    static void onQueue(long[] ids, String[] texts, long current) {
        main.post(() -> {
            PlaybackService.queue(ids, texts, current);
            NowPlayingWidget.queue(app, ids, texts, current);
        });
    }

    static String setBitPerfect(int deviceId, int rate, int bits, int channels) {
        return BitPerfect.set(app, deviceId, rate, bits, channels);
    }

    /** Back with nowhere left to go: out of the way, still playing. */
    static void moveToBack() {
        main.post(() -> {
            Activity a = activity.get();
            if (a != null) {
                a.moveTaskToBack(true);
            }
        });
    }

    /**
     * The theme's colors for the home screen widget, as ARGB: surface,
     * border, text, muted and accent. Sent when the theme changes.
     */
    static void widgetColors(int[] colors) {
        int[] copy = colors.clone();
        main.post(() -> NowPlayingWidget.setColors(app, copy));
    }

    /** The app is closing: take the notification down. */
    static void stopped() {
        main.post(() -> PlaybackService.stop(app));
    }

    /** Open the system's folder picker; the answer comes to pickDone. */
    static void pickFolder() {
        main.post(() -> Picker.start(activity.get(), PICK_FOLDER));
    }

    /** Open the system's file picker for an EQ file to import. */
    static void pickFile() {
        main.post(() -> Picker.start(activity.get(), PICK_EQ_FILE));
    }

    /** The system's save dialog, for a copy of the file at src. */
    static void saveCopy(String src, String name) {
        main.post(() -> Picker.save(activity.get(), src, name));
    }

    /** Open the system's picker for an image (an album's cover). */
    static void pickImage() {
        main.post(() -> Picker.start(activity.get(), PICK_IMAGE));
    }

    /** Open the system's picker for any file (a playlist to import). */
    static void pickDocument() {
        main.post(() -> Picker.start(activity.get(), PICK_DOCUMENT));
    }

    /** Show a text dialog; the answer comes to promptDone. */
    static void prompt(long id, String title, String message, String[] labels, String[] values,
                       boolean[] secret, String ok, boolean live, boolean light,
                       String[] suggestions) {
        main.post(() -> Prompts.show(activity.get(), id, title, message, labels, values,
            secret, ok, live, light, suggestions));
    }

    /** Android's Material You palettes, in the order Rust reads them. */
    private static final String[] TONAL = {
        "system_accent1_", "system_accent2_", "system_accent3_",
        "system_neutral1_", "system_neutral2_",
    };
    private static final int[] SHADES = {0, 10, 50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000};

    /**
     * The system's colors for the System theme: five tonal palettes of
     * thirteen shades each (ARGB), then 1 for dark mode or 0 for light.
     * Null before Android 12, which has no Material You. Looked up by name,
     * so this builds against any SDK.
     */
    /**
     * Whether the phone is in car mode: Android Auto sets it while it
     * runs, and so do driving modes built on it. The window switches to
     * Minimal UX then, if that's turned on.
     */
    /**
     * The media volume, 0 to 1, or -1 if there's no AudioManager. The app's
     * volume slider shows and sets this one, so the phone's volume buttons
     * and the slider are the same volume.
     */
    static float musicVolume() {
        if (app == null) {
            return -1f;
        }
        AudioManager am = (AudioManager) app.getSystemService(Context.AUDIO_SERVICE);
        if (am == null) {
            return -1f;
        }
        int max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        if (max <= 0) {
            return -1f;
        }
        return am.getStreamVolume(AudioManager.STREAM_MUSIC) / (float) max;
    }

    /** Set the media volume, 0 to 1, to the nearest step. No system panel: the app shows its own. */
    static void setMusicVolume(float v) {
        if (app == null) {
            return;
        }
        AudioManager am = (AudioManager) app.getSystemService(Context.AUDIO_SERVICE);
        if (am == null) {
            return;
        }
        int max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        int step = Math.round(Math.max(0f, Math.min(1f, v)) * max);
        try {
            am.setStreamVolume(AudioManager.STREAM_MUSIC, step, 0);
        } catch (SecurityException e) {
            // Do Not Disturb can refuse a change; the slider follows the
            // real volume on its next read.
        }
    }

    /**
     * A short buzz under the finger: 0 a long press, 1 a tick (a row
     * picked), 2 the lightest (passing a letter on the scrubber). Through
     * the window's view, so it follows the system's touch feedback setting.
     */
    static void haptic(int kind) {
        main.post(() -> {
            Activity a = activity.get();
            if (a == null) {
                return;
            }
            android.view.View v = a.getWindow().getDecorView();
            int c;
            switch (kind) {
                case 0:
                    c = android.view.HapticFeedbackConstants.LONG_PRESS;
                    break;
                case 2:
                    c = android.view.HapticFeedbackConstants.CLOCK_TICK;
                    break;
                default:
                    c = android.os.Build.VERSION.SDK_INT >= 27
                        ? android.view.HapticFeedbackConstants.KEYBOARD_PRESS
                        : android.view.HapticFeedbackConstants.VIRTUAL_KEY;
                    break;
            }
            v.performHapticFeedback(c);
        });
    }

    static boolean isDriving() {
        if (app == null) {
            return false;
        }
        android.app.UiModeManager um =
            (android.app.UiModeManager) app.getSystemService(Context.UI_MODE_SERVICE);
        return um != null
            && um.getCurrentModeType() == android.content.res.Configuration.UI_MODE_TYPE_CAR;
    }

    /**
     * The CA certificates installed in Android's settings, as PEM, for
     * Settings, Connections, Trust certificates installed on this phone.
     * AndroidCAStore lists them with a "user:" prefix beside the system's.
     */
    static String phoneCertificates() {
        try {
            java.security.KeyStore ks = java.security.KeyStore.getInstance("AndroidCAStore");
            ks.load(null);
            StringBuilder pem = new StringBuilder();
            for (java.util.Enumeration<String> e = ks.aliases(); e.hasMoreElements(); ) {
                String alias = e.nextElement();
                if (!alias.startsWith("user:")) {
                    continue;
                }
                java.security.cert.Certificate c = ks.getCertificate(alias);
                if (c == null) {
                    continue;
                }
                pem.append("-----BEGIN CERTIFICATE-----\n")
                    .append(android.util.Base64.encodeToString(c.getEncoded(), android.util.Base64.DEFAULT))
                    .append("-----END CERTIFICATE-----\n");
            }
            return pem.toString();
        } catch (Exception ex) {
            android.util.Log.w("PatinaPlayer", "can't read the phone's certificates", ex);
            return null;
        }
    }

    /**
     * The phone's name, for another player it controls or is controlled by:
     * the one in Android's settings (About phone), or the model.
     */
    static String deviceName() {
        String name = android.provider.Settings.Global.getString(
            app.getContentResolver(), android.provider.Settings.Global.DEVICE_NAME);
        return name == null || name.trim().isEmpty() ? android.os.Build.MODEL : name;
    }

    static int[] systemColors() {
        if (android.os.Build.VERSION.SDK_INT < 31 || app == null) {
            return null;
        }
        Activity a = activity.get();
        android.content.res.Resources res = a != null ? a.getResources() : app.getResources();
        int[] out = new int[TONAL.length * SHADES.length + 1];
        int k = 0;
        for (String p : TONAL) {
            for (int shade : SHADES) {
                int id = res.getIdentifier(p + shade, "color", "android");
                if (id == 0) {
                    return null;
                }
                out[k++] = res.getColor(id, null);
            }
        }
        int night = res.getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK;
        out[k] = night == android.content.res.Configuration.UI_MODE_NIGHT_YES ? 1 : 0;
        return out;
    }

    // ----- Devices -----

    private static void watchDevices() {
        AudioManager am = (AudioManager) app.getSystemService(Context.AUDIO_SERVICE);
        am.registerAudioDeviceCallback(new AudioDeviceCallback() {
            @Override
            public void onAudioDevicesAdded(AudioDeviceInfo[] added) {
                reportDevices(am);
            }

            @Override
            public void onAudioDevicesRemoved(AudioDeviceInfo[] removed) {
                reportDevices(am);
            }
        }, main);
        reportDevices(am);
    }

    private static void reportDevices(AudioManager am) {
        List<AudioDeviceInfo> keep = new ArrayList<>();
        for (AudioDeviceInfo d : am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            if (label(d.getType()) != null) {
                keep.add(d);
            }
        }
        int[] ids = new int[keep.size()];
        String[] names = new String[keep.size()];
        boolean[] usb = new boolean[keep.size()];
        for (int i = 0; i < keep.size(); i++) {
            AudioDeviceInfo d = keep.get(i);
            ids[i] = d.getId();
            String product = d.getProductName() == null ? "" : d.getProductName().toString();
            String kind = label(d.getType());
            names[i] = product.isEmpty() || product.equals(android.os.Build.MODEL)
                ? kind
                : kind + " (" + product + ")";
            usb[i] = BitPerfect.isUsb(d);
        }
        devicesChanged(ids, names, usb);
    }

    /** Devices worth offering, by kind. Null for the rest (earpiece, buses). */
    private static String label(int type) {
        switch (type) {
            case AudioDeviceInfo.TYPE_BUILTIN_SPEAKER: return "Speaker";
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES: return "Headphones";
            case AudioDeviceInfo.TYPE_WIRED_HEADSET: return "Headset";
            case AudioDeviceInfo.TYPE_USB_DEVICE: return "USB audio";
            case AudioDeviceInfo.TYPE_USB_HEADSET: return "USB headset";
            case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP: return "Bluetooth";
            case AudioDeviceInfo.TYPE_HDMI: return "HDMI";
            case AudioDeviceInfo.TYPE_LINE_ANALOG: return "Line out";
            case AudioDeviceInfo.TYPE_LINE_DIGITAL: return "Digital out";
            default: return null;
        }
    }
}
