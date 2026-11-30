//! Four jobs:
//! - On Windows, give the .exe its icon and version details (needs zig, as used by
//!   cargo-zigbuild, or MinGW's windres; without either the program simply has no icon).
//! - Turn on the computer's own Open window (`cfg(file_dialogs)`) on macOS and Windows. Elsewhere
//!   the app lists the files it finds in Downloads, Documents and the desktop instead.
//! - If app/google-client.json exists (the "Desktop app" OAuth client downloaded
//!   from Google Cloud, or {"client_id": "...", "client_secret": "..."}), build its key into the
//!   app so every device can connect to Google Drive without typing it.
//! - For Android, compile the small Java helpers for the on-screen keyboard
//!   (android/java/…/TextInput.java) and for e-ink screens (Eink.java) into Android bytecode that
//!   goes inside the app's library. It needs a Java compiler (JAVA_HOME or `javac`) and the
//!   Android SDK (ANDROID_HOME) with a platform and build-tools; without them the app still
//!   builds, the keyboard only types plain letters and e-ink screens get no clean refresh.

use std::path::{Path, PathBuf};
use std::process::Command;

fn find<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    if let Some(s) = v.get(key).and_then(|s| s.as_str()) {
        return Some(s);
    }
    v.as_object()?.values().find_map(|inner| inner.get(key).and_then(|s| s.as_str()))
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(pen_notes_keyboard)");
    println!("cargo::rustc-check-cfg=cfg(file_dialogs)");
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos") | Ok("windows")) {
        println!("cargo:rustc-cfg=file_dialogs");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        match keyboard_helper() {
            Ok(()) => println!("cargo:rustc-cfg=pen_notes_keyboard"),
            Err(e) => println!("cargo:warning=Android keyboard helper not built ({e}): the on-screen keyboard will only type plain letters"),
        }
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if let Err(e) = windows_resources() {
            println!("cargo:warning=Windows icon not added ({e})");
        }
    }
    google_client();
}

/// Compiles the icon and version details into a resource file and links it into the .exe.
fn windows_resources() -> Result<(), String> {
    println!("cargo:rerun-if-changed=assets/windows/pen-notes.ico");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let out = PathBuf::from(std::env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let ico = manifest.join("assets/windows/pen-notes.ico");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut n = version.split('.').map(|p| p.parse::<u16>().unwrap_or(0)).chain(std::iter::repeat(0));
    let (a, b, c) = (n.next().unwrap(), n.next().unwrap(), n.next().unwrap());
    let rc = out.join("pen-notes.rc");
    let rc_text = format!(
        "1 ICON \"{ico}\"\n\
         1 VERSIONINFO\nFILEVERSION {a},{b},{c},0\nPRODUCTVERSION {a},{b},{c},0\nBEGIN\n\
         BLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\n\
         VALUE \"FileDescription\", \"Pen Notes\"\nVALUE \"ProductName\", \"Pen Notes\"\n\
         VALUE \"FileVersion\", \"{version}\"\nVALUE \"ProductVersion\", \"{version}\"\n\
         VALUE \"OriginalFilename\", \"pen_notes.exe\"\nEND\nEND\n\
         BLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n",
        ico = ico.display().to_string().replace('\\', "/"),
    );
    std::fs::write(&rc, rc_text).map_err(|e| e.to_string())?;
    let run = |cmd: &mut Command| -> Result<(), String> {
        let status = cmd.status().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err(format!("{cmd:?} failed")) }
    };
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        // MinGW's windres makes an object file the linker takes like any other.
        let obj = out.join("pen-notes-res.o");
        let windres = format!("{}-w64-mingw32-windres", std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default());
        for tool in [windres.as_str(), "windres"] {
            if run(Command::new(tool).arg(&rc).args(["-O", "coff", "-o"]).arg(&obj)).is_ok() {
                println!("cargo:rustc-link-arg-bins={}", obj.display());
                return Ok(());
            }
        }
        // zig (used by cargo-zigbuild) compiles it to a .res file, which its linker understands.
        let res = out.join("pen-notes.res");
        if run(Command::new("zig").args(["rc", "/:no-preprocess", "/fo"]).arg(&res).arg("--").arg(&rc)).is_ok() {
            println!("cargo:rustc-link-arg-bins={}", res.display());
            return Ok(());
        }
        return Err("no windres or zig found".into());
    }
    Err("only set up for the GNU toolchain".into())
}

/// The highest-numbered entry of `dir` (e.g. "android-34", "34.0.0") whose `file` exists.
fn newest(dir: &Path, file: &str) -> Option<PathBuf> {
    let mut found: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path().join(file);
            let key = name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
            path.exists().then_some((key, path))
        })
        .collect();
    found.sort();
    found.pop().map(|(_, p)| p)
}

fn keyboard_helper() -> Result<(), String> {
    println!("cargo:rerun-if-changed=android/java");
    println!("cargo:rerun-if-env-changed=ANDROID_HOME");
    println!("cargo:rerun-if-env-changed=ANDROID_SDK_ROOT");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    let sdk = std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .ok_or("ANDROID_HOME isn't set")?;
    let android_jar = newest(&sdk.join("platforms"), "android.jar").ok_or("no Android platform in the SDK")?;
    let d8 = newest(&sdk.join("build-tools"), "d8").ok_or("no build-tools in the SDK")?;
    let java_home = std::env::var_os("JAVA_HOME").map(PathBuf::from).filter(|p| p.join("bin/javac").exists());
    let javac = java_home.as_ref().map(|h| h.join("bin/javac")).unwrap_or_else(|| PathBuf::from("javac"));

    let out = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("no OUT_DIR")?).join("keyboard");
    let classes = out.join("classes");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&classes).map_err(|e| e.to_string())?;
    let run = |cmd: &mut Command, what: &str| -> Result<(), String> {
        if let Some(h) = &java_home {
            cmd.env("JAVA_HOME", h);
        }
        let o = cmd.output().map_err(|e| format!("{what}: {e}"))?;
        if o.status.success() {
            Ok(())
        } else {
            Err(format!("{what} failed: {}", String::from_utf8_lossy(&o.stderr).lines().take(6).collect::<Vec<_>>().join(" / ")))
        }
    };
    run(
        Command::new(&javac)
            .args(["--release", "8", "-Xlint:-options", "-nowarn", "-encoding", "UTF-8", "-classpath"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&classes)
            .arg("android/java/com/craftanything/pennotes/TextInput.java")
            .arg("android/java/com/craftanything/pennotes/Eink.java"),
        "javac",
    )?;
    let class_files: Vec<PathBuf> = std::fs::read_dir(classes.join("com/craftanything/pennotes"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "class"))
        .collect();
    run(
        Command::new(&d8)
            .args(["--release", "--min-api", "26", "--lib"])
            .arg(&android_jar)
            .arg("--output")
            .arg(&out)
            .args(&class_files),
        "d8",
    )?;
    if !out.join("classes.dex").exists() {
        return Err("d8 made no classes.dex".into());
    }
    Ok(())
}

fn google_client() {
    println!("cargo:rerun-if-changed=google-client.json");
    let Ok(text) = std::fs::read_to_string("google-client.json") else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        println!("cargo:warning=google-client.json couldn't be read");
        return;
    };
    if let (Some(id), Some(secret)) = (find(&v, "client_id"), find(&v, "client_secret")) {
        println!("cargo:rustc-env=PEN_NOTES_GOOGLE_CLIENT_ID={id}");
        println!("cargo:rustc-env=PEN_NOTES_GOOGLE_CLIENT_SECRET={secret}");
    }
}
