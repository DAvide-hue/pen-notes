//! E-ink tablets: is this one, and a clean refresh of its screen. The calls themselves are in
//! the Java helper android/java/com/craftanything/pennotes/Eink.java (only calls open-source
//! apps already make in the open, looked up by name, so a tablet without them just skips the
//! refresh). Without the helper (not built into this copy) the app simply doesn't know.

use crate::android_keyboard::{helper_class, with_env};
use jni::errors::Error;
use jni::objects::{JClass, JObject, JString};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env, JValue};
use std::sync::OnceLock;

struct Found {
    class: Option<Global<JClass<'static>>>,
    /// Which refresh call the tablet has (Eink.NONE, ONYX, NTX, ROCKCHIP).
    kind: i32,
    /// Made by a company known for e-ink tablets.
    known: bool,
}

static FOUND: OnceLock<Found> = OnceLock::new();

fn found() -> &'static Found {
    FOUND.get_or_init(|| {
        let Some(app) = crate::ANDROID_APP.get() else { return Found { class: None, kind: 0, known: false } };
        let activity = app.activity_as_ptr();
        if activity.is_null() {
            return Found { class: None, kind: 0, known: false };
        }
        with_env(|env| {
            let class = helper_class(env, "com.craftanything.pennotes.Eink")?;
            // SAFETY: android-activity's global reference to the current Activity.
            let activity = unsafe { JObject::from_raw(env, activity.cast()) };
            let kind = env.call_static_method(&class, jni_str!("kind"), jni_sig!("(Landroid/app/Activity;)I"), &[JValue::Object(&activity)])?.i()?;
            let known = env.call_static_method(&class, jni_str!("knownDevice"), jni_sig!("()Z"), &[])?.z()?;
            let what = env.call_static_method(&class, jni_str!("describe"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let what = env.cast_local::<JString>(what)?.try_to_string(env)?;
            let line = format!("E-ink: {what}: refresh call {kind}, e-ink maker {known}");
            eprintln!("{line}");
            if note(env, &line).is_err() {
                env.exception_clear();
            }
            Ok(Found { class: Some(class), kind, known })
        })
        .unwrap_or(Found { class: None, kind: 0, known: false })
    })
}

/// A line in Android's log (`adb logcat -s PenNotes`), where an app's stderr doesn't go.
fn note(env: &mut Env, text: &str) -> Result<(), Error> {
    let tag = env.new_string("PenNotes")?;
    let msg = env.new_string(text)?;
    let log = env.find_class(jni_str!("android/util/Log"))?;
    env.call_static_method(&log, jni_str!("i"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)I"), &[JValue::Object(&tag), JValue::Object(&msg)])?;
    Ok(())
}

/// Does this device have an e-ink screen (as far as can be told)?
pub fn is_eink() -> bool {
    let f = found();
    f.kind != 0 || f.known
}

/// Can the app ask this screen for a clean refresh?
pub fn can_refresh() -> bool {
    found().kind != 0
}

/// Can the app ask this screen for a clean refresh of just a part of it (Onyx and NTX)?
pub fn can_refresh_area() -> bool {
    matches!(found().kind, 1 | 2)
}

/// One clean refresh of a part of the screen (the window's pixels), `delay_ms` from now: where
/// the pen has just written. Only where [`can_refresh_area`].
pub fn refresh_area(x: i32, y: i32, w: i32, h: i32, delay_ms: i64) {
    let f = found();
    let Some(class) = f.class.as_ref().filter(|_| can_refresh_area()) else { return };
    let Some(app) = crate::ANDROID_APP.get() else { return };
    let activity = app.activity_as_ptr();
    if activity.is_null() {
        return;
    }
    with_env(|env| {
        // SAFETY: android-activity's global reference to the current Activity.
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        env.call_static_method(
            class,
            jni_str!("refreshArea"),
            jni_sig!("(Landroid/app/Activity;IJIIII)V"),
            &[JValue::Object(&activity), JValue::Int(f.kind), JValue::Long(delay_ms), JValue::Int(x), JValue::Int(y), JValue::Int(w), JValue::Int(h)],
        )?;
        Ok(())
    });
}

/// One full, clean refresh of the screen, `delay_ms` from now (once the frame just drawn is on
/// the screen). The screen flashes once, as when an e-reader turns a page.
pub fn refresh(delay_ms: i64) {
    let f = found();
    let Some(class) = f.class.as_ref().filter(|_| f.kind != 0) else { return };
    let Some(app) = crate::ANDROID_APP.get() else { return };
    let activity = app.activity_as_ptr();
    if activity.is_null() {
        return;
    }
    with_env(|env| {
        // SAFETY: android-activity's global reference to the current Activity.
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        env.call_static_method(
            class,
            jni_str!("refresh"),
            jni_sig!("(Landroid/app/Activity;IJ)V"),
            &[JValue::Object(&activity), JValue::Int(f.kind), JValue::Long(delay_ms)],
        )?;
        Ok(())
    });
}
