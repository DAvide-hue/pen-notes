//! Talking to the Java helper for Android's keyboard (see src/keyboard.rs and
//! android/java/com/craftanything/pennotes/TextInput.java).
//!
//! build.rs compiles the helper into Android bytecode (a .dex file) that is built into this
//! library; it's loaded the first time a text box gets the focus. If that fails (or the helper
//! wasn't built), `start` says so and typing falls back to egui's own handling.

use jni::errors::Error;
use jni::objects::{JClass, JObject, JString};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env, JValue, JavaVM, NativeMethod};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

#[cfg(pen_notes_keyboard)]
static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/keyboard/classes.dex"));

/// The helper class, once loaded (None if it couldn't be).
static CLASS: OnceLock<Option<Global<JClass<'static>>>> = OnceLock::new();
/// The app, to wake it up when the keyboard types.
static APP_CONTEXT: OnceLock<egui::Context> = OnceLock::new();
/// Whether Java can wake the app up (else the app looks for typing every few frames).
static WAKES: AtomicBool = AtomicBool::new(false);

/// What the keyboard left in the hidden field.
pub struct Typed {
    pub version: i32,
    /// Selection, in UTF-16 units.
    pub sel: (i32, i32),
    /// Enter presses on a one-line text box so far.
    pub enters: i32,
    pub text: String,
}

/// Called by Java (on Android's UI thread) when the keyboard changed the field.
extern "system" fn changed(_env: *mut jni::sys::JNIEnv, _class: jni::sys::jclass) {
    if let Some(ctx) = APP_CONTEXT.get() {
        ctx.request_repaint();
    }
}

pub(crate) fn with_env<T>(f: impl FnOnce(&mut Env) -> Result<T, Error>) -> Option<T> {
    let ctx = ndk_context::android_context();
    if ctx.vm().is_null() {
        return None;
    }
    // SAFETY: android-activity fills ndk_context with the app's JavaVM, valid while the app runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let r = vm.attach_current_thread(|env| -> Result<T, Error> {
        let out = f(env);
        if out.is_err() {
            env.exception_clear();
        }
        out
    });
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("Android keyboard: {e:?}");
            None
        }
    }
}

fn class(env: &mut Env) -> Option<&'static Global<JClass<'static>>> {
    CLASS
        .get_or_init(|| match load(env) {
            Ok(c) => Some(c),
            Err(e) => {
                env.exception_clear();
                eprintln!("Android keyboard helper not loaded: {e:?}");
                None
            }
        })
        .as_ref()
}

#[cfg(not(pen_notes_keyboard))]
fn load(_env: &mut Env) -> Result<Global<JClass<'static>>, Error> {
    Err(Error::NullPtr("the keyboard helper wasn't built into this copy"))
}

#[cfg(pen_notes_keyboard)]
fn load(env: &mut Env) -> Result<Global<JClass<'static>>, Error> {
    let class = helper_class(env, "com.craftanything.pennotes.TextInput")?;
    // SAFETY: `changed` is a static native method taking no arguments and returning nothing.
    let methods = [unsafe { NativeMethod::from_raw_parts(jni_str!("changed"), jni_str!("()V"), changed as *mut std::ffi::c_void) }];
    match unsafe { env.register_native_methods(&class, &methods) } {
        Ok(()) => WAKES.store(true, Ordering::Relaxed),
        Err(e) => {
            env.exception_clear();
            eprintln!("Android keyboard: no wake-up call ({e:?})");
        }
    }
    Ok(class)
}

/// The class loader for the Java helpers built into this library, made the first time one is
/// needed (None if it couldn't be).
#[cfg(pen_notes_keyboard)]
static LOADER: OnceLock<Option<Global<JObject<'static>>>> = OnceLock::new();

#[cfg(pen_notes_keyboard)]
fn new_loader(env: &mut Env) -> Result<Global<JObject<'static>>, Error> {
    // SAFETY: a global reference to the Application, valid while the app runs (see ndk_context).
    let app = unsafe { JObject::from_raw(env, ndk_context::android_context().context().cast()) };
    let parent = env.call_method(&app, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
    let bytes = env.byte_array_from_slice(DEX)?;
    let buffers = env.find_class(jni_str!("java/nio/ByteBuffer"))?;
    let buffer = env
        .call_static_method(&buffers, jni_str!("wrap"), jni_sig!("([B)Ljava/nio/ByteBuffer;"), &[JValue::Object(&bytes)])?
        .l()?;
    let loader = env.new_object(
        jni_str!("dalvik/system/InMemoryDexClassLoader"),
        jni_sig!("(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V"),
        &[JValue::Object(&buffer), JValue::Object(&parent)],
    )?;
    env.new_global_ref(loader)
}

/// One of the Java helpers built into this library (TextInput, Eink), by its full class name.
#[cfg(pen_notes_keyboard)]
pub(crate) fn helper_class(env: &mut Env, name: &str) -> Result<Global<JClass<'static>>, Error> {
    let loader = LOADER.get_or_init(|| match new_loader(env) {
        Ok(l) => Some(l),
        Err(e) => {
            env.exception_clear();
            eprintln!("Android: the Java helpers couldn't be loaded ({e:?})");
            None
        }
    });
    let Some(loader) = loader.as_ref() else { return Err(Error::NullPtr("the Java helpers couldn't be loaded")) };
    let name = env.new_string(name)?;
    let class = env
        .call_method(loader, jni_str!("loadClass"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"), &[JValue::Object(&name)])?
        .l()?;
    let class = env.cast_local::<JClass>(class)?;
    env.new_global_ref(class)
}

#[cfg(not(pen_notes_keyboard))]
pub(crate) fn helper_class(_env: &mut Env, _name: &str) -> Result<Global<JClass<'static>>, Error> {
    Err(Error::NullPtr("the Java helpers weren't built into this copy"))
}

/// Whether the keyboard wakes the app up when it types.
pub fn wakes() -> bool {
    WAKES.load(Ordering::Relaxed)
}

/// Typing into a text box starts (selection in UTF-16 units). False if the helper isn't there.
pub fn start(ctx: &egui::Context, id: i32, text: &str, a: i32, b: i32, kind: i32) -> bool {
    let _ = APP_CONTEXT.set(ctx.clone());
    let Some(app) = crate::ANDROID_APP.get() else { return false };
    let activity = app.activity_as_ptr();
    if activity.is_null() {
        return false;
    }
    with_env(|env| {
        let Some(class) = class(env) else { return Ok(false) };
        // SAFETY: android-activity's global reference to the current Activity.
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        let t = env.new_string(text)?;
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/app/Activity;ILjava/lang/String;III)V"),
            &[JValue::Object(&activity), JValue::Int(id), JValue::Object(&t), JValue::Int(a), JValue::Int(b), JValue::Int(kind)],
        )?;
        Ok(true)
    })
    .unwrap_or(false)
}

/// The text box changed on the app's side (based on the keyboard's version `base`).
pub fn set(id: i32, base: i32, text: &str, a: i32, b: i32) {
    with_env(|env| {
        let Some(class) = class(env) else { return Ok(()) };
        let t = env.new_string(text)?;
        env.call_static_method(
            class,
            jni_str!("set"),
            jni_sig!("(IILjava/lang/String;II)V"),
            &[JValue::Int(id), JValue::Int(base), JValue::Object(&t), JValue::Int(a), JValue::Int(b)],
        )?;
        Ok(())
    });
}

/// Brings the keyboard back up for the session.
pub fn show(id: i32) {
    with_env(|env| {
        let Some(class) = class(env) else { return Ok(()) };
        env.call_static_method(class, jni_str!("show"), jni_sig!("(I)V"), &[JValue::Int(id)])?;
        Ok(())
    });
}

/// Typing is over: the keyboard goes away.
pub fn stop(id: i32) {
    with_env(|env| {
        let Some(class) = class(env) else { return Ok(()) };
        env.call_static_method(class, jni_str!("stop"), jni_sig!("(I)V"), &[JValue::Int(id)])?;
        Ok(())
    });
}

/// What the keyboard typed since version `since`, if anything.
pub fn poll(id: i32, since: i32) -> Option<Typed> {
    with_env(|env| {
        let Some(class) = class(env) else { return Ok(None) };
        let s = env
            .call_static_method(class, jni_str!("poll"), jni_sig!("(II)Ljava/lang/String;"), &[JValue::Int(id), JValue::Int(since)])?
            .l()?;
        if s.is_null() {
            return Ok(None);
        }
        let s = env.cast_local::<JString>(s)?;
        Ok(parse(&s.try_to_string(env)?))
    })
    .flatten()
}

/// "version selStart selEnd enters\n" followed by the text.
fn parse(s: &str) -> Option<Typed> {
    let (head, text) = s.split_once('\n')?;
    let n: Vec<i32> = head.split(' ').filter_map(|x| x.parse().ok()).collect();
    let [version, a, b, enters] = n[..] else { return None };
    Some(Typed { version, sel: (a, b), enters, text: text.to_owned() })
}
