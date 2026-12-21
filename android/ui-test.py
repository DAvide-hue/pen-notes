#!/usr/bin/env python3
"""Pen Notes on the Android emulator: taps, strokes and keys sent with adb, checked on screenshots.

Made for the "PenNotes_Tablet" virtual tablet (2560x1600, density 320, landscape, Gboard) that
android/emulator.sh starts. It WIPES the app's data on that device (pm clear) to start from the
same notebook each time, so it refuses to run on anything but an emulator.

    python3 android/ui-test.py [--no-install]

Installs dist/PenNotes.apk first (unless --no-install). Screenshots of each step go to
dist/ui-test/. Exit code 1 if a check fails. Only Python's standard library is needed.
Holding a hardware keyboard's Backspace, two- and three-finger taps, pinching and the pen's side
button are tried only when adb runs as root (`adb root`, which the emulator allows): they need the
emulator's own keyboard and touchscreen devices.
"""
import math, os, struct, subprocess, sys, time, zlib

PKG = "com.craftanything.pennotes"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ADB = os.path.join(os.environ.get("ANDROID_HOME", os.path.expanduser("~/Library/Android/sdk")), "platform-tools", "adb")
OUT = os.path.join(ROOT, "dist", "ui-test")
# Screen pixels on the PenNotes_Tablet (1 pt = 2 px).
TOOLS = {"hand": 313, "pen": 398, "highlighter": 478, "eraser": 558, "lasso": 638, "text": 717, "ruler": 797, "laser": 878}
TOOL_Y = 177
NEW_PAGE = (2420, 56)
LEFT_PAGE = (400, 300, 1420, 1300)    # page 1 (above the spot where messages show)
RIGHT_PAGE = (1480, 300, 2495, 1470)  # page 2, blank once "+" adds it
GBOARD_DELETE = (2424, 947)
MENU_BG = (0x3A, 0x3A, 0x42)          # the edit menu (dark theme)
results = []


def adb(*args, check=True):
    return subprocess.run([ADB, *args], capture_output=True, check=check).stdout


def sh(cmd):
    return adb("shell", cmd).decode(errors="replace")


class Shot:
    """A raw screenshot (screencap without -p: a small header, then RGBA pixels), saved as PNG."""

    def __init__(self, name):
        data = adb("exec-out", "screencap")
        self.w, self.h = struct.unpack_from("<II", data, 0)
        self.px = data[len(data) - self.w * self.h * 4:]
        os.makedirs(OUT, exist_ok=True)
        rows = b"".join(b"\0" + self.px[y * self.w * 4:(y + 1) * self.w * 4] for y in range(self.h))
        chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
        with open(os.path.join(OUT, name + ".png"), "wb") as f:
            f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", self.w, self.h, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))

    def rgb(self, x, y):
        i = (y * self.w + x) * 4
        return tuple(self.px[i:i + 3])

    def bright(self, x, y, thr=150):
        r, g, b = self.rgb(x, y)
        return (r + g + b) / 3 >= thr

    def count_bright(self, x0, y0, x1, y1, step=4):
        """Bright (ink) pixels, sampled every `step` pixels: a thin line needs a small step."""
        return sum(self.bright(x, y) for y in range(y0, y1, step) for x in range(x0, x1, step))

    def changed(self, other, x0, y0, x1, y1, step=4, thr=40):
        """How many sampled pixels differ clearly from another shot's."""
        n = 0
        for y in range(y0, y1, step):
            for x in range(x0, x1, step):
                a, b = self.rgb(x, y), other.rgb(x, y)
                n += max(abs(a[0] - b[0]), abs(a[1] - b[1]), abs(a[2] - b[2])) > thr
        return n


def check(name, ok, note=""):
    results.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  ({note})" if note else ""), flush=True)


def stylus_tap(x, y):
    sh(f"input stylus motionevent DOWN {x} {y}; input stylus motionevent UP {x} {y}")


def stylus_path(pts, hold=0.0):
    cmd = [f"input stylus motionevent DOWN {pts[0][0]} {pts[0][1]}"]
    cmd += [f"input stylus motionevent MOVE {x} {y}" for x, y in pts[1:]]
    if hold:
        cmd.append(f"sleep {hold}")
    cmd.append(f"input stylus motionevent UP {pts[-1][0]} {pts[-1][1]}")
    sh("; ".join(cmd))


class Raw:
    """The emulator's own touchscreen (needs root): several fingers at once, and a pen with its
    side button, which `input` can't do."""

    def __init__(self):
        self.dev = ""
        for block in sh("getevent -p").split("add device")[1:]:
            if '"virtio_input_multi_touch_1"' in block:
                self.dev = block.split(":", 1)[1].split()[0]
        self.tid = 100

    def ev(self, t, c, v):
        return f"sendevent {self.dev} {t} {c} {v}"

    def at(self, x, y):
        return [self.ev(3, 53, round(x * 32767 / 2559)), self.ev(3, 54, round(y * 32767 / 1599))]

    def lift(self, n):
        cmds = [c for i in range(n) for c in (self.ev(3, 47, i), self.ev(3, 57, -1))]
        self.tid += 10
        return cmds + [self.ev(0, 0, 0)]

    def fingers_tap(self, points, run=True):
        """Fingers coming down together on these points and lifting at once (or, with
        run=False, the commands for it)."""
        cmds = []
        for i, (x, y) in enumerate(points):
            cmds += [self.ev(3, 47, i), self.ev(3, 57, self.tid + i), self.ev(3, 55, 0)] + self.at(x, y) + [self.ev(3, 58, 600)]
        cmds += [self.ev(0, 0, 0), "sleep 0.08"] + self.lift(len(points))
        return sh("; ".join(cmds)) if run else cmds

    def pinch(self, cx, cy, r0, r1, steps=14):
        """Two fingers side by side around (cx, cy), from r0 to r1 pixels from the middle."""
        cmds = []
        for k in range(steps + 1):
            r = r0 + (r1 - r0) * k / steps
            for i, x in enumerate((cx - r, cx + r)):
                start = [self.ev(3, 57, self.tid + i), self.ev(3, 55, 0)] if k == 0 else []
                cmds += [self.ev(3, 47, i)] + start + self.at(x, cy) + [self.ev(3, 58, 600)]
            cmds += [self.ev(0, 0, 0), "sleep 0.02"]
        sh("; ".join(cmds + self.lift(2)))

    def pen(self, pts, button=False, then=()):
        """The pen along these points, with its side button held if `button`; `then`: shell
        commands run right after it lifts, with no pause."""
        cmds = [self.ev(1, 0x14B, 1)] if button else []
        for k, (x, y) in enumerate(pts):
            start = [self.ev(3, 57, self.tid), self.ev(3, 55, 1)] if k == 0 else []
            cmds += [self.ev(3, 47, 0)] + start + self.at(x, y) + [self.ev(3, 58, 700), self.ev(0, 0, 0)]
        cmds += self.lift(1)[:-1] + ([self.ev(1, 0x14B, 0)] if button else []) + [self.ev(0, 0, 0)]
        sh("; ".join(cmds + list(then)))


def tap(x, y):
    sh(f"input touchscreen tap {x} {y}")


def keys(*names):
    sh("input keycombination " + " ".join(names) if len(names) > 1 else "input keyevent " + names[0])
    time.sleep(0.7)


def wobbly(corners, per=12, k=7):
    """A path through the corners, shaken across its direction by up to k pixels."""
    pts = []
    for (ax, ay), (bx, by) in zip(corners, corners[1:]):
        for i in range(per):
            t = i / per
            j = round(k * math.sin(len(pts) * 1.9))
            pts.append((round(ax + (bx - ax) * t) + (j if ax == bx else 0), round(ay + (by - ay) * t) + (j if ay == by else 0)))
    pts.append(corners[-1])
    return pts


def arches(x, base, h, n):
    """Cursive m's and n's: n arches h pixels tall on the baseline, leaning a little, with a
    stroke up into the first and out of the last."""
    w, slant = 0.55 * h, 0.2
    pts = [(x - 0.3 * h, base)]
    for k in range(n):
        for i in range(9):
            t = i / 8
            pts.append((x + (k + t) * w, base - h * math.sin(math.pi * t) ** 0.5))
    pts.append((x + n * w + 0.3 * h, base - 0.4 * h))
    return [(round(px + slant * (base - py)), round(py)) for px, py in pts]


def picked_tool(s):
    """The tool drawn as picked: the one whose background differs from the others'."""
    cols = {t: s.rgb(x - 30, TOOL_Y) for t, x in TOOLS.items()}
    common = max(set(cols.values()), key=list(cols.values()).count)
    odd = [t for t, c in cols.items() if c != common]
    return odd[0] if len(odd) == 1 else None


def rect_edges(s, x0, y0, x1, y1):
    """A drawn box: its top, bottom and right edges (medians) and how much its edges wobble."""
    tops, bottoms, rights = [], [], []
    for x in range(x0 + 80, x1 - 80, 6):
        ys = [y for y in range(y0, y1) if s.bright(x, y)]
        if ys:
            tops.append(min(ys))
            bottoms.append(max(ys))
    for y in range(y0 + 80, y1 - 80, 6):
        xs = [x for x in range(x0, x1) if s.bright(x, y)]
        if xs:
            rights.append(max(xs))
    med = lambda v: sorted(v)[len(v) // 2] if v else -1
    spread = lambda v: max(v) - min(v) if v else 999
    return med(tops), med(bottoms), med(rights), max(spread(tops), spread(bottoms), spread(rights))


def line_rows(s, x0, x1, y0, y1):
    """A drawn line across x0..x1: its middle row in each column it shows in."""
    rows = []
    for x in range(x0, x1, 6):
        ys = [y for y in range(y0, y1) if s.bright(x, y)]
        if ys:
            rows.append((min(ys) + max(ys)) // 2)
    return rows


def menu_items(before, after, x0, y0, x1, y1):
    """The centres of an edit menu's items that showed up between two shots, left to right."""
    hit = [(x, y) for y in range(y0, y1, 2) for x in range(x0, x1, 2)
           if max(abs(a - b) for a, b in zip(after.rgb(x, y), MENU_BG)) <= 3 and before.rgb(x, y) != after.rgb(x, y)]
    if len(hit) < 100:
        return []
    left, right = min(x for x, _ in hit), max(x for x, _ in hit)
    top, bottom = min(y for _, y in hit), max(y for _, y in hit)
    # The thin lines between items, on a row above the letters.
    row, seps, x = top + 20, [], left + 12
    while x < right - 12:
        if after.rgb(x, row)[0] > MENU_BG[0] + 20:
            seps.append(x)
            x += 8
        else:
            x += 1
    bounds = [left] + seps + [right]
    return [((a + b) // 2, (top + bottom) // 2) for a, b in zip(bounds, bounds[1:])]


def main():
    if sh("getprop ro.kernel.qemu").strip() != "1":
        sys.exit("Not an emulator: this test wipes the app's data, so it only runs on one.")
    if "--no-install" not in sys.argv:
        adb("install", "-r", os.path.join(ROOT, "dist", "PenNotes.apk"))
    sh(f"pm clear {PKG}")
    adb("logcat", "-c")
    sh(f"am start -W -n {PKG}/android.app.NativeActivity")
    time.sleep(3)
    s = Shot("00-start")
    if (s.w, s.h) != (2560, 1600):
        sys.exit(f"Screen is {s.w}x{s.h}: use the PenNotes_Tablet emulator in landscape.")
    pid = sh(f"pidof {PKG}").strip()
    keys("KEYCODE_ESCAPE")  # closes the welcome tour
    check("the welcome tour closes with Escape", Shot("01-tour-closed").changed(s, 900, 500, 1700, 1100) > 50)

    # One stylus tap picks a tool (it used to take several).
    for tool in ["highlighter", "eraser", "lasso", "pen"]:
        stylus_tap(TOOLS[tool], TOOL_Y)
        time.sleep(0.5)
        got = picked_tool(Shot(f"02-tool-{tool}"))
        check(f"one stylus tap picks the {tool}", got == tool, f"picked: {got}")
    # A pen tap that slides a little is still a tap (some pens, TCL's T-Pen say, touch the
    # screen a moment before the tip lands): 24 px = 12 pt, past egui's own 6.
    for tool in ["eraser", "pen"]:
        x = TOOLS[tool]
        sh(f"input stylus swipe {x - 12} {TOOL_Y - 3} {x + 12} {TOOL_Y + 3} 150")
        time.sleep(0.5)
        got = picked_tool(Shot(f"02-slide-{tool}"))
        check(f"a stylus tap that slides 12 pt picks the {tool}", got == tool, f"picked: {got}")

    # A new blank page on the right.
    tap(*NEW_PAGE)
    time.sleep(1)
    blank = Shot("03-new-page").count_bright(*RIGHT_PAGE)
    check("+ adds a blank page", blank < 30, f"{blank} bright samples")

    # A rough rectangle, held at the end, becomes a clean one.
    stylus_path(wobbly([(1700, 500), (2200, 500), (2200, 840), (1700, 840), (1702, 505)]), hold=1.0)
    time.sleep(0.8)
    s = Shot("04-rectangle")
    top, bottom, right, spread = rect_edges(s, 1620, 420, 2300, 920)
    check("a rough rectangle held still turns clean", spread <= 6 and top > 0, f"edge wobble {spread} px (drawn with ±7)")

    # A finger tap on its edge selects it: a handle appears on the right side, and the menu.
    cy, cx = (top + bottom) // 2, right - 2
    before = (s.bright(cx + 7, cy), s.bright(cx - 7, cy))
    tap((1700 + 2200) // 2, top + 2)
    time.sleep(0.8)
    s2 = Shot("05-selected")
    check("a finger tap selects the shape (handles, no lasso)", before == (False, False) and s2.bright(cx + 7, cy) and s2.bright(cx - 7, cy))
    items = menu_items(s, s2, 1400, top - 160, 2500, top)
    check("the edit menu shows above it", len(items) == 5, f"{len(items)} items")

    # Dragging that handle makes only this shape wider; Ctrl+Z puts it back.
    sh(f"input touchscreen swipe {cx} {cy} {cx + 180} {cy} 700")
    time.sleep(0.6)
    tap(1980, 1300)  # an empty spot: deselects
    time.sleep(0.8)
    _, _, right2, _ = rect_edges(Shot("06-wider"), 1620, 420, 2480, 920)
    check("dragging a handle with a finger reshapes it", abs(right2 - right - 180) <= 20, f"right edge {right} -> {right2}")
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
    _, _, right3, _ = rect_edges(Shot("07-undone"), 1620, 420, 2480, 920)
    check("Ctrl+Z undoes it", abs(right3 - right) <= 4, f"right edge {right3}")

    # A shaky line, held, turns straight.
    stylus_path(wobbly([(1600, 1050), (2100, 1050)], per=30, k=6), hold=1.0)
    time.sleep(0.8)
    s = Shot("08-line")
    rows = line_rows(s, 1640, 2060, 990, 1110)
    check("a shaky line held still turns straight", rows and max(rows) - min(rows) <= 4, f"rows {min(rows or [0])}..{max(rows or [0])}")
    ends = [x for x in range(1560, 2160) if s.bright(x, 1050)]
    line_right = max(ends) if ends else 2100

    # The lasso around only the left end of the line takes all of it.
    stylus_tap(TOOLS["lasso"], TOOL_Y)
    time.sleep(0.4)
    loop = [(round(1680 + 70 * math.cos(a / 24 * 2 * math.pi)), round(1050 + 70 * math.sin(a / 24 * 2 * math.pi))) for a in range(25)]
    stylus_path(loop)
    time.sleep(0.8)
    s2 = Shot("09-lasso")
    end_handle = s2.bright(line_right - 2, 1050 - 7) and s2.bright(line_right - 2, 1050 + 7)
    check("a lasso around part of a line selects the whole line", end_handle and not s.bright(line_right - 2, 1043))
    items = menu_items(s, s2, 1400, 850, 2500, 1045)

    # Copy from the touch menu, then touch and hold an empty spot: Paste puts it there.
    if len(items) == 5:
        tap(*items[1])  # Cut | Copy | Duplicate | Delete | Save as symbol
        time.sleep(0.6)
    keys("KEYCODE_ESCAPE")
    s = Shot("10-copied")
    sh("input touchscreen swipe 2200 1300 2200 1300 900")
    time.sleep(0.8)
    s2 = Shot("11-paste-menu")
    items2 = menu_items(s, s2, 1700, 1100, 2500, 1300)
    check("touch and hold on the page shows Paste", len(items2) == 2, f"{len(items2)} items")
    if items2:
        tap(*items2[0])
        time.sleep(0.6)
    keys("KEYCODE_ESCAPE")
    pasted = Shot("12-pasted").count_bright(1980, 1285, 2420, 1316, step=2)
    check("Copy and Paste by touch put the line where the page was held", len(items) == 5 and pasted > 30, f"{pasted} bright samples")

    # Keyboard: Ctrl+C / Ctrl+V on the right page paste there (not on the left page), Ctrl+Z.
    tap(1850, 1050)
    time.sleep(0.6)
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_C")
    keys("KEYCODE_ESCAPE")
    time.sleep(3)  # the "Copied" message goes
    s = Shot("13-before-ctrl-v")
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_V")
    keys("KEYCODE_ESCAPE")
    s2 = Shot("14-ctrl-v")
    band = s2.count_bright(1700, 1075, 2050, 1106, step=2)
    check("Ctrl+C then Ctrl+V pastes a copy just below, on the same page", s.count_bright(1700, 1075, 2050, 1106, step=2) == 0 and band > 20 and s2.changed(s, *LEFT_PAGE) < 10, f"{band} bright samples")
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
    check("Ctrl+Z takes the pasted copy away", Shot("15-ctrl-z").count_bright(1700, 1075, 2050, 1106, step=2) == 0)

    # Ctrl+A selects all of the page in view, Delete deletes it, Ctrl+Z brings it back.
    ink = s.count_bright(*LEFT_PAGE)
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_A")
    check("Ctrl+A selects everything on the page", Shot("16-ctrl-a").changed(s, *LEFT_PAGE) > 100)
    keys("KEYCODE_FORWARD_DEL")
    left = Shot("17-deleted").count_bright(*LEFT_PAGE)
    check("Delete deletes the selection", left < ink // 4, f"{ink} -> {left} bright samples")
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
    keys("KEYCODE_ESCAPE")
    check("Ctrl+Z brings it all back", Shot("18-restored").changed(s, *LEFT_PAGE) < 10)

    # Typing: a text box, keys from a hardware keyboard, and the on-screen Delete key held down.
    stylus_tap(TOOLS["text"], TOOL_Y)
    time.sleep(0.5)
    stylus_tap(1600, 1420)
    time.sleep(2)
    area = (1470, 230, 2500, 750)
    t0 = Shot("19-text-box")
    sh("input text abcdefghijklmnopqrstuvwxyz")
    time.sleep(1)
    typed = Shot("20-typed").changed(t0, *area, step=2)
    check("a hardware keyboard types into the text box", typed > 150, f"{typed} changed samples")
    if Shot("21-keyboard").bright(1280, 1560, thr=200):
        sh(f"input touchscreen swipe {GBOARD_DELETE[0]} {GBOARD_DELETE[1]} {GBOARD_DELETE[0]} {GBOARD_DELETE[1]} 3000")
        time.sleep(1)
        left = Shot("22-held-delete").changed(t0, *area, step=2)
        check("holding the on-screen Delete key deletes until let go", left < 40, f"{left} changed samples left")
    else:
        check("the on-screen keyboard shows", False)
    if sh("id -u").strip() == "0":
        dev = ""
        for block in sh("getevent -p").split("add device")[1:]:
            if "qwerty" in block:
                dev = block.split(":", 1)[1].split()[0]
        sh("input text abcdefghijklmnopqrstuvwxyz")
        time.sleep(1)
        sh(f"sendevent {dev} 1 14 1; sendevent {dev} 0 0 0; sleep 2.5; sendevent {dev} 1 14 0; sendevent {dev} 0 0 0")
        time.sleep(1)
        left = Shot("23-held-backspace").changed(t0, *area, step=2)
        check("holding a hardware Backspace deletes until let go", left < 40, f"{left} changed samples left")
    else:
        print("SKIP holding a hardware Backspace (needs `adb root`)")
    stylus_tap(1000, 600)  # the pen elsewhere ends the typing
    time.sleep(1)

    # Two fingers tapping undo, three redo; the pen with its side button held erases.
    if sh("id -u").strip() == "0":
        raw = Raw()
        stylus_tap(TOOLS["pen"], TOOL_Y)
        time.sleep(0.8)
        area = (1550, 1270, 2350, 1335)
        line = [(x, 1300) for x in range(1600, 2301, 50)]
        before = Shot("24-before-line")
        raw.pen(line)
        time.sleep(0.8)
        drawn = Shot("25-line")
        check("a pen line through the touchscreen device", drawn.changed(before, *area, step=2) > 40)
        raw.fingers_tap([(700, 700), (900, 700)])
        time.sleep(1.6)
        undone = Shot("26-two-finger-tap").changed(before, *area, step=2)
        check("a two-finger tap undoes", undone < 10, f"{undone} changed samples left")
        raw.fingers_tap([(700, 700), (850, 700), (1000, 700)])
        time.sleep(1.6)
        redone = Shot("27-three-finger-tap").changed(drawn, *area, step=2)
        check("a three-finger tap redoes", redone < 10, f"{redone} samples differ from the line")
        raw.pen(line, button=True)
        time.sleep(0.8)
        s = Shot("28-side-button")
        left = s.changed(before, *area, step=2)
        check("the pen with its side button held erases", left < 10, f"{left} changed samples left")
        check("then the pen tool is back", picked_tool(s) == "pen", f"picked: {picked_tool(s)}")
        # A hand resting on the screen while writing: fingers landing as the pen lifts neither
        # undo with a two-finger tap nor scroll the page; a moment later they do again.
        before = Shot("29a-before-palm")
        raw.pen(line, then=raw.fingers_tap([(700, 700), (900, 700)], run=False))
        time.sleep(1.2)
        kept = Shot("29b-palm-tap").changed(before, *area, step=2)
        check("a two-finger touch as the pen lifts doesn't undo the line", kept > 40, f"{kept} changed samples")
        raw.pen([(x, 1250) for x in range(1600, 2301, 50)], then=["input touchscreen swipe 1000 900 1000 500 300"])
        time.sleep(1.2)
        s = Shot("29c-palm-swipe")
        still = s.changed(before, *area, step=2)
        check("a finger sliding as the pen lifts doesn't scroll", still > 40, f"{still} changed samples where the lines are")
        sh("input touchscreen swipe 1000 900 1000 700 300")
        time.sleep(1.2)
        moved = Shot("29d-swipe-later").changed(s, 200, 300, 2500, 1450, step=8)
        check("a moment later a finger scrolls again", moved > 100, f"{moved} changed samples")
        sh("input touchscreen swipe 1000 700 1000 900 300")
        time.sleep(1.2)
        # Pinching zooms in "pen only" mode too (on since the first stylus tap), around the
        # point between the fingers, and pinching back undoes it.
        page = (200, 300, 2500, 1450)
        before = Shot("29-before-pinch")
        raw.pinch(900, 800, 80, 240)
        time.sleep(0.8)
        zoomed = Shot("30-pinched-out").changed(before, *page, step=8)
        check("two fingers moving apart zoom in, in pen-only mode", zoomed > 300, f"{zoomed} changed samples")
        raw.pinch(900, 800, 240, 80)
        time.sleep(0.8)
        back = Shot("31-pinched-in").changed(before, *page, step=8)
        check("and moving together zoom back out", back < 40, f"{back} samples differ from before")
    else:
        print("SKIP two- and three-finger taps, pinching and the pen's side button (need `adb root`)")

    # Scribble to erase, on the strip of the right page above the rectangle: a word scribbled
    # out goes, all of it; an "mm" written across a line and a zig-zag spring along its line stay.
    stylus_tap(TOOLS["pen"], TOOL_Y)
    time.sleep(0.5)
    word = (1500, 380, 1700, 470)
    stylus_path(arches(1530, 440, 24, 5))
    time.sleep(0.8)
    written = Shot("32-word").count_bright(*word, step=2)
    passes = []
    for k in range(9):
        y = 402 + k * 5
        passes += [(1515, y), (1555, y + 2), (1595, y + 1), (1628, y + 3)][:: 1 if k % 2 == 0 else -1]
    stylus_path(passes)
    time.sleep(2)
    left = Shot("33-scribbled-out").count_bright(*word, step=2)
    check("scribbling over a word erases all of it", written > 40 and left == 0, f"{written} -> {left} bright samples")
    stylus_path([(1790, 428), (1990, 428)])
    stylus_path(arches(1810, 440, 24, 6))
    time.sleep(0.3)
    m_box = (1770, 380, 2010, 470)
    s = Shot("34-mm-across-a-line")
    time.sleep(2)
    kept = Shot("35-mm-kept").changed(s, *m_box, step=2)
    check("an mm written across a line stays", s.count_bright(*m_box, step=2) > 60 and kept < 5, f"{kept} samples changed")
    stylus_path([(2060, 420), (2470, 420)])
    spring = [(2080, 420)] + [(2100 + 40 * k, 420 + (-24 if k % 2 == 0 else 24)) for k in range(9)] + [(2440, 420)]
    stylus_path(spring)
    time.sleep(0.3)
    sp_box = (2050, 380, 2490, 460)
    s = Shot("36-spring")
    time.sleep(2)
    kept = Shot("37-spring-kept").changed(s, *sp_box, step=2)
    check("a zig-zag spring along a line stays", s.count_bright(*sp_box, step=2) > 60 and kept < 5, f"{kept} samples changed")

    # Idle: no redrawing in a loop, and no crash.
    time.sleep(3)
    out = sh(f"top -b -n 2 -d 2 -p {pid} -o %CPU").split()
    nums = [float(v) for v in out if v.replace(".", "", 1).isdigit()]
    cpu = nums[-1] if nums else -1.0  # the second sample
    check("idle CPU under 5%", 0 <= cpu < 5, f"{cpu}%")
    log = adb("logcat", "-d").decode(errors="replace")
    crashed = [l for l in log.splitlines() if "panicked" in l or ("FATAL" in l and PKG in l)]
    check("no crash, same process all along", not crashed and sh(f"pidof {PKG}").strip() == pid, crashed[0] if crashed else "")

    failed = [n for n, ok in results if not ok]
    print(f"\n{len(results) - len(failed)}/{len(results)} passed. Screenshots: {OUT}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
