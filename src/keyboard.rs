//! Android's on-screen keyboard, kept in step with the text box being typed in.
//!
//! An app without Java code only gets single key presses from Android's keyboard: no "è", no words
//! picked from the suggestions, no swipe typing or dictation. So on Android a small Java helper
//! (android/java/com/craftanything/pennotes/TextInput.java) holds a hidden text field for the
//! keyboard to type into. Each frame, `Keyboard::before` turns what the keyboard did there into
//! egui events for the text box that has the focus, and `Keyboard::after` tells the helper about
//! changes made on the app's side (a hardware keyboard, a button, a tap that moved the cursor).
//! Text boxes take part by calling [`note`] after they're shown.
//!
//! On other systems, and if the helper can't be loaded, nothing changes: typing goes through
//! egui as usual.

use egui::{Context, Id};

/// What kind of text box is being typed in: the keyboard adapts its Enter key, suggestions and
/// capitals.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Several lines (Enter starts a new line).
    Lines,
    /// One line (Enter is "done").
    Line,
    /// A password or secret key: no suggestions, nothing learned.
    Secret,
}

impl Kind {
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn code(self) -> i32 {
        match self {
            Kind::Lines => 0,
            Kind::Line => 1,
            Kind::Secret => 2,
        }
    }
}

/// The text box with the keyboard focus this frame, as it reported itself.
#[derive(Clone)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct Focused {
    id: Id,
    text: String,
    kind: Kind,
    tapped: bool,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const NOTE: &str = "keyboard-focused-text";

/// Each text box calls this right after it's shown, with its text: the one with the keyboard
/// focus is mirrored by Android's keyboard.
#[cfg_attr(not(target_os = "android"), allow(unused_variables))]
pub fn note(ctx: &Context, resp: &egui::Response, text: &str, kind: Kind) {
    #[cfg(target_os = "android")]
    if resp.has_focus() {
        let f = Focused { id: resp.id, text: text.to_owned(), kind, tapped: resp.clicked() };
        ctx.data_mut(|d| d.insert_temp(Id::unique(NOTE), Some(f)));
    }
}

/// Keeps the keyboard and the focused text box in step (see the module notes).
#[derive(Default)]
pub struct Keyboard {
    #[cfg(target_os = "android")]
    session: Option<Session>,
    #[cfg(target_os = "android")]
    next: i32,
    /// The Java helper couldn't be loaded: leave typing to egui.
    #[cfg(target_os = "android")]
    unavailable: bool,
}

#[cfg(target_os = "android")]
struct Session {
    /// The text box.
    id: Id,
    kind: Kind,
    /// This session's number on the Java side.
    java: i32,
    /// The keyboard's last change seen, and its Enter presses on a one-line box.
    version: i32,
    enters: i32,
    /// The text as the keyboard holds it.
    text: String,
    /// Where the text box's cursor should be at the end of this frame (characters, in order).
    expect: (usize, usize),
    /// A selection to give the text box next frame (after this frame's edit lands).
    pending: Option<(usize, usize)>,
}

impl Keyboard {
    /// At the start of a frame: what the keyboard typed becomes events for the focused text box.
    #[cfg_attr(not(target_os = "android"), allow(unused_variables))]
    pub fn before(&mut self, ctx: &Context) {
        #[cfg(target_os = "android")]
        {
            let Some(s) = self.session.as_mut() else { return };
            if ctx.memory(|m| m.focused()) != Some(s.id) {
                return;
            }
            if let Some((a, b)) = s.pending.take() {
                set_cursor(ctx, s.id, a, b);
                s.expect = ordered(a, b);
            }
            if !crate::android_keyboard::wakes() {
                // No wake-up call from Java: look again soon.
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            let Some(typed) = crate::android_keyboard::poll(s.java, s.version) else { return };
            let sel = (char_index(&typed.text, typed.sel.0), char_index(&typed.text, typed.sel.1));
            let mut events = Vec::new();
            match edit_between(&s.text, &typed.text) {
                None => {
                    set_cursor(ctx, s.id, sel.0, sel.1);
                    s.expect = ordered(sel.0, sel.1);
                }
                Some((from, to, insert)) => {
                    set_cursor(ctx, s.id, from, to);
                    events.push(match insert.as_str() {
                        "" => key(egui::Key::Backspace),
                        "\n" => key(egui::Key::Enter),
                        _ => egui::Event::Paste(insert.clone()),
                    });
                    let at = from + insert.chars().count();
                    s.expect = (at, at);
                    if ordered(sel.0, sel.1) != (at, at) {
                        s.pending = Some(sel);
                    }
                }
            }
            for _ in s.enters..typed.enters {
                events.push(key(egui::Key::Enter));
            }
            s.version = typed.version;
            s.enters = typed.enters;
            s.text = typed.text;
            if !events.is_empty() {
                ctx.input_mut(|i| i.events.extend(events));
            }
        }
    }

    /// At the end of a frame: start, update or end the keyboard's session for the focused text box.
    #[cfg_attr(not(target_os = "android"), allow(unused_variables))]
    pub fn after(&mut self, ctx: &Context) {
        #[cfg(target_os = "android")]
        {
            let focused = ctx.data_mut(|d| d.remove_temp::<Option<Focused>>(Id::unique(NOTE))).flatten();
            if self.unavailable {
                return;
            }
            let Some(f) = focused else {
                if let Some(s) = self.session.take() {
                    crate::android_keyboard::stop(s.java);
                }
                return;
            };
            let cursor = egui::TextEdit::load_state(ctx, f.id)
                .and_then(|st| st.cursor.char_range())
                .map(|r| ordered(r.secondary.index.0, r.primary.index.0))
                .unwrap_or_else(|| {
                    let n = f.text.chars().count();
                    (n, n)
                });
            match self.session.as_mut() {
                Some(s) if s.id == f.id && s.kind == f.kind => {
                    if f.text != s.text || (s.pending.is_none() && cursor != s.expect) {
                        // Changed on the app's side.
                        let (a, b) = (utf16_index(&f.text, cursor.0), utf16_index(&f.text, cursor.1));
                        crate::android_keyboard::set(s.java, s.version, &f.text, a, b);
                        s.text = f.text;
                        s.expect = cursor;
                        s.pending = None;
                    }
                    if f.tapped {
                        crate::android_keyboard::show(s.java);
                    }
                }
                _ => {
                    if let Some(s) = self.session.take() {
                        crate::android_keyboard::stop(s.java);
                    }
                    self.next += 1;
                    let java = self.next;
                    let (a, b) = (utf16_index(&f.text, cursor.0), utf16_index(&f.text, cursor.1));
                    if crate::android_keyboard::start(ctx, java, &f.text, a, b, f.kind.code()) {
                        self.session = Some(Session {
                            id: f.id,
                            kind: f.kind,
                            java,
                            version: 0,
                            enters: 0,
                            text: f.text,
                            expect: cursor,
                            pending: None,
                        });
                    } else {
                        self.unavailable = true;
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

#[cfg(target_os = "android")]
fn set_cursor(ctx: &Context, id: Id, a: usize, b: usize) {
    use egui::text::{CCursor, CCursorRange};
    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
        let (a, b) = ordered(a, b);
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
        st.store(ctx, id);
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn ordered(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// The one edit that turns `old` into `new`: replace characters `from..to` of `old` with
/// `insert`. None if they're the same.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn edit_between(old: &str, new: &str) -> Option<(usize, usize, String)> {
    if old == new {
        return None;
    }
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let mut start = 0;
    while start < o.len() && start < n.len() && o[start] == n[start] {
        start += 1;
    }
    let mut end = 0;
    while end < o.len() - start && end < n.len() - start && o[o.len() - 1 - end] == n[n.len() - 1 - end] {
        end += 1;
    }
    Some((start, o.len() - end, n[start..n.len() - end].iter().collect()))
}

/// Java counts text in UTF-16 units, egui in characters.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn char_index(text: &str, utf16: i32) -> usize {
    let mut units = 0;
    let mut chars = 0;
    for c in text.chars() {
        if units >= utf16.max(0) as usize {
            break;
        }
        units += c.len_utf16();
        chars += 1;
    }
    chars
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn utf16_index(text: &str, chars: usize) -> i32 {
    text.chars().take(chars).map(char::len_utf16).sum::<usize>() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_found() {
        assert_eq!(edit_between("ciao", "ciao"), None);
        assert_eq!(edit_between("", "è"), Some((0, 0, "è".into())));
        assert_eq!(edit_between("perch", "perché"), Some((5, 5, "é".into())));
        // An autocorrection: "teh " becomes "the ".
        assert_eq!(edit_between("teh ", "the "), Some((1, 3, "he".into())));
        assert_eq!(edit_between("città", "citt"), Some((4, 5, String::new())));
        assert_eq!(edit_between("a\nb", "a\n\nb"), Some((2, 2, "\n".into())));
        assert_eq!(edit_between("tutto", ""), Some((0, 5, String::new())));
    }

    #[test]
    fn positions_go_between_java_and_egui() {
        let t = "è😀a";
        // "è" is one unit, the emoji two.
        assert_eq!(char_index(t, 0), 0);
        assert_eq!(char_index(t, 1), 1);
        assert_eq!(char_index(t, 3), 2);
        assert_eq!(char_index(t, 4), 3);
        assert_eq!(char_index(t, 99), 3);
        assert_eq!(utf16_index(t, 2), 3);
        assert_eq!(utf16_index(t, 3), 4);
        for i in 0..=3 {
            assert_eq!(char_index(t, utf16_index(t, i)), i);
        }
    }
}
