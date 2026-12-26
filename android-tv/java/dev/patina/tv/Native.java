package dev.patina.tv;

import java.lang.ref.WeakReference;

/** Both directions between Java and Rust (crates/patina-tv/src/android). */
final class Native {
    // Must match java.rs.
    static final int TOGGLE = 1;
    static final int NEXT = 2;
    static final int PREVIOUS = 3;
    static final int PLAY = 4;
    static final int PAUSE = 5;

    static WeakReference<TvActivity> activity = new WeakReference<>(null);

    private Native() {}

    // ----- To Rust -----

    /** Before the screen starts. The name is what the TV's settings call it. */
    static native void hello(String name);

    static native void press(int button);

    // ----- From Rust, on its own thread -----

    static void show(String title, String artist, String album, boolean playing, long length) {
        onMain(a -> TvService.show(a, title, artist, album, playing, length));
    }

    static void nothing() {
        onMain(TvService::over);
    }

    static void leave(boolean playing) {
        onMain(a -> {
            if (playing) {
                a.moveTaskToBack(true);
            } else {
                a.finish();
            }
        });
    }

    private interface Job {
        void run(TvActivity a);
    }

    private static void onMain(Job job) {
        TvActivity a = activity.get();
        if (a != null) {
            a.runOnUiThread(() -> job.run(a));
        }
    }
}
