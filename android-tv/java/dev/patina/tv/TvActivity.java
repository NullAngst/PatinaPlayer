package dev.patina.tv;

import android.app.NativeActivity;
import android.content.Context;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;

/**
 * The one screen. NativeActivity runs the Rust library's android_main,
 * which draws it and reads the remote.
 */
public class TvActivity extends NativeActivity {
    static {
        // NativeActivity loads it too, but hello comes before that.
        System.loadLibrary("patina_tv");
    }

    private WifiManager.MulticastLock multicast;

    @Override
    protected void onCreate(Bundle state) {
        Native.activity = new java.lang.ref.WeakReference<>(this);
        String name = Settings.Global.getString(getContentResolver(), Settings.Global.DEVICE_NAME);
        Native.hello(name == null || name.trim().isEmpty() ? Build.MODEL : name);
        super.onCreate(state);
        // Without it, many boxes on Wi-Fi don't hear the app looking for
        // something to play on.
        WifiManager wifi = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
        if (wifi != null) {
            multicast = wifi.createMulticastLock("patinaplayer-tv");
            multicast.setReferenceCounted(false);
            multicast.acquire();
        }
    }

    @Override
    protected void onDestroy() {
        if (multicast != null) {
            multicast.release();
        }
        TvService.nothing(this);
        super.onDestroy();
    }
}
