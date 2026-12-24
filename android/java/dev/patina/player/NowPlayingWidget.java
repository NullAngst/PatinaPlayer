package dev.patina.player;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Shader;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.util.SizeF;
import android.util.TypedValue;
import android.view.View;
import android.widget.RemoteViews;

import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;

/**
 * The home screen widget: the cover, what's playing, back, play or pause,
 * and next, and how far the song is. It follows what PlaybackService is
 * told, so it always shows the same as the notification.
 *
 * It's laid out for the size it's been made: the Mini Player's strip, its
 * column when it's taller than wide, with the next songs when it's taller
 * still, and less of both as it gets small. See WidgetFit.
 *
 * The buttons come back here as broadcasts. With the app running they go
 * to the player; with it closed (the phone restarted, Android stopped it)
 * there's no player to tell, so they open the app instead. A tap on the
 * cover or the title opens the app either way.
 *
 * Its colors are the app's theme, sent by the app whenever the theme
 * changes and kept in the app's preferences, so it stays in the theme
 * after a restart. Until the app has sent any, it's in Runout's.
 */
public class NowPlayingWidget extends AppWidgetProvider {
    private static final String ACTION = "dev.patina.player.WIDGET";
    // What it last showed, for a widget added while something plays.
    private static String title = "", artist = "", artPath = "";
    private static int state = Native.STOPPED;
    // Where the song is, 0 to 1.
    private static float at;
    // The next songs: what each is called, by whom, and its place in the
    // queue.
    private static final int[] NEXT = {
        R.id.widget_next_1, R.id.widget_next_2, R.id.widget_next_3, R.id.widget_next_4,
    };
    private static String[] nextTitles = {}, nextArtists = {};
    private static long[] nextIds = {};
    private static String shownArt;
    private static Bitmap art;

    // The theme's colors: surface, border, text, muted, accent.
    private static final int SURFACE = 0, BORDER = 1, TEXT = 2, MUTED = 3, ACCENT = 4;
    private static final int[] RUNOUT = {
        0xFF132220, 0xFF2A3D39, 0xFFE6ECE9, 0xFF8FA39D, 0xFF5FB8A5,
    };
    private static final String PREFS = "widget";
    private static int[] colors;

    /** From the app, when its theme changes. Keeps them and redraws. */
    static void setColors(Context ctx, int[] c) {
        if (c == null || c.length != RUNOUT.length || Arrays.equals(c, colors)) {
            return;
        }
        colors = c;
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < c.length; i++) {
            if (i > 0) {
                b.append(',');
            }
            b.append(c[i]);
        }
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putString("colors", b.toString()).apply();
        push(ctx);
    }

    /** The colors to draw with: the last the app sent, or Runout's. */
    private static int[] colors(Context ctx) {
        if (colors != null) {
            return colors;
        }
        String saved = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString("colors", null);
        if (saved != null) {
            String[] parts = saved.split(",");
            // 4.5 and before kept one more.
            if (parts.length >= RUNOUT.length) {
                try {
                    int[] c = new int[RUNOUT.length];
                    for (int i = 0; i < c.length; i++) {
                        c[i] = Integer.parseInt(parts[i]);
                    }
                    colors = c;
                    return c;
                } catch (NumberFormatException e) {
                    // Fall through to Runout's.
                }
            }
        }
        return RUNOUT;
    }

    /** A color without its alpha, for tinting. */
    private static int opaque(int c) {
        return c | 0xFF000000;
    }

    /**
     * From PlaybackService.update, on the main thread. While something plays
     * that's every five seconds, for where the song is.
     */
    static void show(Context ctx, String t, String ar, String artFile, int st,
                     long durMs, long posMs) {
        float now = durMs > 0 ? Math.max(0f, Math.min(1f, (float) posMs / durMs)) : 0f;
        boolean moved = now != at;
        at = now;
        boolean changed = st != state || !eq(t, title) || !eq(ar, artist) || !eq(artFile, artPath);
        title = t == null ? "" : t;
        artist = ar == null ? "" : ar;
        artPath = artFile == null ? "" : artFile;
        state = st;
        if (changed) {
            push(ctx);
        } else if (moved) {
            pushProgress(ctx);
        }
    }

    /**
     * From Native.onQueue, on the main thread: the queue in the order it
     * plays, as title, artist and cover for each, and the one playing.
     */
    static void queue(Context ctx, long[] ids, String[] texts, long current) {
        int from = 0;
        while (from < ids.length && ids[from] != current) {
            from++;
        }
        from++;
        int n = Math.min(NEXT.length, Math.min(ids.length, texts.length / 3) - from);
        n = Math.max(0, n);
        String[] titles = new String[n], artists = new String[n];
        long[] next = new long[n];
        for (int i = 0; i < n; i++) {
            next[i] = ids[from + i];
            titles[i] = orEmpty(texts[(from + i) * 3]);
            artists[i] = orEmpty(texts[(from + i) * 3 + 1]);
        }
        if (Arrays.equals(next, nextIds) && Arrays.equals(titles, nextTitles)
                && Arrays.equals(artists, nextArtists)) {
            return;
        }
        nextIds = next;
        nextTitles = titles;
        nextArtists = artists;
        push(ctx);
    }

    private static String orEmpty(String s) {
        return s == null ? "" : s;
    }

    private static boolean eq(String a, String b) {
        return a == null ? b == null || b.isEmpty() : a.equals(b);
    }

    /** The widgets on the home screen: there can be a few. */
    private static int[] ids(Context ctx, AppWidgetManager m) {
        int[] ids = m.getAppWidgetIds(new ComponentName(ctx, NowPlayingWidget.class));
        return ids == null ? new int[0] : ids;
    }

    /** Whether Android picks the layout, by how big it draws the widget. */
    private static boolean picks() {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.S;
    }

    private static void push(Context ctx) {
        AppWidgetManager m = AppWidgetManager.getInstance(ctx);
        update(ctx, m, ids(ctx, m));
    }

    private static void update(Context ctx, AppWidgetManager m, int[] ids) {
        if (ids.length == 0) {
            return;
        }
        Bitmap line = line(colors(ctx));
        if (picks()) {
            Map<SizeF, RemoteViews> by = new HashMap<>();
            for (WidgetFit f : WidgetFit.ALL) {
                by.put(new SizeF(f.width, f.height), views(ctx, f, line));
            }
            m.updateAppWidget(ids, new RemoteViews(by));
            return;
        }
        for (int id : ids) {
            m.updateAppWidget(id, views(ctx, fit(ctx, m, id), line));
        }
    }

    /**
     * Only how far the song is. Not with the screen off: the next one after
     * it's back on has it right again.
     */
    private static void pushProgress(Context ctx) {
        PowerManager power = (PowerManager) ctx.getSystemService(Context.POWER_SERVICE);
        if (power != null && !power.isInteractive()) {
            return;
        }
        if (picks()) {
            // One with a layout for each size can't be changed in part. The
            // cover is in shared memory, so it isn't copied again for it.
            push(ctx);
            return;
        }
        AppWidgetManager m = AppWidgetManager.getInstance(ctx);
        for (int id : ids(ctx, m)) {
            RemoteViews v = new RemoteViews(ctx.getPackageName(),
                fit(ctx, m, id).layout(hasNext()));
            v.setImageViewBitmap(R.id.widget_progress, line(colors(ctx)));
            m.partiallyUpdateAppWidget(id, v);
        }
    }

    /** Before Android 12: the layout for the size the launcher says it is. */
    private static WidgetFit fit(Context ctx, AppWidgetManager m, int id) {
        Bundle o = m.getAppWidgetOptions(id);
        // Held upright it's the narrowest and tallest the launcher makes it.
        boolean wide = ctx.getResources().getConfiguration().orientation
            == Configuration.ORIENTATION_LANDSCAPE;
        int w = o.getInt(wide ? AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH
            : AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH);
        int h = o.getInt(wide ? AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT
            : AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT);
        // A launcher that doesn't say: the size it comes in.
        return w == 0 || h == 0 ? WidgetFit.best(250, 110) : WidgetFit.best(w, h);
    }

    @Override
    public void onUpdate(Context ctx, AppWidgetManager m, int[] ids) {
        update(ctx, m, ids);
    }

    /** It was made bigger or smaller. From Android 12 it has them all. */
    @Override
    public void onAppWidgetOptionsChanged(Context ctx, AppWidgetManager m, int id, Bundle o) {
        if (!picks()) {
            update(ctx, m, new int[] {id});
        }
    }

    @Override
    public void onReceive(Context ctx, Intent i) {
        if (ACTION.equals(i.getAction())) {
            int cmd = i.getIntExtra("cmd", Native.TOGGLE);
            if (Native.ready()) {
                Native.command(cmd, i.getLongExtra("arg", 0));
            } else {
                open(ctx);
            }
            return;
        }
        super.onReceive(ctx, i);
    }

    private static void open(Context ctx) {
        Intent o = new Intent(ctx, MainActivity.class)
            .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        ctx.startActivity(o);
    }

    private static RemoteViews views(Context ctx, WidgetFit fit, Bitmap line) {
        RemoteViews v = new RemoteViews(ctx.getPackageName(), fit.layout(hasNext()));
        // Said both ways: the launcher keeps a view and fills it again when
        // two sizes have the same layout.
        for (int id : WidgetFit.OPTIONAL) {
            v.setViewVisibility(id, fit.has(id) ? View.VISIBLE : View.GONE);
        }
        int[] c = colors(ctx);
        // The ground and its edge are white shapes tinted to the theme: a
        // widget can't recolor a view's background before Android 12, but
        // it can tint an image on every version. A touch see-through, like
        // the launcher's own widgets.
        v.setInt(R.id.widget_bg, "setColorFilter", opaque(c[SURFACE]));
        v.setInt(R.id.widget_bg, "setImageAlpha", 0xF2);
        v.setInt(R.id.widget_edge, "setColorFilter", opaque(c[BORDER]));
        v.setTextColor(R.id.widget_title, c[TEXT]);
        v.setTextColor(R.id.widget_artist, c[MUTED]);
        v.setInt(R.id.widget_prev, "setColorFilter", opaque(c[TEXT]));
        v.setInt(R.id.widget_next, "setColorFilter", opaque(c[TEXT]));
        v.setInt(R.id.widget_play, "setColorFilter", opaque(c[ACCENT]));
        int unit = fit.isTight() ? TypedValue.COMPLEX_UNIT_DIP : TypedValue.COMPLEX_UNIT_SP;
        v.setTextViewTextSize(R.id.widget_title, unit, fit.title());
        v.setTextViewTextSize(R.id.widget_artist, unit, fit.artist());
        // Said each time, also when it's the same: it has the text laid out
        // again. Otherwise a name stays cut to the width it had, when the
        // widget is made wider and the layout is the same one.
        v.setInt(R.id.widget_title, "setMaxLines", fit.lines());
        v.setInt(R.id.widget_artist, "setMaxLines", fit.lines());
        if (fit.hasNext() && hasNext()) {
            fillNext(ctx, v, c);
        }
        boolean has = state != Native.STOPPED && !title.isEmpty();
        v.setTextViewText(R.id.widget_title, has ? title : "PatinaPlayer");
        v.setTextViewText(R.id.widget_artist, has ? artist : "Nothing playing");
        if (!artPath.equals(shownArt == null ? "" : shownArt)) {
            shownArt = artPath;
            art = artPath.isEmpty() ? null : small(artPath);
        }
        if (has && art != null) {
            v.setImageViewBitmap(R.id.widget_art, art);
        } else {
            v.setImageViewResource(R.id.widget_art, R.mipmap.ic_launcher);
        }
        v.setImageViewBitmap(R.id.widget_progress, line);
        v.setImageViewResource(R.id.widget_play, state == Native.PLAYING
            ? R.drawable.ic_widget_pause : R.drawable.ic_widget_play);
        v.setContentDescription(R.id.widget_play, state == Native.PLAYING ? "Pause" : "Play");
        makeTaps(ctx);
        v.setOnClickPendingIntent(R.id.widget_prev, tapBack);
        v.setOnClickPendingIntent(R.id.widget_play, tapPlay);
        v.setOnClickPendingIntent(R.id.widget_next, tapForward);
        v.setOnClickPendingIntent(R.id.widget_art, tapOpen);
        v.setOnClickPendingIntent(R.id.widget_text, tapOpen);
        return v;
    }

    private static boolean hasNext() {
        return state != Native.STOPPED && nextIds.length > 0;
    }

    /** The next songs: the title, and the artist after it. */
    private static void fillNext(Context ctx, RemoteViews v, int[] c) {
        v.setTextColor(R.id.widget_next_label, c[MUTED]);
        for (int i = 0; i < NEXT.length; i++) {
            boolean is = i < nextIds.length;
            // An empty one keeps its place, so the others keep their size.
            v.setViewVisibility(NEXT[i], is ? View.VISIBLE : View.INVISIBLE);
            if (!is) {
                continue;
            }
            SpannableStringBuilder t = new SpannableStringBuilder(nextTitles[i]);
            if (!nextArtists[i].isEmpty()) {
                int end = t.length();
                t.append("  ").append(nextArtists[i]);
                t.setSpan(new ForegroundColorSpan(c[MUTED]), end, t.length(),
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
            v.setTextColor(NEXT[i], c[TEXT]);
            v.setTextViewText(NEXT[i], t);
            v.setOnClickPendingIntent(NEXT[i], tapNext(ctx, i));
        }
    }

    // What a tap does. The same every time, so Android is asked once.
    private static PendingIntent tapBack, tapPlay, tapForward, tapOpen;

    private static void makeTaps(Context ctx) {
        if (tapOpen != null) {
            return;
        }
        tapBack = button(ctx, Native.BACK);
        tapPlay = button(ctx, Native.TOGGLE);
        tapForward = button(ctx, Native.NEXT);
        Intent o = new Intent(ctx, MainActivity.class)
            .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        tapOpen = PendingIntent.getActivity(ctx, 100, o,
            PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** Playing one of the next songs, by its place in the queue. */
    private static PendingIntent tapNext(Context ctx, int row) {
        Intent i = new Intent(ctx, NowPlayingWidget.class).setAction(ACTION)
            .putExtra("cmd", Native.QUEUE_ITEM).putExtra("arg", nextIds[row]);
        // One for each row, away from the buttons' numbers.
        return PendingIntent.getBroadcast(ctx, 200 + row, i,
            PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static PendingIntent button(Context ctx, int cmd) {
        Intent i = new Intent(ctx, NowPlayingWidget.class).setAction(ACTION).putExtra("cmd", cmd);
        return PendingIntent.getBroadcast(ctx, cmd, i,
            PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** How far the song is, as a line in the theme's colors. */
    private static Bitmap line(int[] c) {
        int w = 640, h = 8;
        Bitmap b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        Canvas on = new Canvas(b);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setColor(opaque(c[BORDER]));
        on.drawRoundRect(new RectF(0, 0, w, h), h / 2f, h / 2f, p);
        if (at > 0) {
            p.setColor(opaque(c[ACCENT]));
            on.drawRoundRect(new RectF(0, 0, Math.max(h, w * at), h), h / 2f, h / 2f, p);
        }
        return b;
    }

    /** A cover with its corners rounded, as the app draws them. */
    private static Bitmap rounded(Bitmap from) {
        Bitmap b = Bitmap.createBitmap(from.getWidth(), from.getHeight(), Bitmap.Config.ARGB_8888);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setShader(new BitmapShader(from, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP));
        float r = Math.min(b.getWidth(), b.getHeight()) * 0.06f;
        new Canvas(b).drawRoundRect(new RectF(0, 0, b.getWidth(), b.getHeight()), r, r, p);
        return b;
    }

    // The cover's longest side, in pixels: sharp in a widget as wide as the
    // screen, and well under what Android lets a widget hold.
    private static final int COVER = 720;

    /**
     * The cover, scaled down: a widget's views cross to the launcher in one
     * parcel, and a full-size cover would be too big for it.
     */
    private static Bitmap small(String path) {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(path, o);
        int side = Math.max(o.outWidth, o.outHeight);
        int sample = 1;
        while (side / (sample * 2) >= COVER) {
            sample *= 2;
        }
        o = new BitmapFactory.Options();
        o.inSampleSize = sample;
        Bitmap b = BitmapFactory.decodeFile(path, o);
        if (b == null) {
            return null;
        }
        side = Math.max(b.getWidth(), b.getHeight());
        if (side > COVER) {
            b = Bitmap.createScaledBitmap(b, Math.max(1, b.getWidth() * COVER / side),
                Math.max(1, b.getHeight() * COVER / side), true);
        }
        b = rounded(b);
        // Handed over as it is, not copied, each time the widget changes.
        return picks() ? b.asShared() : b;
    }
}
