package com.craftanything.pennotes;

import android.app.Activity;
import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

/**
 * Lets Android's on-screen keyboard type into Pen Notes' text boxes.
 *
 * <p>An app without Java code only gets single key presses from the keyboard, so letters such as
 * "è", words picked from the suggestions, swipe typing and dictation never reach it. This class
 * keeps a hidden text field for the keyboard to type into. The app (src/android_keyboard.rs) reads
 * what the field holds and mirrors it in the text box being edited, and tells the field when that
 * text box changes on the app's side (a hardware keyboard, a button, a tap that moves the cursor).
 *
 * <p>Built into the app's own library when it's compiled for Android (see build.rs).
 */
public final class TextInput {
    private static final String TAG = "PenNotes";
    private static final Object LOCK = new Object();

    // UI thread only.
    private static Field field;
    /** The app's own change is being applied, so it isn't reported back as typing. */
    private static boolean applying;

    // Shared with the app's thread, under LOCK.
    private static int session = -1;
    private static int version;
    private static int enters;
    private static String text = "";
    private static int selStart;
    private static int selEnd;
    private static boolean wakeWorks = true;

    /** Wakes the app up to show what was typed (registered by the app). */
    private static native void changed();

    private TextInput() {}

    /**
     * Typing into a text box starts: the field gets its text and cursor (in UTF-16 units) and the
     * keyboard comes up. kind: 0 = several lines, 1 = one line, 2 = a password.
     */
    public static void start(final Activity activity, final int id, final String t, final int a, final int b, final int kind) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    if (field == null || field.getContext() != activity) {
                        field = new Field(activity);
                        activity.addContentView(field, new ViewGroup.LayoutParams(1, 1));
                    }
                    int type = InputType.TYPE_CLASS_TEXT;
                    if (kind == 0) {
                        type |= InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                                | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
                    } else if (kind == 1) {
                        type |= InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
                    } else {
                        type |= InputType.TYPE_TEXT_VARIATION_PASSWORD;
                    }
                    applying = true;
                    try {
                        field.setInputType(type);
                        field.setText(t);
                        select(a, b);
                    } finally {
                        applying = false;
                    }
                    synchronized (LOCK) {
                        session = id;
                        version = 0;
                        enters = 0;
                        snapshot();
                    }
                    field.setFocusable(true);
                    field.setFocusableInTouchMode(true);
                    field.requestFocus();
                    showKeyboard(id);
                } catch (Throwable e) {
                    Log.w(TAG, "keyboard", e);
                }
            }
        });
    }

    /** Brings the keyboard back (after it was put away with Android's back gesture). */
    public static void show(final int id) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                showKeyboard(id);
            }
        });
    }

    /**
     * The text box changed on the app's side. Ignored if the keyboard changed the field since the
     * version the app last read: the keyboard's change wins and reaches the app next.
     */
    public static void set(final int id, final int base, final String t, final int a, final int b) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                try {
                    synchronized (LOCK) {
                        if (id != session || base != version || field == null) {
                            return;
                        }
                    }
                    applying = true;
                    try {
                        replaceText(t);
                        select(a, b);
                    } finally {
                        applying = false;
                    }
                    synchronized (LOCK) {
                        snapshot();
                    }
                } catch (Throwable e) {
                    Log.w(TAG, "keyboard", e);
                }
            }
        });
    }

    /** Typing in that text box is over: the keyboard goes away. */
    public static void stop(final int id) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                try {
                    synchronized (LOCK) {
                        if (id != session) {
                            return;
                        }
                        session = -1;
                    }
                    if (field == null) {
                        return;
                    }
                    InputMethodManager imm = (InputMethodManager) field.getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
                    if (imm != null) {
                        imm.hideSoftInputFromWindow(field.getWindowToken(), 0);
                    }
                    applying = true;
                    try {
                        field.setText("");
                    } finally {
                        applying = false;
                    }
                    // Not focusable while unused, so Android doesn't hand it the focus (and the
                    // keyboard) by itself, for example when the app comes back to the front.
                    field.setFocusableInTouchMode(false);
                    field.setFocusable(false);
                    field.clearFocus();
                } catch (Throwable e) {
                    Log.w(TAG, "keyboard", e);
                }
            }
        });
    }

    /**
     * What the field holds if the keyboard changed it after version `since`, else null:
     * "version selStart selEnd enters\n" followed by the text (selection in UTF-16 units; enters
     * counts the Enter presses on one-line text boxes).
     */
    public static String poll(int id, int since) {
        synchronized (LOCK) {
            if (id != session || version == since) {
                return null;
            }
            return version + " " + selStart + " " + selEnd + " " + enters + "\n" + text;
        }
    }

    /** Whether the wake-up call reaches the app (if not, the app looks for typing by itself). */
    public static boolean wakes() {
        synchronized (LOCK) {
            return wakeWorks;
        }
    }

    private static void showKeyboard(final int id) {
        try {
            if (field == null) {
                return;
            }
            synchronized (LOCK) {
                if (id != session) {
                    return;
                }
            }
            final InputMethodManager imm = (InputMethodManager) field.getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm == null) {
                return;
            }
            // Asking right after the focus moves is sometimes ignored, so ask again a moment later.
            imm.showSoftInput(field, 0);
            field.postDelayed(new Runnable() {
                @Override
                public void run() {
                    try {
                        synchronized (LOCK) {
                            if (id != session) {
                                return;
                            }
                        }
                        if (!field.hasFocus()) {
                            field.requestFocus();
                        }
                        imm.showSoftInput(field, 0);
                    } catch (Throwable e) {
                        Log.w(TAG, "keyboard", e);
                    }
                }
            }, 120);
        } catch (Throwable e) {
            Log.w(TAG, "keyboard", e);
        }
    }

    /**
     * Turns the field's text into t with the one edit between them. Not setText: that restarts
     * the keyboard's input, which stops a held Delete key after the first character.
     */
    private static void replaceText(String t) {
        Editable e = field.getText();
        String old = e.toString();
        if (old.equals(t)) {
            return;
        }
        int start = 0;
        int max = Math.min(old.length(), t.length());
        while (start < max && old.charAt(start) == t.charAt(start)) {
            start++;
        }
        int end = 0;
        while (end < old.length() - start && end < t.length() - start
                && old.charAt(old.length() - 1 - end) == t.charAt(t.length() - 1 - end)) {
            end++;
        }
        e.replace(start, old.length() - end, t, start, t.length() - end);
    }

    /** Moves the field's cursor, only if it isn't there already (each move tells the keyboard). */
    private static void select(int a, int b) {
        int n = field.length();
        int s = Math.max(0, Math.min(a, n));
        int f = Math.max(0, Math.min(b, n));
        if (field.getSelectionStart() != s || field.getSelectionEnd() != f) {
            field.setSelection(s, f);
        }
    }

    /** Copies the field for the app (UI thread, LOCK held). */
    private static void snapshot() {
        text = field.getText().toString();
        selStart = field.getSelectionStart();
        selEnd = field.getSelectionEnd();
    }

    /** The keyboard changed the field (or pressed Enter on a one-line text box). */
    static void report(Field f, boolean enter) {
        if (applying || f != field) {
            return;
        }
        boolean wake;
        synchronized (LOCK) {
            if (session < 0) {
                return;
            }
            version++;
            if (enter) {
                enters++;
            }
            snapshot();
            wake = wakeWorks;
        }
        if (wake) {
            try {
                changed();
            } catch (Throwable e) {
                synchronized (LOCK) {
                    wakeWorks = false;
                }
            }
        }
    }

    /** The hidden field. It's never drawn: the app draws everything itself. */
    static final class Field extends EditText implements TextWatcher {
        Field(Context c) {
            super(c);
            setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_ACTION_DONE);
            setFocusable(true);
            setFocusableInTouchMode(true);
            setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
            addTextChangedListener(this);
        }

        @Override
        public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

        @Override
        public void onTextChanged(CharSequence s, int start, int before, int count) {}

        @Override
        public void afterTextChanged(Editable s) {
            report(this, false);
        }

        @Override
        protected void onSelectionChanged(int a, int b) {
            super.onSelectionChanged(a, b);
            report(this, false);
        }

        @Override
        public void onEditorAction(int action) {
            if ((getInputType() & InputType.TYPE_TEXT_FLAG_MULTI_LINE) == 0) {
                // Enter on a one-line text box: the app decides what it does.
                report(this, true);
                return;
            }
            super.onEditorAction(action);
        }
    }
}
