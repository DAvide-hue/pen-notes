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
 * It can also refresh just a part of the screen cleanly: where the pen has just written, once it
 * has stayed off the screen a moment. Ink drawn in a fast refresh mode (the one that keeps up
 * with the pen) is ragged and leaves shadows; the tablets' own note apps clean it up the same way.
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
    // KOReader's "partial" refresh of a part of the screen, the one it uses for page content.
    private static final int ONYX_PART = 2; // UPDATE_PARTIAL + GC16
    private static final int NTX_PART = 2; // UPDATE_PARTIAL + GC16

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
        update(activity, kind, delayMs, null);
    }

    /**
     * One clean refresh of a part of the screen (x, y, width, height in the window's pixels)
     * after delayMs. Only Onyx and NTX tablets can refresh a part; elsewhere it does nothing.
     */
    public static void refreshArea(final Activity activity, final int kind, final long delayMs, int x, int y, int w, int h) {
        if (kind != ONYX && kind != NTX) {
            return;
        }
        update(activity, kind, delayMs, new int[] {x, y, w, h});
    }

    private static void update(final Activity activity, final int kind, final long delayMs, final int[] area) {
        if (kind == NONE || activity == null) {
            return;
        }
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    Thread.sleep(delayMs);
                    View view = activity.getWindow().getDecorView();
                    int vw = view.getWidth(), vh = view.getHeight();
                    int x = 0, y = 0, w = vw, h = vh;
                    if (area != null) {
                        // Inside the window, and not empty.
                        x = Math.max(0, Math.min(area[0], vw - 1));
                        y = Math.max(0, Math.min(area[1], vh - 1));
                        w = Math.max(1, Math.min(area[2], vw - x));
                        h = Math.max(1, Math.min(area[3], vh - y));
                    }
                    if (kind == ONYX) {
                        Method m = View.class.getMethod("refreshScreen", int.class, int.class, int.class, int.class, int.class);
                        m.invoke(view, x, y, w, h, area == null ? ONYX_FULL : ONYX_PART);
                    } else if (kind == NTX) {
                        Method m = View.class.getMethod("postInvalidateDelayed", long.class, int.class, int.class, int.class, int.class, int.class);
                        m.invoke(view, 0L, x, y, w, h, area == null ? NTX_FULL : NTX_PART);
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
