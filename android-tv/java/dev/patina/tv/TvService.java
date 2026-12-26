package dev.patina.tv;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;

/**
 * Runs for as long as something plays here, so it goes on with another app
 * in front: the TV's own controls show it and the remote's play and pause
 * reach it. Another app that starts to play pauses it.
 */
public class TvService extends Service {
    private static final String CHANNEL = "playing";
    private static final int NOTE = 1;

    private static final long LINGER_MS = 15000;
    private static final Handler LATER = new Handler(Looper.getMainLooper());

    private static TvService running;
    private static boolean wanted;
    private static String title = "", artist = "", album = "";
    private static boolean playing;
    private static long length;

    private MediaSession session;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private boolean focused;
    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock wifi;

    /** Bluetooth headphones off: pause instead of going on out loud. */
    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            Native.press(Native.PAUSE);
        }
    };

    /** From Rust, on the main thread, whenever any of it changes. */
    static void show(Context c, String t, String ar, String al, boolean on, long ms) {
        LATER.removeCallbacksAndMessages(null);
        title = t;
        artist = ar;
        album = al;
        playing = on;
        length = ms;
        if (running != null) {
            running.refresh();
        } else if (!wanted) {
            // Android lets an app start one while it's in front. In the
            // back it can't, and then the sound still plays for as long as
            // the system leaves the app alone.
            wanted = true;
            try {
                c.startForegroundService(new Intent(c, TvService.class));
            } catch (RuntimeException e) {
                wanted = false;
                android.util.Log.w("PatinaPlayerTV", "can't keep playing in the back", e);
            }
        }
    }

    /**
     * Whoever played is gone, or only out of reach for a moment. Android
     * doesn't let this start again from the back, so it stays a while.
     */
    static void over(Context c) {
        playing = false;
        if (running != null) {
            running.refresh();
        }
        LATER.removeCallbacksAndMessages(null);
        LATER.postDelayed(() -> nothing(c), LINGER_MS);
    }

    /** Nothing plays, and that's it. */
    static void nothing(Context c) {
        LATER.removeCallbacksAndMessages(null);
        wanted = false;
        if (running != null) {
            running.stopForeground(STOP_FOREGROUND_REMOVE);
            running.stopSelf();
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        running = this;
        NotificationChannel ch = new NotificationChannel(CHANNEL, "Playing",
            NotificationManager.IMPORTANCE_LOW);
        getSystemService(NotificationManager.class).createNotificationChannel(ch);
        session = new MediaSession(this, "PatinaPlayer TV");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { Native.press(Native.PLAY); }
            @Override public void onPause() { Native.press(Native.PAUSE); }
            @Override public void onSkipToNext() { Native.press(Native.NEXT); }
            @Override public void onSkipToPrevious() { Native.press(Native.PREVIOUS); }
        });
        session.setSessionActivity(open());
        session.setActive(true);
        audio = getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build())
            .setOnAudioFocusChangeListener(this::onFocus)
            .build();
        registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        awake = getSystemService(PowerManager.class)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "patinaplayer-tv:playing");
        awake.setReferenceCounted(false);
        WifiManager w = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
        if (w != null) {
            // Low latency only works with the app in front, and this is for
            // when it isn't. From 34 on the other one is the same thing.
            wifi = w.createWifiLock(Build.VERSION.SDK_INT >= 34
                ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                : WifiManager.WIFI_MODE_FULL_HIGH_PERF, "patinaplayer-tv");
            wifi.setReferenceCounted(false);
        }
    }

    @Override
    public int onStartCommand(Intent i, int flags, int id) {
        // Android wants this within seconds of the start, whatever has
        // happened since.
        note();
        if (!wanted) {
            nothing(this);
        } else {
            refresh();
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() {
        running = null;
        unregisterReceiver(noisy);
        hold(false);
        audio.abandonAudioFocusRequest(focus);
        session.release();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }

    private void refresh() {
        hold(playing);
        if (playing && !focused) {
            focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
        session.setMetadata(new MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, length > 0 ? length : -1)
            .build());
        session.setPlaybackState(new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT
                | PlaybackState.ACTION_SKIP_TO_PREVIOUS)
            .setState(playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED,
                PlaybackState.PLAYBACK_POSITION_UNKNOWN, playing ? 1f : 0f)
            .build());
        note();
    }

    /** Another app plays: this one makes way, and stays paused. */
    private void onFocus(int change) {
        if (change == AudioManager.AUDIOFOCUS_GAIN) {
            focused = true;
        } else if (change != AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) {
            focused = false;
            Native.press(Native.PAUSE);
        }
    }

    /** Keep the box and its Wi-Fi awake, or let them go. */
    private void hold(boolean on) {
        if (on) {
            awake.acquire();
            if (wifi != null) {
                wifi.acquire();
            }
        } else {
            awake.release();
            if (wifi != null) {
                wifi.release();
            }
        }
    }

    private void note() {
        Notification n = new Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_patina)
            .setContentTitle(title.isEmpty() ? getString(R.string.name) : title)
            .setContentText(artist)
            .setContentIntent(open())
            .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()))
            .setOngoing(playing)
            .build();
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTE, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(NOTE, n);
        }
    }

    private PendingIntent open() {
        return PendingIntent.getActivity(this, 0, new Intent(this, TvActivity.class),
            PendingIntent.FLAG_IMMUTABLE);
    }
}
