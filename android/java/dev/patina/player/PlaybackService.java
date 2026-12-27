package dev.patina.player;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaDescription;
import android.media.MediaMetadata;
import android.media.browse.MediaBrowser;
import android.media.session.MediaSession;
import android.media.session.MediaSessionManager;
import android.media.session.PlaybackState;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.Process;
import android.os.SystemClock;
import android.service.media.MediaBrowserService;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Keeps the music going with the screen off or the app in the background:
 * a foreground service with the media notification, the media session the
 * lock screen, Bluetooth buttons and Android Auto talk to, audio focus,
 * and pausing when headphones come out. All of it follows what the Rust
 * player reports through {@link Native#onState}.
 *
 * It keeps the phone awake while it plays, and its Wi-Fi too if another
 * device has a part in it. Music that comes out of this phone's own speaker
 * does the first by itself, but music it sends to another device, or that
 * another one sends here, stops a while after the screen goes off without
 * that.
 *
 * It's a MediaBrowserService so Android Auto takes it for a music app and
 * drives its session: next and previous on the car's screen and wheel
 * buttons, instead of the generic controls (seek back and forward) it
 * gives an app it doesn't know. The car's tabs are Home (shuffle,
 * Favorites, Recently played, Recently added, Mixes), Artists, Albums,
 * Playlists and Folders; the tree comes from the Rust library
 * (patina_core::browse::auto) and picking a song there plays its list from
 * that song. Beside the transport the car shows a heart for the song
 * playing and a shuffle button, and its queue screen lists what's
 * coming up (picking a song there plays it).
 *
 * A car can bind this with the app closed. Then there's no player yet,
 * and this starts one without the window (Native.initWithoutWindow), so
 * the car browses and plays as it would with the app open.
 */
public class PlaybackService extends MediaBrowserService {
    private static final String CHANNEL = "playback";
    private static final int NOTE_ID = 1;
    private static final String ACTION = "dev.patina.player.ACTION";
    private static final String ROOT = "root";
    /** The root other apps get: nothing under it. */
    private static final String EMPTY_ROOT = "empty";

    /**
     * Apps that may browse the library, besides this one and the system:
     * Android Auto, the Assistant and the system's media controls. Any
     * other app gets an empty root. It still sees what's playing through
     * the media session, as Android lets any app, but not the library.
     * MediaBrowserService has already checked that the package name
     * belongs to the caller's uid.
     */
    private static final Set<String> BROWSERS = new HashSet<>(Arrays.asList(
        "com.google.android.projection.gearhead",
        "com.google.android.carassistant",
        "com.google.android.googlequicksearchbox",
        "com.google.android.apps.automotive.templates.host",
        "com.google.android.autosimulator",
        "com.android.systemui"
    ));

    private static boolean mayBrowse(String pkg, int uid) {
        return uid == Process.myUid() || uid == Process.SYSTEM_UID || BROWSERS.contains(pkg);
    }
    // Ask Android Auto to keep the next and previous slots for those two
    // buttons, never giving them to anything else. Strings from
    // androidx.media's MediaConstants, which this app doesn't link.
    private static final String RESERVE_NEXT =
        "android.media.playback.ALWAYS_RESERVE_SPACE_FOR.ACTION_SKIP_TO_NEXT";
    private static final String RESERVE_PREV =
        "android.media.playback.ALWAYS_RESERVE_SPACE_FOR.ACTION_SKIP_TO_PREVIOUS";
    // How the car lays rows out, and how many tabs it has room for. Also
    // from androidx.media's MediaConstants.
    private static final String STYLE_SUPPORTED = "android.media.browse.CONTENT_STYLE_SUPPORTED";
    private static final String STYLE_BROWSABLE = "android.media.browse.CONTENT_STYLE_BROWSABLE_HINT";
    private static final String STYLE_PLAYABLE = "android.media.browse.CONTENT_STYLE_PLAYABLE_HINT";
    private static final String STYLE_GROUP = "android.media.browse.CONTENT_STYLE_GROUP_TITLE_HINT";
    private static final String ROOT_LIMIT = "androidx.media.MediaBrowserCompat.Extras.KEY_ROOT_CHILDREN_LIMIT";
    private static final String SEARCH_SUPPORTED = "android.media.browse.SEARCH_SUPPORTED";
    private static final int STYLE_LIST = 1;
    private static final int STYLE_GRID = 2;
    // The car's own buttons beside play and pause.
    private static final String ACT_LOVE = "dev.patina.player.LOVE";
    private static final String ACT_SHUFFLE = "dev.patina.player.SHUFFLE";
    // Newer Android Auto draws its own icon for a custom action given one
    // of Media3's CommandButton.ICON_ numbers under this key, and ignores
    // the app's drawable. Older versions draw the drawable. From
    // androidx.media3.session.MediaConstants and CommandButton.
    private static final String ICON_COMPAT =
        "androidx.media3.session.EXTRAS_KEY_COMMAND_BUTTON_ICON_COMPAT";
    private static final int ICON_HEART_FILLED = 0xfe87d;
    private static final int ICON_HEART_UNFILLED = 0xe87d;
    private static final int ICON_SHUFFLE_ON = 0xe043;
    private static final int ICON_SHUFFLE_OFF = 0xfe044;

    /**
     * How long a pause stays in the foreground. Once it has left that,
     * Android 12 and later only let it back after a tap here, so a Play
     * from another device, or the end of a call, couldn't bring the music
     * back. Android's own advice is ten minutes.
     */
    private static final long LINGER_MS = 10 * 60 * 1000;

    private static PlaybackService running;
    // Android was asked to start it, and wants it in the foreground before
    // anything else: stopping it sooner crashes the app.
    private static boolean starting;
    // The latest state, kept for when the service is (re)created.
    private static String title = "", artist = "", album = "", artPath = "";
    private static long duration, position, positionAt;
    private static int state = Native.STOPPED;
    // 0 can't be hearted, 1 not hearted, 2 hearted.
    private static int loved;
    private static boolean shuffle;
    // Another device has a part in it: the music comes from there or goes
    // there, so a pause has to stay in touch too.
    private static boolean linked;
    // It comes out of this device. Another one's music has nothing to do
    // with the other apps here, or with the headphones.
    private static boolean here = true;
    // The car's queue screen: part of the queue around the song playing.
    private static List<MediaSession.QueueItem> queue = new ArrayList<>();
    private static long queueActive = -1;

    private MediaSession session;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private boolean focusHeld;
    private boolean resumeOnGain;
    private String shownArt;
    private Bitmap art;
    // Started (not just bound by a car), so it outlives the car unbinding.
    private boolean started;
    // A car, or another app that browses, is connected.
    private boolean bound;
    // Paused, and still in the foreground: for LINGER_MS, and then rested.
    private boolean lingers;
    private boolean rested;
    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock wifi;
    private final Handler later = new Handler(Looper.getMainLooper());
    private final Runnable rest = this::rest;

    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            // Headphones out: pause instead of playing out loud.
            if (here && AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(i.getAction())) {
                Native.command(Native.PAUSE, 0);
            }
        }
    };

    /** From Native.onState, on the main thread. */
    static void update(Context ctx, String t, String ar, String al, String artFile,
                       long durMs, long posMs, int st, int love, boolean shuf,
                       boolean link, boolean outHere) {
        boolean wasStopped = state == Native.STOPPED;
        title = t; artist = ar; album = al; artPath = artFile;
        loved = love; shuffle = shuf; linked = link; here = outHere;
        duration = durMs; position = posMs; positionAt = SystemClock.elapsedRealtime();
        state = st;
        NowPlayingWidget.show(ctx, t, ar, artFile, st, durMs, posMs);
        if (running != null) {
            running.refresh();
        } else if (!starting && (st == Native.PLAYING || (wasStopped && st == Native.PAUSED))) {
            start(ctx);
        }
    }

    /**
     * Android lets an app start this while it's in front. In the back it
     * mostly can't, and another device can press Play then: the music
     * plays for as long as Android leaves the app alone, and the next
     * report tries again.
     */
    private static boolean start(Context ctx) {
        try {
            ctx.startForegroundService(new Intent(ctx, PlaybackService.class));
            starting = true;
        } catch (RuntimeException e) {
            android.util.Log.w("PatinaPlayer", "can't keep playing in the back", e);
        }
        return starting;
    }

    /** From Native.onQueue, on the main thread. */
    static void queue(long[] ids, String[] texts, long current) {
        List<MediaSession.QueueItem> q = new ArrayList<>(ids.length);
        for (int i = 0; i < ids.length && i * 3 + 2 < texts.length; i++) {
            MediaDescription.Builder d = new MediaDescription.Builder()
                .setMediaId("queue:" + ids[i])
                .setTitle(texts[i * 3]);
            String sub = texts[i * 3 + 1];
            if (sub != null && !sub.isEmpty()) {
                d.setSubtitle(sub);
            }
            String art = texts[i * 3 + 2];
            if (art != null && !art.isEmpty()) {
                d.setIconUri(ArtProvider.uriFor(art));
            }
            q.add(new MediaSession.QueueItem(d.build(), ids[i]));
        }
        queue = q;
        queueActive = current;
        if (running != null) {
            running.session.setQueue(queue.isEmpty() ? null : queue);
            running.refresh();
        }
    }

    static void stop(Context ctx) {
        state = Native.STOPPED;
        linked = false;
        here = true;
        NowPlayingWidget.show(ctx, title, artist, artPath, Native.STOPPED, 0, 0);
        if (running != null) {
            running.end();
            if (running.bound) {
                // The car stays connected, and would press buttons on a
                // player that's gone.
                running.playWithoutWindow();
            }
        }
    }

    /** Nothing plays: out of the foreground, and gone unless a car is connected. */
    private void end() {
        hold(false);
        stopLingering();
        if (starting) {
            // onStartCommand comes first, and does this then.
            return;
        }
        started = false;
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    /** Start the player for the car, unless the window or a car has one. */
    private void playWithoutWindow() {
        try {
            Native.initWithoutWindow(this);
        } catch (Throwable t) {
            android.util.Log.e("PatinaPlayer", "can't start the player for the car", t);
        }
    }

    @Override
    public IBinder onBind(Intent i) {
        bound = true;
        return super.onBind(i);
    }

    @Override
    public void onRebind(Intent i) {
        bound = true;
        super.onRebind(i);
    }

    @Override
    public boolean onUnbind(Intent i) {
        bound = false;
        super.onUnbind(i);
        // So the next car gets to onRebind.
        return true;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        running = this;
        PowerManager power = getSystemService(PowerManager.class);
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "patinaplayer:playing");
        awake.setReferenceCounted(false);
        WifiManager w = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
        if (w != null) {
            // Low latency only works with the app in front and the screen
            // on, and this is for when they aren't. From 34 on the other
            // one is the same thing.
            wifi = w.createWifiLock(Build.VERSION.SDK_INT >= 34
                ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                : WifiManager.WIFI_MODE_FULL_HIGH_PERF, "patinaplayer");
            wifi.setReferenceCounted(false);
        }
        // Started by a car with the app closed, or its window: no player
        // yet, or none any more.
        playWithoutWindow();
        audio = (AudioManager) getSystemService(AUDIO_SERVICE);
        NotificationManager nm = getSystemService(NotificationManager.class);
        NotificationChannel ch = new NotificationChannel(CHANNEL, "Playback",
            NotificationManager.IMPORTANCE_LOW);
        ch.setShowBadge(false);
        nm.createNotificationChannel(ch);

        session = new MediaSession(this, "PatinaPlayer");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { Native.command(Native.PLAY, 0); }
            @Override public void onPause() { Native.command(Native.PAUSE, 0); }
            @Override public void onSkipToNext() { Native.command(Native.NEXT, 0); }
            @Override public void onSkipToPrevious() { Native.command(Native.BACK, 0); }
            @Override public void onStop() { Native.command(Native.STOP, 0); }
            @Override public void onSeekTo(long pos) { Native.command(Native.SEEK, pos); }
            // Some cars send fast forward and rewind from the wheel's
            // skip buttons. The app has no seeking by steps, so they skip.
            @Override public void onFastForward() { Native.command(Native.NEXT, 0); }
            @Override public void onRewind() { Native.command(Native.BACK, 0); }
            // Picked in the car's browse list.
            @Override public void onPlayFromMediaId(String id, Bundle extras) {
                if (Native.ready() && id != null) {
                    Native.playMediaId(id);
                }
            }
            // "Play Nirvana on PatinaPlayer". Nothing said shuffles it all.
            @Override public void onPlayFromSearch(String query, Bundle extras) {
                if (Native.ready()) {
                    Native.playMediaId("search:" + (query == null ? "" : query));
                }
            }
            // Picked in the car's queue screen.
            @Override public void onSkipToQueueItem(long id) {
                Native.command(Native.QUEUE_ITEM, id);
            }
            // The car's heart and shuffle buttons.
            @Override public void onCustomAction(String action, Bundle extras) {
                if (ACT_LOVE.equals(action)) {
                    Native.command(Native.LOVE, 0);
                } else if (ACT_SHUFFLE.equals(action)) {
                    Native.command(Native.SHUFFLE, 0);
                }
            }
        });
        Bundle extras = new Bundle();
        extras.putBoolean(RESERVE_NEXT, true);
        extras.putBoolean(RESERVE_PREV, true);
        session.setExtras(extras);
        session.setQueueTitle("Queue");
        if (!queue.isEmpty()) {
            session.setQueue(queue);
        }
        session.setActive(true);
        // Android Auto and other media browsers reach the session through this.
        setSessionToken(session.getSessionToken());
        registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));

        AudioAttributes attrs = new AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attrs)
            // Let Android lower the volume for a notification sound itself.
            .setWillPauseWhenDucked(false)
            .setOnAudioFocusChangeListener(this::onFocus)
            .build();
    }

    private void onFocus(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_LOSS:
                // Another player took over for good.
                focusHeld = false;
                resumeOnGain = false;
                Native.command(Native.PAUSE, 0);
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                // A call, a navigation prompt: pause, and come back after.
                resumeOnGain = state == Native.PLAYING;
                Native.command(Native.PAUSE, 0);
                break;
            case AudioManager.AUDIOFOCUS_GAIN:
                if (resumeOnGain) {
                    Native.command(Native.PLAY, 0);
                }
                resumeOnGain = false;
                break;
            default:
                break;
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        started = true;
        starting = false;
        // Android wants this within seconds of the start, whatever has
        // happened since: paused, or stopped again already.
        foreground(notification());
        if (intent != null && ACTION.equals(intent.getAction())) {
            Native.command(intent.getIntExtra("cmd", Native.TOGGLE), 0);
        }
        refresh();
        return START_NOT_STICKY;
    }

    private void refresh() {
        if (focusHeld && (state == Native.STOPPED || !here)) {
            resumeOnGain = false;
            audio.abandonAudioFocusRequest(focus);
            focusHeld = false;
        }
        if (artPath == null || !artPath.equals(shownArt)) {
            shownArt = artPath;
            art = artPath == null || artPath.isEmpty() ? null : BitmapFactory.decodeFile(artPath);
        }
        MediaMetadata.Builder meta = new MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, duration);
        if (art != null) {
            meta.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art);
        }
        session.setMetadata(meta.build());
        int ps = state == Native.PLAYING ? PlaybackState.STATE_PLAYING
            : state == Native.PAUSED ? PlaybackState.STATE_PAUSED
            : PlaybackState.STATE_STOPPED;
        PlaybackState.Builder pb = new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT
                | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_STOP
                | PlaybackState.ACTION_PLAY_FROM_MEDIA_ID
                | PlaybackState.ACTION_PLAY_FROM_SEARCH
                | PlaybackState.ACTION_SKIP_TO_QUEUE_ITEM
                | (duration > 0 ? PlaybackState.ACTION_SEEK_TO : 0))
            .setState(ps, position, state == Native.PLAYING ? 1f : 0f, positionAt);
        if (queueActive >= 0) {
            pb.setActiveQueueItemId(queueActive);
        }
        // The car shows these beside the transport: heart first, then
        // shuffle, each drawn as it is now.
        if (loved > 0) {
            pb.addCustomAction(new PlaybackState.CustomAction.Builder(ACT_LOVE,
                loved == 2 ? "Unheart" : "Heart",
                loved == 2 ? R.drawable.ic_action_heart_on : R.drawable.ic_action_heart)
                .setExtras(iconExtras(loved == 2 ? ICON_HEART_FILLED : ICON_HEART_UNFILLED))
                .build());
        }
        if (state != Native.STOPPED) {
            pb.addCustomAction(new PlaybackState.CustomAction.Builder(ACT_SHUFFLE,
                shuffle ? "Shuffle on" : "Shuffle off",
                shuffle ? R.drawable.ic_action_shuffle_on : R.drawable.ic_action_shuffle)
                .setExtras(iconExtras(shuffle ? ICON_SHUFFLE_ON : ICON_SHUFFLE_OFF))
                .build());
        }
        session.setPlaybackState(pb.build());

        Notification n = notification();
        // What the other device plays has ended there. It may go on.
        boolean waits = state == Native.PAUSED || (linked && started && !rested);
        if (state == Native.PLAYING) {
            play(n);
        } else if (waits) {
            pause(n);
        } else {
            end();
        }
    }

    private void play(Notification n) {
        stopLingering();
        hold(true);
        // A car only binds the service. Start it too, so it keeps playing
        // when the car lets go; the car's command is what lets it start
        // from the background.
        if (!started) {
            started = start(this);
        }
        foreground(n);
        // Last: from Android 15 on, only an app in front or with a
        // foreground service gets it.
        if (here && !focusHeld) {
            focusHeld = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
    }

    private void pause(Notification n) {
        if (rested) {
            getSystemService(NotificationManager.class).notify(NOTE_ID, n);
            return;
        }
        if (!lingers) {
            lingers = true;
            later.postDelayed(rest, LINGER_MS);
        }
        // The other device takes a silent one for gone.
        if (!linked) {
            hold(false);
        } else if (!awake.isHeld()) {
            hold(true);
        }
        foreground(n);
    }

    private void stopLingering() {
        lingers = false;
        rested = false;
        later.removeCallbacks(rest);
    }

    /**
     * Paused for long: the notification stays, so it can be resumed from
     * there, but Android may stop the app if it needs the memory.
     */
    private void rest() {
        lingers = false;
        rested = true;
        hold(false);
        if (state == Native.PAUSED) {
            stopForeground(STOP_FOREGROUND_DETACH);
            getSystemService(NotificationManager.class).notify(NOTE_ID, notification());
        } else if (state == Native.STOPPED) {
            end();
        }
    }

    /** Into the foreground, if Android lets it: after a long pause it may not. */
    private void foreground(Notification n) {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTE_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(NOTE_ID, n);
            }
        } catch (RuntimeException e) {
            android.util.Log.w("PatinaPlayer", "can't keep playing in the back", e);
            getSystemService(NotificationManager.class).notify(NOTE_ID, n);
        }
    }

    /**
     * Keep the phone awake, or let it go, and its Wi-Fi with it while
     * another device has a part in the music. Each report while
     * it plays starts the time anew, so nothing that goes wrong here can
     * keep a phone awake all night.
     */
    private void hold(boolean on) {
        if (on) {
            awake.acquire(LINGER_MS);
        } else if (awake.isHeld()) {
            awake.release();
        }
        // Songs from here, or read well ahead, don't need it, and it takes
        // battery.
        if (wifi != null && on && linked) {
            wifi.acquire();
        } else if (wifi != null && wifi.isHeld()) {
            wifi.release();
        }
    }

    private PendingIntent action(int cmd) {
        Intent i = new Intent(this, PlaybackService.class).setAction(ACTION).putExtra("cmd", cmd);
        return PendingIntent.getService(this, cmd, i,
            PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification.Action button(int icon, String label, int cmd) {
        return new Notification.Action.Builder(
            Icon.createWithResource(this, icon), label, action(cmd)).build();
    }

    private Notification notification() {
        Intent open = new Intent(this, MainActivity.class)
            .setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_NEW_TASK);
        PendingIntent content = PendingIntent.getActivity(this, 0, open,
            PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        boolean playing = state == Native.PLAYING;
        Notification.Builder b = new Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_patina)
            .setContentTitle(title.isEmpty() ? "PatinaPlayer" : title)
            .setContentText(artist)
            .setSubText(album)
            .setLargeIcon(art)
            .setContentIntent(content)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOngoing(playing)
            .setShowWhen(false)
            .addAction(button(android.R.drawable.ic_media_previous, "Back", Native.BACK))
            .addAction(button(
                playing ? android.R.drawable.ic_media_pause : android.R.drawable.ic_media_play,
                playing ? "Pause" : "Play", Native.TOGGLE))
            .addAction(button(android.R.drawable.ic_media_next, "Next", Native.NEXT))
            .setStyle(new Notification.MediaStyle()
                .setMediaSession(session.getSessionToken())
                .setShowActionsInCompactView(0, 1, 2));
        return b.build();
    }

    @Override
    public void onDestroy() {
        running = null;
        stopLingering();
        hold(false);
        unregisterReceiver(noisy);
        if (focusHeld) {
            audio.abandonAudioFocusRequest(focus);
        }
        session.setActive(false);
        session.release();
        super.onDestroy();
    }

    // ----- Media browsing (Android Auto) -----

    private static Bundle iconExtras(int icon) {
        Bundle b = new Bundle();
        b.putInt(ICON_COMPAT, icon);
        return b;
    }

    @Override
    public BrowserRoot onGetRoot(String clientPackage, int clientUid, Bundle hints) {
        if (!mayBrowse(clientPackage, clientUid)) {
            return new BrowserRoot(EMPTY_ROOT, null);
        }
        Bundle extras = new Bundle();
        extras.putBoolean(STYLE_SUPPORTED, true);
        extras.putInt(STYLE_BROWSABLE, STYLE_LIST);
        extras.putInt(STYLE_PLAYABLE, STYLE_LIST);
        extras.putBoolean(SEARCH_SUPPORTED, false);
        // The tabs: five, or four with Home folded into Playlists when the
        // car says it has room for only four.
        int limit = hints == null ? 0 : hints.getInt(ROOT_LIMIT, 0);
        return new BrowserRoot(limit > 0 && limit < 5 ? "root4" : ROOT, extras);
    }

    @Override
    public void onLoadChildren(String parentId, Result<List<MediaBrowser.MediaItem>> result) {
        // A client can ask for any id once it's connected, not only the
        // root it was given, so who's asking is checked here too.
        MediaSessionManager.RemoteUserInfo who = getCurrentBrowserInfo();
        if (EMPTY_ROOT.equals(parentId)
                || (who != null && !mayBrowse(who.getPackageName(), who.getUid()))) {
            result.sendResult(new ArrayList<>());
            return;
        }
        if (!Native.ready()) {
            // The player couldn't be started without the window (see
            // onCreate): there's nothing to browse.
            List<MediaBrowser.MediaItem> none = new ArrayList<>();
            if (parentId != null && parentId.startsWith(ROOT)) {
                none.add(new MediaBrowser.MediaItem(new MediaDescription.Builder()
                    .setMediaId("closed")
                    .setTitle("Open PatinaPlayer on the phone")
                    .setSubtitle("Its library shows here once it's running")
                    .build(), 0));
            }
            result.sendResult(none);
            return;
        }
        // The library is read off the main thread; a big smart playlist
        // takes a moment.
        result.detach();
        new Thread(() -> {
            List<MediaBrowser.MediaItem> items = new ArrayList<>();
            String[] raw = null;
            try {
                raw = Native.browse(parentId);
            } catch (Throwable t) {
                raw = null;
            }
            if (raw != null) {
                for (int i = 0; i + 5 < raw.length; i += 6) {
                    MediaDescription.Builder d = new MediaDescription.Builder()
                        .setMediaId(raw[i])
                        .setTitle(raw[i + 1]);
                    if (raw[i + 2] != null && !raw[i + 2].isEmpty()) {
                        d.setSubtitle(raw[i + 2]);
                    }
                    String f = raw[i + 3] == null ? "" : raw[i + 3];
                    Bundle extras = new Bundle();
                    if (f.contains("g")) {
                        extras.putInt(STYLE_BROWSABLE, STYLE_GRID);
                        extras.putInt(STYLE_PLAYABLE, STYLE_LIST);
                    }
                    if (raw[i + 4] != null && !raw[i + 4].isEmpty()) {
                        extras.putString(STYLE_GROUP, raw[i + 4]);
                    }
                    if (!extras.isEmpty()) {
                        d.setExtras(extras);
                    }
                    // Its picture: an album's cover through ArtProvider, or
                    // one of the app's icons. The car takes only URIs.
                    String art = raw[i + 5] == null ? "" : raw[i + 5];
                    if (art.startsWith("art:")) {
                        d.setIconUri(ArtProvider.uriFor(art.substring(4)));
                    } else if (art.startsWith("icon:")) {
                        d.setIconUri(new android.net.Uri.Builder()
                            .scheme("android.resource")
                            .authority(getPackageName())
                            .appendPath("drawable")
                            .appendPath(art.substring(5))
                            .build());
                    }
                    int flags = 0;
                    if (f.contains("b")) {
                        flags |= MediaBrowser.MediaItem.FLAG_BROWSABLE;
                    }
                    if (f.contains("p")) {
                        flags |= MediaBrowser.MediaItem.FLAG_PLAYABLE;
                    }
                    items.add(new MediaBrowser.MediaItem(d.build(), flags));
                }
            }
            result.sendResult(items);
        }, "patina-car-browse").start();
    }
}
