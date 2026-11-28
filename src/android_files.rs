//! Reading the tablet's own files (for importing PDFs), through Java.
//!
//! An app without Java code can't use Android's "choose a file" window (its answer goes to Java),
//! so Pen Notes lists the PDFs in Download and Documents itself. That needs the "All files access"
//! permission (Android 11 and newer) or "Files and media" (older versions), which the person turns
//! on once in Android's settings; `open_settings` takes them there.

use jni::errors::Error;
use jni::objects::JObject;
use jni::{jni_sig, jni_str, Env, JValue, JavaVM};
use std::path::PathBuf;

/// Runs `f` with the app's Context (android-activity hands out the Application, not the Activity).
fn with_activity<T>(f: impl FnOnce(&mut Env, &JObject) -> Result<T, Error>) -> Option<T> {
    let ctx = ndk_context::android_context();
    if ctx.vm().is_null() || ctx.context().is_null() {
        return None;
    }
    // SAFETY: android-activity fills ndk_context with the app's JavaVM and a global reference to
    // the Activity, both valid for as long as the app runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let r = vm.attach_current_thread(|env| -> Result<T, Error> {
        let activity = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        let out = f(env, &activity);
        if out.is_err() {
            env.exception_clear();
        }
        out
    });
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("Android files: {e:?}");
            None
        }
    }
}

fn sdk_int(env: &mut Env) -> Result<i32, Error> {
    let class = env.find_class(jni_str!("android/os/Build$VERSION"))?;
    env.get_static_field(&class, jni_str!("SDK_INT"), jni_sig!("I"))?.i()
}

/// Can the app read the files in Download and Documents?
pub fn has_access() -> bool {
    with_activity(|env, activity| {
        if sdk_int(env)? >= 30 {
            let class = env.find_class(jni_str!("android/os/Environment"))?;
            env.call_static_method(&class, jni_str!("isExternalStorageManager"), jni_sig!("()Z"), &[])?.z()
        } else {
            let name = env.new_string("android.permission.READ_EXTERNAL_STORAGE")?;
            let r = env
                .call_method(activity, jni_str!("checkSelfPermission"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&name)])?
                .i()?;
            Ok(r == 0)
        }
    })
    .unwrap_or(false)
}

/// Open Android's settings page where the person allows Pen Notes to read their files.
/// Tries the page for this app first, then the general "All files access" list, then the app's
/// info page. Returns false when none of them could be opened.
pub fn open_settings() -> bool {
    with_activity(|env, context| {
        let sdk = sdk_int(env)?;
        let package = env.call_method(context, jni_str!("getPackageName"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let package = env.cast_local::<jni::objects::JString>(package)?.try_to_string(env)?;
        let mut tries: Vec<(&str, bool)> = Vec::new();
        if sdk >= 30 {
            tries.push(("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION", true));
            tries.push(("android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION", false));
        }
        tries.push(("android.settings.APPLICATION_DETAILS_SETTINGS", true));
        for (action, with_package) in tries {
            match start_settings(env, context, action, with_package.then_some(package.as_str())) {
                Ok(()) => return Ok(true),
                Err(e) => {
                    // Usually "no such settings page on this device": clear it and try the next one.
                    env.exception_clear();
                    eprintln!("Android files: {action}: {e:?}");
                }
            }
        }
        Ok(false)
    })
    .unwrap_or(false)
}

fn start_settings(env: &mut Env, context: &JObject, action: &str, package: Option<&str>) -> Result<(), Error> {
    let action = env.new_string(action)?;
    let intent_class = env.find_class(jni_str!("android/content/Intent"))?;
    let intent = match package {
        Some(package) => {
            let uri_text = env.new_string(format!("package:{package}"))?;
            let uri_class = env.find_class(jni_str!("android/net/Uri"))?;
            let uri = env
                .call_static_method(&uri_class, jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&uri_text)])?
                .l()?;
            env.new_object(&intent_class, jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"), &[JValue::Object(&action), JValue::Object(&uri)])?
        }
        None => env.new_object(&intent_class, jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&action)])?,
    };
    // The context we have is the Application, not the Activity: Android only opens another
    // screen from it as a new task (FLAG_ACTIVITY_NEW_TASK).
    env.call_method(&intent, jni_str!("addFlags"), jni_sig!("(I)Landroid/content/Intent;"), &[JValue::Int(0x1000_0000)])?;
    env.call_method(context, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
    Ok(())
}

/// Open a web page in the browser.
pub fn open_url(url: &str) -> bool {
    with_activity(|env, context| {
        let action = env.new_string("android.intent.action.VIEW")?;
        let text = env.new_string(url)?;
        let uri_class = env.find_class(jni_str!("android/net/Uri"))?;
        let uri = env
            .call_static_method(&uri_class, jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&text)])?
            .l()?;
        let intent_class = env.find_class(jni_str!("android/content/Intent"))?;
        let intent = env.new_object(&intent_class, jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"), &[JValue::Object(&action), JValue::Object(&uri)])?;
        // FLAG_ACTIVITY_NEW_TASK: the context is the Application (see start_settings).
        env.call_method(&intent, jni_str!("addFlags"), jni_sig!("(I)Landroid/content/Intent;"), &[JValue::Int(0x1000_0000)])?;
        env.call_method(context, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
        Ok(true)
    })
    .unwrap_or(false)
}

/// Where to look for PDFs.
pub fn pdf_folders() -> Vec<PathBuf> {
    let root = PathBuf::from("/storage/emulated/0");
    ["Download", "Documents", "Books"].iter().map(|d| root.join(d)).collect()
}
