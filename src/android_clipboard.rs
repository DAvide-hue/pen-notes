//! The Android clipboard, through Java (egui has no clipboard on Android).
//! `get_text` reads what was copied in any app; `set_text` puts text there for other apps.

use jni::errors::Error;
use jni::objects::{JObject, JString};
use jni::{jni_sig, jni_str, Env, JValue, JavaVM};

fn with_clipboard<T>(f: impl FnOnce(&mut Env, &JObject, &JObject) -> Result<T, Error>) -> Option<T> {
    let ctx = ndk_context::android_context();
    if ctx.vm().is_null() || ctx.context().is_null() {
        return None;
    }
    // SAFETY: android-activity fills ndk_context with the app's JavaVM and a global reference to
    // the Activity, both valid for as long as the app runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let r = vm.attach_current_thread(|env| -> Result<T, Error> {
        let activity = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        let name = env.new_string("clipboard")?;
        let manager = env
            .call_method(
                &activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(&name)],
            )?
            .l()?;
        if manager.is_null() {
            return Err(Error::NullPtr("clipboard service"));
        }
        let out = f(env, &activity, &manager);
        if out.is_err() {
            env.exception_clear();
        }
        out
    });
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("Android clipboard: {e:?}");
            None
        }
    }
}

/// The text on the clipboard, if there is any.
pub fn get_text() -> Option<String> {
    with_clipboard(|env, activity, manager| {
        let clip = env
            .call_method(manager, jni_str!("getPrimaryClip"), jni_sig!("()Landroid/content/ClipData;"), &[])?
            .l()?;
        if clip.is_null() {
            return Ok(None);
        }
        let count = env.call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?.i()?;
        if count < 1 {
            return Ok(None);
        }
        let item = env
            .call_method(&clip, jni_str!("getItemAt"), jni_sig!("(I)Landroid/content/ClipData$Item;"), &[JValue::Int(0)])?
            .l()?;
        if item.is_null() {
            return Ok(None);
        }
        let chars = env
            .call_method(
                &item,
                jni_str!("coerceToText"),
                jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                &[JValue::Object(activity)],
            )?
            .l()?;
        if chars.is_null() {
            return Ok(None);
        }
        let s = env.call_method(&chars, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let s = env.cast_local::<JString>(s)?;
        Ok(Some(s.try_to_string(env)?))
    })
    .flatten()
}

/// Put text on the clipboard, for this and other apps.
pub fn set_text(text: &str) {
    with_clipboard(|env, _activity, manager| {
        let label = env.new_string("Pen Notes")?;
        let value = env.new_string(text)?;
        let class = env.find_class(jni_str!("android/content/ClipData"))?;
        let clip = env
            .call_static_method(
                &class,
                jni_str!("newPlainText"),
                jni_sig!("(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"),
                &[JValue::Object(&label), JValue::Object(&value)],
            )?
            .l()?;
        env.call_method(manager, jni_str!("setPrimaryClip"), jni_sig!("(Landroid/content/ClipData;)V"), &[JValue::Object(&clip)])?;
        Ok(())
    });
}
