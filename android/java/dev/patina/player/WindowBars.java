package dev.patina.player;

import android.app.Activity;
import android.graphics.Insets;
import android.os.Build;
import android.view.View;
import android.view.WindowInsets;

/**
 * The sizes of what Android draws over the app's window, for the Rust side
 * to keep buttons out from under it: the status and navigation bars, the
 * camera's cutout, and the bar with the close and maximize buttons that a
 * window has in desktop or windowed mode.
 *
 * Slint measures these too, but it asks for the bars of the whole screen,
 * and a window's own bar isn't one of those. It also puts its own insets
 * listener on the window's top view. A view holds only one, so a listener
 * from here would be thrown out without a word. This reads the window's
 * insets after every layout instead, since Android always lays the window
 * out again when they change.
 */
final class WindowBars {
    interface Report {
        void bars(int left, int top, int right, int bottom);
    }

    private final View decor;
    private final Report report;
    private int left = -1;
    private int top = -1;
    private int right = -1;
    private int bottom = -1;

    private WindowBars(View decor, Report report) {
        this.decor = decor;
        this.report = report;
    }

    /** Reports the bars now if they're known, and each time they change. */
    static void watch(Activity activity, Report report) {
        WindowBars bars = new WindowBars(activity.getWindow().getDecorView(), report);
        bars.decor.getViewTreeObserver().addOnGlobalLayoutListener(bars::read);
        bars.read();
    }

    private void read() {
        // None until the window is on the screen.
        WindowInsets insets = decor.getRootWindowInsets();
        if (insets == null) {
            return;
        }
        if (Build.VERSION.SDK_INT >= 30) {
            // systemBars() has the window's own bar in it, captionBar().
            Insets i = insets.getInsets(
                WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            send(i.left, i.top, i.right, i.bottom);
        } else {
            send(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
        }
    }

    private void send(int l, int t, int r, int b) {
        // Layouts happen for many reasons, and most leave the bars alone.
        if (l == left && t == top && r == right && b == bottom) {
            return;
        }
        left = l;
        top = t;
        right = r;
        bottom = b;
        report.bars(l, t, r, b);
    }
}
