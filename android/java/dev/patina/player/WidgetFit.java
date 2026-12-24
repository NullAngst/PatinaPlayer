package dev.patina.player;

/**
 * Which of the widget's layouts goes with which size.
 *
 * Each entry is a size and the layout for it and up. The one that counts is
 * the nearest of those that fit: Android's own rule, for the versions that
 * pick by themselves (12 and up), and {@link #best} does the same for the
 * ones before. Android takes 16 at most.
 *
 * The layouts scale themselves in between, so a size here only says where
 * another one starts to look better. Each has to fit at its own size.
 */
final class WidgetFit {
    /** In dp. */
    final int width, height;
    final int layout;
    /** What of the layout there's no room for at this size. */
    private final int[] without;

    private WidgetFit(int width, int height, int layout, int... without) {
        this.width = width;
        this.height = height;
        this.layout = layout;
        this.without = without;
    }

    /** What a size can leave out. The layouts have everything else always. */
    static final int[] OPTIONAL = {
        R.id.widget_art, R.id.widget_text, R.id.widget_prev, R.id.widget_progress,
    };

    static final WidgetFit[] ALL = {
        // One row.
        new WidgetFit(110, 40, R.layout.widget_row, R.id.widget_text, R.id.widget_prev),
        new WidgetFit(206, 40, R.layout.widget_row, R.id.widget_art),
        new WidgetFit(300, 40, R.layout.widget_row),
        // Narrow.
        new WidgetFit(130, 84, R.layout.widget_words),
        new WidgetFit(130, 160, R.layout.widget_tall),
        // Wider than tall.
        new WidgetFit(206, 86, R.layout.widget_strip, R.id.widget_progress),
        new WidgetFit(276, 108, R.layout.widget_strip),
        new WidgetFit(310, 190, R.layout.widget_strip),
        new WidgetFit(380, 200, R.layout.widget_strip),
        // About square.
        new WidgetFit(200, 140, R.layout.widget_card),
        // Taller than wide.
        new WidgetFit(196, 215, R.layout.widget_tall),
        new WidgetFit(300, 245, R.layout.widget_tall),
        new WidgetFit(380, 330, R.layout.widget_tall),
        new WidgetFit(220, 350, R.layout.widget_tall_big),
        new WidgetFit(300, 400, R.layout.widget_tall_big),
        new WidgetFit(380, 480, R.layout.widget_tall_big),
    };

    boolean has(int view) {
        for (int w : without) {
            if (w == view) {
                return false;
            }
        }
        return true;
    }

    /** The one for a size in dp. */
    static WidgetFit best(int w, int h) {
        WidgetFit best = ALL[0];
        long least = Long.MAX_VALUE;
        for (WidgetFit f : ALL) {
            long dw = w - f.width, dh = h - f.height;
            // A dp under still fits: launchers round.
            if (dw >= -1 && dh >= -1 && dw * dw + dh * dh < least) {
                least = dw * dw + dh * dh;
                best = f;
            }
        }
        return best;
    }
}
