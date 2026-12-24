package dev.patina.player;

import android.app.Activity;
import android.appwidget.*;
import android.content.ComponentName;
import android.graphics.*;
import android.os.*;
import android.util.Log;
import android.util.SizeF;
import android.widget.FrameLayout;
import java.io.*;
import java.util.*;

public class Shots extends Activity {
    static final int[][] SIZES = {
        // the shapes that were reported, one after the other
        {411, 190}, {240, 190}, {411, 500}, {302, 557}, {240, 190},
        {155, 90}, {155, 120}, {155, 190}, {155, 290}, {155, 395}, {155, 500},
        {200, 90}, {200, 150}, {200, 215}, {206, 86},
        {240, 90}, {240, 130}, {240, 160}, {240, 230}, {240, 290}, {240, 340}, {240, 395}, {240, 500},
        {280, 110}, {280, 145}, {280, 190}, {280, 240},
        {326, 60}, {326, 90}, {326, 190}, {326, 240}, {326, 290}, {326, 395}, {326, 500},
        {411, 60}, {411, 90}, {411, 120}, {411, 240}, {411, 290}, {411, 340}, {411, 395}, {411, 600}, {326, 440}, {326, 557}, {200, 395}, {302, 395}, {155, 60}, {411, 48},
        {110, 40}, {130, 84}, {206, 40}, {300, 40}, {240, 60},
        {276, 108}, {200, 154}, {130, 160}, {196, 215}, {212, 340}, {411, 440},
    };
    final Handler h = new Handler(Looper.getMainLooper());
    AppWidgetHost host; AppWidgetHostView hv; FrameLayout root; float d; int i = 0; String set; File out;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        d = getResources().getDisplayMetrics().density;
        set = getIntent().getStringExtra("set"); if (set == null) set = "a";
        out = new File(getFilesDir(), set); out.mkdirs();
        root = new FrameLayout(this); root.setBackgroundColor(0xFF5B3A56); setContentView(root);
        File art = new File(getFilesDir(), "cover.jpg");
        try (InputStream in = getAssets().open("cover.jpg"); OutputStream o = new FileOutputStream(art)) {
            byte[] buf = new byte[65536]; int n; while ((n = in.read(buf)) > 0) o.write(buf, 0, n);
        } catch (IOException e) { throw new RuntimeException(e); }
        host = new AppWidgetHost(this, 10 + Math.abs(set.hashCode() % 1000)); 
        for (int old : host.getAppWidgetIds()) host.deleteAppWidgetId(old);
        AppWidgetManager m = AppWidgetManager.getInstance(this);
        int id = host.allocateAppWidgetId();
        boolean ok = m.bindAppWidgetIdIfAllowed(id, new ComponentName(this, NowPlayingWidget.class));
        Log.i("Shots", "bound " + ok + " density " + d);
        if (!ok) { finish(); return; }
        host.startListening();
        hv = host.createView(getApplicationContext(), id, m.getAppWidgetInfo(id));
        if (Build.VERSION.SDK_INT >= 31) hv.setPadding(0, 0, 0, 0);
        root.addView(hv, new FrameLayout.LayoutParams(px(411), px(190)));
        boolean lng = set.startsWith("long");
        NowPlayingWidget.setColors(this, new int[] {0xFF050505, 0xFF222222, 0xFFF2F2F2, 0xFF8A8A8A, 0xFF6AA5FF});
        NowPlayingWidget.show(this, lng ? "Paint Never Dried, and Other Things Nobody Said" : "Victory",
            lng ? "The Halden Pike Orchestra and Friends" : "Two Steps from Halden", art.getPath(), Native.PLAYING, 240000, 60000);
        int n = set.startsWith("few") ? 3 : set.startsWith("none") ? 1 : 12;
        String[] names = {"Low Tide Radio", "Tin Kettle", "Fog Signal", "Mara Quill", "Paint Never Dried, and Other Things", "Halden Pike", "Slow Ferry", "Tin Kettle", "Brick by Brick", "The Kilns", "Slate", "Oxbow"};
        long[] ids = new long[n + 1]; String[] texts = new String[(n + 1) * 3];
        for (int k = 0; k <= n; k++) { ids[k] = 100 + k; texts[k*3] = names[(k*2) % 12]; texts[k*3+1] = names[(k*2+1) % 12]; texts[k*3+2] = ""; }
        NowPlayingWidget.queue(this, ids, texts, n == 1 ? 101 : 101);
        android.view.View pv = getLayoutInflater().inflate(R.layout.widget_strip, root, false);
        pv.measure(android.view.View.MeasureSpec.makeMeasureSpec(px(330), android.view.View.MeasureSpec.EXACTLY), android.view.View.MeasureSpec.makeMeasureSpec(px(190), android.view.View.MeasureSpec.EXACTLY)); pv.layout(0, 0, px(330), px(190));
        Bitmap pb = Bitmap.createBitmap(px(330), px(190), Bitmap.Config.ARGB_8888); pv.draw(new Canvas(pb));
        try (OutputStream o = new FileOutputStream(new File(out, "99_preview.png"))) { pb.compress(Bitmap.CompressFormat.PNG, 100, o); } catch (IOException e) {}
        h.postDelayed(this::size, 2500);
    }
    int px(int dp) { return Math.round(dp * d); }
    void size() {
        if (i >= SIZES.length) { Log.i("Shots", "done " + set); finish(); return; }
        int[] s = SIZES[i];
        hv.setLayoutParams(new FrameLayout.LayoutParams(px(s[0]), px(s[1])));
        if (Build.VERSION.SDK_INT >= 31) hv.updateAppWidgetSize(new Bundle(), Collections.singletonList(new SizeF(s[0], s[1])));
        else hv.updateAppWidgetSize(null, s[0], s[1], s[0], s[1]);
        h.postDelayed(this::shoot, 700);
    }
    void shoot() {
        // As it does every five seconds while playing.
        if (i % 4 == 1) NowPlayingWidget.show(this, set.startsWith("long") ? "Paint Never Dried, and Other Things Nobody Said" : "Victory",
            set.startsWith("long") ? "The Halden Pike Orchestra and Friends" : "Two Steps from Halden", new File(getFilesDir(), "cover.jpg").getPath(), Native.PLAYING, 240000, 60000 + i * 2000L);
        h.postDelayed(() -> {
            int[] s = SIZES[i];
            Bitmap b = Bitmap.createBitmap(hv.getWidth(), hv.getHeight(), Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b); c.drawColor(0xFF5B3A56); hv.draw(c);
            try (OutputStream o = new FileOutputStream(new File(out, String.format(Locale.ROOT, "%02d_%dx%d.png", i, s[0], s[1])))) {
                b.compress(Bitmap.CompressFormat.PNG, 100, o);
            } catch (IOException e) { Log.e("Shots", "save", e); }
            Log.i("Shots", s[0] + "x" + s[1]);
            if (i == 3) for (int v : new int[] {R.id.widget_prev, R.id.widget_play, R.id.widget_next, R.id.widget_next_1, R.id.widget_next_2}) { android.view.View w = hv.findViewById(v); Log.i("Shots", "tap " + (w != null && w.performClick())); }
            i++; size();
        }, 350);
    }
}
