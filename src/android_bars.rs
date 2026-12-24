//! How much of the window Android's own bars cover (the taskbar of a tablet, the navigation
//! buttons), through Java.

use jni::errors::Error;
use jni::objects::JObject;
use jni::strings::JNIStr;
use jni::{JavaVM, jni_sig, jni_str};

/// Left, top, right, bottom, in pixels. The on-screen keyboard and bars that are hidden don't
/// count.
pub fn insets() -> Option<[i32; 4]> {
    let ctx = ndk_context::android_context();
    let activity = crate::ANDROID_APP.get()?.activity_as_ptr();
    if ctx.vm().is_null() || activity.is_null() {
        return None;
    }
    // SAFETY: android-activity fills ndk_context with the app's JavaVM, valid while the app runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let r = vm.attach_current_thread(|env| -> Result<Option<[i32; 4]>, Error> {
        // SAFETY: android-activity's global reference to the current Activity.
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        let mut read = || -> Result<Option<[i32; 4]>, Error> {
            let window = env.call_method(&activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
            let view = env.call_method(&window, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
            let all = env.call_method(&view, jni_str!("getRootWindowInsets"), jni_sig!("()Landroid/view/WindowInsets;"), &[])?.l()?;
            if all.is_null() {
                return Ok(None);
            }
            // What is covered now (also by the keyboard), and what the bars cover when they show.
            const SIDES: [(&JNIStr, &JNIStr); 4] = [
                (jni_str!("getSystemWindowInsetLeft"), jni_str!("getStableInsetLeft")),
                (jni_str!("getSystemWindowInsetTop"), jni_str!("getStableInsetTop")),
                (jni_str!("getSystemWindowInsetRight"), jni_str!("getStableInsetRight")),
                (jni_str!("getSystemWindowInsetBottom"), jni_str!("getStableInsetBottom")),
            ];
            let mut out = [0; 4];
            for (o, (now, bars)) in out.iter_mut().zip(SIDES) {
                let now = env.call_method(&all, now, jni_sig!("()I"), &[])?.i()?;
                let bars = env.call_method(&all, bars, jni_sig!("()I"), &[])?.i()?;
                *o = now.min(bars).max(0);
            }
            Ok(Some(out))
        };
        let r = read();
        if r.is_err() {
            env.exception_clear();
        }
        r
    });
    r.ok().flatten()
}
