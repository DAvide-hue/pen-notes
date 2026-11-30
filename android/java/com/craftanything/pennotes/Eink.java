package com.craftanything.pennotes;

import android.app.Activity;
import android.os.Build;
import android.util.Log;
import android.view.View;
import java.lang.reflect.Method;
import java.util.Locale;

/**
 * E-ink tablets (Boox, Tolino, Nook, Likebook, Xiaomi and other Rockchip readers): recognising
 * one, and asking its screen for one clean, full refresh that wipes the shadows earlier pictures
 * leave behind.
 *
 * Only calls that open-source reading apps already make in the open are used, as KOReader
 * (MIT licence, github.com/koreader/android-luajit-launcher, the device/epd folder) does: they are
 * looked up by name while the app runs, so a tablet without them simply skips the refresh. Nothing
 * here changes how the tablet refreshes its screen in general, or any of its settings.
 */
public final class Eink {
    private static final String TAG = "PenNotes";

    /** No refresh call found. */
    public static final int NONE = 0;
    /** Onyx Boox: View.refreshScreen(x, y, width, height, mode). */
    public static final int ONYX = 1;
    /** NTX boards (Tolino, Nook and others): View.postInvalidateDelayed(delay, x, y, w, h, mode). */
    public static final int NTX = 2;
    /** Rockchip readers (Xiaomi, Meebook, Hyread and others): the "eink" system service. */
    public static final int ROCKCHIP = 3;

    // The waveform values KOReader uses for a full, clean refresh (GC16, whole screen).
    private static final int ONYX_FULL = 32 + 64 + 2; // UPDATE_FULL + WAIT + GC16
    private static final int NTX_FULL = 32 + 2; // UPDATE_FULL + GC16

    private Eink() {}

    /** Which refresh call this tablet has (NONE, ONYX, NTX or ROCKCHIP). */
    public static int kind(Activity activity) {
        try {
            View.class.getMethod("refreshScreen", int.class, int.class, int.class, int.class, int.class);
            return ONYX;
        } catch (Throwable ignored) {
        }
        try {
            View.class.getMethod("postInvalidateDelayed", long.class, int.class, int.class, int.class, int.class, int.class);
            return NTX;
        } catch (Throwable ignored) {
        }
        try {
            Class<?> manager = Class.forName("android.os.EinkManager");
            manager.getDeclaredMethod("sendOneFullFrame");
            if (activity.getSystemService("eink") != null) {
                return ROCKCHIP;
            }
        } catch (Throwable ignored) {
        }
        return NONE;
    }

    /** Brands and boards known to make e-ink tablets (for the ones without a refresh call). */
    public static boolean knownDevice() {
        String m = lower(Build.MANUFACTURER), b = lower(Build.BRAND), model = lower(Build.MODEL);
        String d = lower(Build.DEVICE), p = lower(Build.PRODUCT), h = lower(Build.HARDWARE);
        String[] makers = {
            "onyx", "boox", "boeye", "boyue", "likebook", "barnesandnoble", "tolino", "crema", "fidibo",
            "hyread", "iflytek", "inkbook", "meebook", "bigme", "moaan", "ratta", "supernote", "hanvon",
            "pocketbook", "mobiscribe", "dasung",
        };
        for (String x : makers) {
            if (m.equals(x) || b.equals(x)) {
                return true;
            }
        }
        if (model.contains("tolino") || model.equals("xiaomi_reader") || model.startsWith("dpt-")
                || model.equals("lenovo sp101fu") || model.equals("hitv205n")) {
            return true;
        }
        return d.contains("eink") || p.contains("eink") || h.contains("eink") || d.equals("ntx") || p.startsWith("ntx_");
    }

    /** For the log: what Android says this tablet is. */
    public static String describe() {
        return String.format(Locale.US, "%s / %s / %s (%s, %s)", Build.MANUFACTURER, Build.BRAND, Build.MODEL, Build.DEVICE, Build.HARDWARE);
    }

    /**
     * One full, clean refresh of the whole screen after delayMs (so the picture just drawn is on
     * the screen by then). Returns straight away; a refresh that fails is only written to the log.
     */
    public static void refresh(final Activity activity, final int kind, final long delayMs) {
        if (kind == NONE || activity == null) {
            return;
        }
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    Thread.sleep(delayMs);
                    View view = activity.getWindow().getDecorView();
                    int w = view.getWidth(), h = view.getHeight();
                    if (kind == ONYX) {
                        Method m = View.class.getMethod("refreshScreen", int.class, int.class, int.class, int.class, int.class);
                        m.invoke(view, 0, 0, w, h, ONYX_FULL);
                    } else if (kind == NTX) {
                        Method m = View.class.getMethod("postInvalidateDelayed", long.class, int.class, int.class, int.class, int.class, int.class);
                        m.invoke(view, 0L, 0, 0, w, h, NTX_FULL);
                    } else if (kind == ROCKCHIP) {
                        Object manager = activity.getSystemService("eink");
                        Method m = Class.forName("android.os.EinkManager").getDeclaredMethod("sendOneFullFrame");
                        m.invoke(manager);
                    }
                } catch (Throwable e) {
                    Log.w(TAG, "e-ink refresh: " + e);
                }
            }
        }, "pen-notes-eink");
        t.setDaemon(true);
        t.start();
    }

    private static String lower(String s) {
        return s == null ? "" : s.toLowerCase(Locale.ROOT);
    }
}
