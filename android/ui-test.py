#!/usr/bin/env python3
"""Pen Notes on the Android emulator: taps, strokes and keys sent with adb, checked on screenshots.

Made for the "PenNotes_Tablet" virtual tablet (2560x1600, density 320, landscape, Gboard) that
android/emulator.sh starts. It WIPES the app's data on that device (pm clear) to start from the
same notebook each time, so it refuses to run on anything but an emulator.

    python3 android/ui-test.py [--no-install] [--only first|writing|layout|tidy|shelf]

"first" is the first start and how many taps the everyday things take, "writing" the page (ink,
selection, typing, erasing), "layout" what is around it (the pen case, the page numbers, the
tabs), "tidy" tidying what is selected, "shelf" the notebooks and folders. All but "first" and "tidy" begin with the notebooks of
android/ui-test-library.json. Installs dist/PenNotes.apk first (unless --no-install). Screenshots
of each step go to dist/ui-test/. Exit code 1 if a check fails. Only Python's standard library is
needed. It makes adb run as root (the emulator allows it), to put those notebooks in place and for
what `input` can't do: several fingers, the pen's side button, a key held down.
"""
import base64, math, os, struct, subprocess, sys, time, zlib

PKG = "com.craftanything.pennotes"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ADB = os.path.join(os.environ.get("ANDROID_HOME", os.path.expanduser("~/Library/Android/sdk")), "platform-tools", "adb")
OUT = os.path.join(ROOT, "dist", "ui-test")
# Screen pixels on the PenNotes_Tablet (1 pt = 2 px).
SLOTS = ["pen", "blue", "red", "highlighter", "eraser", "lasso", "more"]  # the case, from the top
TOOLS = {name: (52, 140 + 96 * i) for i, name in enumerate(SLOTS)}
PICKED_X = (120, 134)                 # only what is picked sticks out this far
STRIP_X = 2512                        # the page numbers, down the right edge
NEW_PAGE = (STRIP_X, 1432)            # above Android's taskbar
FIRST_TAB = (190, 46)
TEXT_ROW = (290, 828)                 # "Text" behind the case's three dots
LEFT_PAGE = (330, 300, 1270, 1300)    # page 1, right of its margin (above where messages show)
RIGHT_PAGE = (1450, 300, 2395, 1470)  # page 2, blank once "+" adds it
GBOARD_DELETE = (2424, 947)
MENU_BG = (0x34, 0x46, 0x6F)          # the edit menu (`bubble` in theme.rs, dark)
results = []
taps = [0]                            # how many taps so far, by finger or pen
restarts = []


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
    taps[0] += 1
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

    def together(self, evs):
        """One command that sends all these events: a `sendevent` each takes long enough on a busy
        computer for a hand to seem to land well after the pen."""
        data = b"".join(struct.pack("<qqHHi", 0, 0, *map(int, e.split()[2:])) for e in evs)
        return f"echo {base64.b64encode(data).decode()} | base64 -d > {self.dev}"

    def lift(self, n):
        evs = [e for i in range(n) for e in (self.ev(3, 47, i), self.ev(3, 57, -1))]
        self.tid += 10
        return [self.together(evs + [self.ev(0, 0, 0)])]

    def fingers_tap(self, points, run=True):
        """Fingers coming down together on these points and lifting at once (or, with
        run=False, the commands for it)."""
        evs = []
        for i, (x, y) in enumerate(points):
            evs += [self.ev(3, 47, i), self.ev(3, 57, self.tid + i), self.ev(3, 55, 0)] + self.at(x, y) + [self.ev(3, 58, 600)]
        cmds = [self.together(evs + [self.ev(0, 0, 0)]), "sleep 0.08"] + self.lift(len(points))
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
        cmds += self.lift(1) + ([self.ev(1, 0x14B, 0), self.ev(0, 0, 0)] if button else [])
        sh("; ".join(cmds + list(then)))


    def hold_and_pen(self, finger, pts, finger_first=False):
        """A finger stays on `finger` while the pen writes along `pts`; then both lift, the
        finger first if `finger_first`."""
        touch = [self.ev(3, 47, 0), self.ev(3, 57, self.tid), self.ev(3, 55, 0)] + self.at(*finger) + [self.ev(3, 58, 600), self.ev(0, 0, 0), "sleep 0.15"]
        pen = []
        for k, (x, y) in enumerate(pts):
            start = [self.ev(3, 57, self.tid + 1), self.ev(3, 55, 1)] if k == 0 else []
            pen += [self.ev(3, 47, 1)] + start + self.at(x, y) + [self.ev(3, 58, 700), self.ev(0, 0, 0)]
            if finger_first and k == len(pts) - 2:
                pen += [self.ev(3, 47, 0), self.ev(3, 57, -1), self.ev(0, 0, 0), "sleep 0.1"]
        up = lambda slot: [self.ev(3, 47, slot), self.ev(3, 57, -1), self.ev(0, 0, 0)]
        self.tid += 10
        sh("; ".join(touch + pen + up(1) + ([] if finger_first else ["sleep 0.1"] + up(0))))


def tap(x, y):
    taps[0] += 1
    sh(f"input touchscreen tap {x} {y}")


def keys(*names):
    sh("input keycombination " + " ".join(names) if len(names) > 1 else "input keyevent " + names[0])
    time.sleep(0.7)


def restart():
    """Closes the app for good and opens it again."""
    keys("KEYCODE_HOME")
    time.sleep(1)
    sh(f"am force-stop {PKG}")
    sh(f"am start -W -n {PKG}/android.app.NativeActivity")
    time.sleep(3)
    restarts.append(1)
    return Shot(f"39-opened-again-{len(restarts)}")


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


def page_number(i):
    """Where the number of the page `i` (from 0) is on the strip, while it isn't scrolled."""
    return STRIP_X, 131 + 62 * i


def picked_tool(s):
    """The tool that sticks out of the case."""
    desk = s.rgb(146, 1400)
    out = [n for n, (_, y) in TOOLS.items()
           if sum(max(abs(a - b) for a, b in zip(s.rgb(x, yy), desk)) > 40 for x in range(*PICKED_X, 2) for yy in range(y - 24, y + 25, 2)) > 3]
    return out[0] if len(out) == 1 else None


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


def fresh_start(name, notebooks=True):
    """The app as just installed, or with the test's notebooks (then the tour, two cards of it
    after an update, is closed). Gives the first screen."""
    # (Cleared while it's open, Android would also kill the start that follows.)
    sh(f"am force-stop {PKG}")
    time.sleep(1)
    sh(f"pm clear {PKG}")
    time.sleep(1)
    adb("logcat", "-c")
    if notebooks:
        adb("push", os.path.join(ROOT, "android", "ui-test-library.json"), "/data/local/tmp/library.json")
        files = f"/data/data/{PKG}/files"
        sh(f"mkdir -p {files}/pen-notes; cp /data/local/tmp/library.json {files}/pen-notes/; chown -R $(stat -c %u:%g /data/data/{PKG}) {files}; restorecon -R {files}")
    sh(f"am start -W -n {PKG}/android.app.NativeActivity")
    time.sleep(3)
    s = Shot(name)
    if notebooks:
        keys("KEYCODE_ESCAPE")
    return s


def no_crash(pid):
    log = adb("logcat", "-d").decode(errors="replace")
    crashed = [l for l in log.splitlines() if "panicked" in l or ("FATAL" in l and PKG in l)]
    check("no crash, same process all along", not crashed and sh(f"pidof {PKG}").strip() == pid, crashed[0] if crashed else "")


def tidying():
    """Two crooked lines of writing: only the one circled with the lasso is tidied."""
    fresh_start("90-tidy-tour", notebooks=False)
    pid = sh(f"pidof {PKG}").strip()
    keys("KEYCODE_ESCAPE")
    time.sleep(0.6)
    words = [450, 650, 850]
    for base in (520, 760):
        for x0 in words:
            stylus_path([(x0 + 6 * i, round(base + 0.07 * (x0 + 6 * i - words[0]) - 20 * (1 + math.sin(i * 0.9)))) for i in range(24)])
    time.sleep(0.8)

    def low(s, base):
        """The lowest point of each word of a line."""
        return [max((y for y in range(base - 70, base + 70) for x in range(x0 - 4, x0 + 146, 2) if s.bright(x, y)), default=0) for x0 in words]

    before = Shot("91-crooked")
    stylus_tap(*TOOLS["lasso"])
    time.sleep(0.4)
    corners = [(400, 660), (1040, 660), (1040, 860), (400, 860), (400, 660)]
    stylus_path([(ax + (bx - ax) * i // 12, ay + (by - ay) * i // 12) for (ax, ay), (bx, by) in zip(corners, corners[1:]) for i in range(12)])
    time.sleep(0.8)
    s = Shot("92-circled")
    items = menu_items(before, s, 230, 560, 1700, 1000)
    check("writing circled with the lasso can be tidied", len(items) == 7, f"{len(items)} items")
    if len(items) == 7:
        tap(*items[4])  # Cut | Copy | Duplicate | Colour | Tidy | Save as symbol | Delete
        time.sleep(1)
        keys("KEYCODE_ESCAPE")
        s = Shot("93-tidied")
        was, now = low(before, 760), low(s, 760)
        check("the circled line is level", max(was) - min(was) > 15 and max(now) - min(now) <= 5, f"{was} -> {now}")
        check("the other line stays as it was", low(s, 520) == low(before, 520), f"{low(s, 520)}")
        keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
        back = low(Shot("94-undone"), 760)
        check("one undo puts it back", max(abs(a - b) for a, b in zip(back, was)) <= 1, f"{back}")
    check("no crash, same process all along (tidy)", sh(f"pidof {PKG}").strip() == pid)


def main():
    if sh("getprop ro.kernel.qemu").strip() != "1":
        sys.exit("Not an emulator: this test wipes the app's data, so it only runs on one.")
    if "--no-install" not in sys.argv:
        adb("install", "-r", os.path.join(ROOT, "dist", "PenNotes.apk"))
    adb("root")
    adb("wait-for-device")
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else ""
    for name, part in [("first", first), ("writing", writing), ("layout", layout), ("tidy", tidying), ("shelf", shelf)]:
        if only in ("", name):
            part()
    failed = [n for n, ok in results if not ok]
    print(f"\n{len(results) - len(failed)}/{len(results)} passed. Screenshots: {OUT}")
    sys.exit(1 if failed else 0)


def first():
    """Somebody new; and the taps that the everyday things take."""
    tour = fresh_start("70-tour", notebooks=False)
    pid = sh(f"pidof {PKG}").strip()
    keys("KEYCODE_ESCAPE")
    s = Shot("71-ready-page")
    check("the first start: the tour, over a ruled page ready to write on", tour.changed(s, 800, 400, 1700, 1100) > 1000 and s.count_bright(*LEFT_PAGE) < 30)

    line = lambda y: stylus_path([(x, y) for x in range(400, 1201, 50)])
    def ink(s, y):
        """What colour the line at this height is."""
        px = [s.rgb(x, y + d) for x in range(420, 1180, 20) for d in range(-4, 5, 2)]
        r, g, b = max(px, key=sum)
        return "white" if min(r, g, b) > 150 else "blue" if b > r + 60 and b > 120 else "yellow" if r > 60 and b < r - 30 else f"{(r, g, b)}"
    raw = Raw()
    n0 = taps[0]
    line(500)
    tap(*TOOLS["blue"])
    line(560)
    tap(*TOOLS["pen"])
    line(620)
    n1 = taps[0]
    raw.hold_and_pen(TOOLS["blue"], [(x, 680) for x in range(400, 1201, 50)])
    line(740)
    raw.hold_and_pen(TOOLS["highlighter"], [(x, 860) for x in range(400, 1201, 50)])
    line(980)
    n2 = taps[0]
    time.sleep(1)
    s = Shot("72-pens")
    got = [ink(s, y) for y in (500, 560, 620, 680, 740)]
    check("another pen and back: 2 taps, or none but holding it", n1 - n0 == 2 and n2 == n1 and got == ["white", "blue", "white", "blue", "white"], ", ".join(got))
    got = [ink(s, y) for y in (860, 980)]
    check("a highlight and back to the pen: only holding", n2 == n1 and got == ["yellow", "white"], ", ".join(got))

    n0 = taps[0]
    tap(412, 46)
    time.sleep(1)
    line(500)
    time.sleep(0.8)
    s2 = Shot("73-new-notebook")
    check("a new notebook, written in: 1 tap", taps[0] - n0 == 1 and ink(s2, 500) == "white" and s2.changed(s, *LEFT_PAGE) > 100)
    n0 = taps[0]
    tap(140, 46)
    time.sleep(1)
    check("the other open notebook, where it was left: 1 tap", taps[0] - n0 == 1 and Shot("74-other-notebook").changed(s, *LEFT_PAGE) < 10)
    time.sleep(3)
    n0 = taps[0]
    restart()
    line(1100)
    time.sleep(0.8)
    s2 = Shot("75-opened-and-written")
    check("the app opened and written on: no taps, the tour doesn't come back", taps[0] == n0 and ink(s2, 1100) == "white" and s2.changed(s, 330, 300, 1270, 1000) < 10)


def layout():
    """What is around the page: the pen case, the page numbers, the tabs."""
    fresh_start("50-start")
    pid = sh(f"pidof {PKG}").strip()
    tap(*NEW_PAGE)
    time.sleep(3.5)  # the message goes
    s = Shot("51-blank-page")
    card = (170, 200, 800, 520)

    # The picked pen again: its card. A stroke with the card open closes it and is drawn.
    stylus_tap(*TOOLS["pen"])
    time.sleep(0.6)
    s2 = Shot("52-pen-card")
    check("a tap on the picked pen opens its settings", s2.changed(s, *card) > 300)
    line = [(x, 1000) for x in range(1500, 2301, 50)]
    band = (1500, 980, 2300, 1021)
    stylus_path(line)
    time.sleep(0.8)
    s2 = Shot("53-line-with-card")
    drawn = s2.count_bright(*band, step=2)
    check("a stroke with the settings open is drawn, and closes them", drawn > 100 and s2.changed(s, *card) < 10, f"{drawn} bright samples")

    # A colour chosen in a slot's settings stays in that slot.
    barrel = (10, TOOLS["blue"][1])
    blue = s2.rgb(*barrel)
    stylus_tap(*TOOLS["blue"])
    time.sleep(0.4)
    stylus_tap(*TOOLS["blue"])
    time.sleep(0.6)
    stylus_tap(486, 526)  # green
    time.sleep(0.4)
    stylus_tap(*TOOLS["pen"])
    time.sleep(0.6)
    s = Shot("54-green-slot")
    green = s.rgb(*barrel)
    check("a colour chosen for a slot stays in it", blue[2] > blue[1] and green[1] > green[2] and picked_tool(s) == "pen", f"{blue} -> {green}")

    if sh("id -u").strip() == "0":
        raw = Raw()
        # The highlighter held with a finger while the pen writes: in use only meanwhile.
        for y, first, how in [(700, False, "the pen lifts first"), (850, True, "the finger lifts first")]:
            raw.hold_and_pen(TOOLS["highlighter"], [(x, y) for x in range(1500, 2301, 50)], finger_first=first)
            time.sleep(0.8)
            s = Shot(f"55-held-highlighter-{y}")
            r, g, b = s.rgb(1900, y)
            check(f"a held highlighter highlights, then the pen is back ({how})", r > 60 and g > 50 and b < r - 30 and picked_tool(s) == "pen", f"ink {(r, g, b)}, picked: {picked_tool(s)}")
        # The writing hand on the page numbers: nothing happens.
        before = Shot("56-before-hand")
        raw.hold_and_pen(page_number(2), [(x, 1150) for x in range(1500, 2301, 50)])
        time.sleep(1)
        s = Shot("57-hand-on-numbers")
        check("a hand on the page numbers while writing turns no page", s.changed(before, *LEFT_PAGE) < 10 and s.count_bright(1500, 1130, 2300, 1171, step=2) > 100)
        # The pen's side button: a tap on the ink leaves it, and brings the pens to the hand.
        s2 = Shot("57a-before-quick-menu")
        raw.pen([(1700, 1150), (1706, 1152)], button=True)
        time.sleep(0.8)
        s = Shot("57b-quick-menu")
        ink = s.count_bright(1500, 1140, 2300, 1161, step=2)
        check("a tap with the pen's side button opens the quick menu and erases nothing", s.changed(s2, 1480, 860, 1920, 1110) > 300 and ink > 100, f"{ink} bright samples of ink")
        stylus_tap(1700, 898)
        time.sleep(0.6)
        s = Shot("57c-picked-blue")
        check("a pen picked in the quick menu is in hand", picked_tool(s) == "blue" and s.changed(s2, 1480, 860, 1920, 1110) < 10, f"picked: {picked_tool(s)}")
        stylus_tap(*TOOLS["pen"])
        time.sleep(0.6)
        # Ink already written changes colour from the menu of its selection.
        tap(1900, 1150)
        time.sleep(0.8)
        s = Shot("57d-line-selected")
        items = menu_items(s2, s, 1300, 1000, 2500, 1130)
        check("a selected line has seven things to do", len(items) == 7, f"{len(items)} items")
        if len(items) == 7:
            tap(*items[3])
            time.sleep(0.6)
            Shot("57e-colours")
            tap(1900 + 134, items[3][1] - 18)
            time.sleep(0.6)
            keys("KEYCODE_ESCAPE")
            r, g, b = Shot("57f-red-line").rgb(1600, 1150)
            check("a colour from its menu recolours it", r > 180 and g < 120 and b < 120, f"{(r, g, b)}")
            keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
            r, g, b = Shot("57g-undone").rgb(1600, 1150)
            check("and it is one step to undo", min(r, g, b) > 180, f"{(r, g, b)}")
    else:
        print("SKIP holding a pen of the case, the side button, and the hand on the page numbers (need `adb root`)")

    # The page numbers: another one goes there, the one in view opens its menu.
    s = Shot("58-page-1")
    tap(*page_number(2))
    time.sleep(1.2)
    away = Shot("59-page-3").changed(s, *LEFT_PAGE)
    tap(*page_number(0))
    time.sleep(1.2)
    s2 = Shot("60-page-1-again")
    check("a tap on a page number goes to that page", away > 300 and s2.changed(s, *LEFT_PAGE) < 10, f"{away} changed samples")
    menu = (1960, 110, 2440, 800)
    tap(*page_number(0))
    time.sleep(0.6)
    opened = Shot("61-page-menu").changed(s2, *menu)
    keys("KEYCODE_ESCAPE")
    closed = Shot("62-page-menu-closed").changed(s2, *menu)
    check("a tap on the page in view opens its menu, Escape closes it", opened > 300 and closed < 10, f"{opened}, then {closed} changed samples")
    sh("input touchscreen swipe {0} {1} {0} {1} 800".format(*page_number(1)))
    time.sleep(0.8)
    s3 = Shot("63-all-pages")
    all_pages = s3.changed(s2, *LEFT_PAGE)
    keys("KEYCODE_BACK")
    back = Shot("64-back").changed(s2, *LEFT_PAGE)
    check("holding a page number shows all the pages, Back closes them", all_pages > 300 and back < 10 and sh(f"pidof {PKG}").strip() == pid, f"{all_pages}, then {back} changed samples")

    # The tabs: + is a new notebook at once; each keeps its own ink and its own undo.
    first = Shot("65-first-notebook")
    tap(412, 46)
    time.sleep(1)
    s = Shot("66-new-notebook")
    check("+ by the tabs opens a new, ruled notebook", s.count_bright(*LEFT_PAGE) < 30 and s.changed(first, *LEFT_PAGE) > 300)
    stylus_path([(x, 1000) for x in range(400, 1201, 50)])
    time.sleep(0.8)
    second = Shot("67-written")
    check("and it can be written in straight away", second.count_bright(400, 980, 1200, 1021, step=2) > 100)
    tap(140, 46)
    time.sleep(1)
    s = Shot("68-first-tab")
    check("the first tab goes back to the first notebook", s.changed(first, *LEFT_PAGE) < 10)
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
    s2 = Shot("69-undo-in-first")
    undone = s2.changed(s, *RIGHT_PAGE)
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_TAB")
    s = Shot("70-ctrl-tab")
    check("Undo in one notebook leaves the other alone", undone > 20 and s.changed(second, *LEFT_PAGE) < 10, f"{undone} samples undone there")
    no_crash(pid)


def shelf():
    """The notebooks as covers, the folders as index tabs."""
    fresh_start("80-start")
    pid = sh(f"pidof {PKG}").strip()
    # The places of the first four cards in a row, and the index tabs.
    card = lambda k: (536 + 364 * k, 460)
    folder_all, school = (140, 258), (140, 355)
    top_row = (380, 240, 1800, 670)
    covers = lambda s: [k for k in range(1, 4) if max(abs(a - b) for a, b in zip(s.rgb(card(k)[0] - 150, 560), s.rgb(2300, 1300))) > 12]

    page = Shot("81-page")
    tap(56, 46)
    time.sleep(1)
    shelf0 = Shot("82-shelf")
    tap(170, 46)
    time.sleep(1.2)
    s = Shot("83-back")
    check("the shelf and back are two taps, and the page is where it was", shelf0.changed(page, *LEFT_PAGE) > 300 and s.changed(page, *LEFT_PAGE) < 10)

    tap(412, 46)  # a third notebook
    time.sleep(0.8)
    tap(2500, 46)  # the search button
    time.sleep(1)
    before = Shot("84-search")
    sh("input text sket")
    time.sleep(1.2)
    s = Shot("85-found")
    check("typing part of a name leaves its cover", covers(before) == [1, 2, 3] and s.changed(before, *top_row) > 300, f"covers before: {covers(before)}")
    for _ in range(3):  # the first one closes Android's keyboard
        keys("KEYCODE_ESCAPE")
        time.sleep(0.4)
    time.sleep(0.6)
    s = Shot("86-escaped")
    check("Escape empties the search, then goes back to the notebook", s.count_bright(*LEFT_PAGE) < 30 and s.changed(before, *LEFT_PAGE) > 300)
    tap(56, 46)
    time.sleep(1)
    s = Shot("87-shelf")
    x, y = card(2)
    tap(x + 118, 620)
    time.sleep(0.7)
    s2 = Shot("88-cover-menu")
    check("the three dots on a cover open its menu", s2.changed(s, x + 130, 680, x + 630, 1100) > 300)
    keys("KEYCODE_ESCAPE")

    # A finger that slides scrolls; held first, it carries the cover to a folder.
    x, y = card(3)
    way = [(x + (school[0] - x) * k // 8, y + (school[1] - y) * k // 8) for k in range(1, 9)]
    moves = "; ".join(f"input touchscreen motionevent MOVE {a} {b}" for a, b in way)
    sh(f"input touchscreen motionevent DOWN {x} {y}; sleep 0.8; {moves}")
    time.sleep(0.5)
    s = Shot("89-carried")
    sh(f"input touchscreen motionevent UP {school[0]} {school[1]}")
    time.sleep(3.5)  # the message goes
    red = [s.rgb(cx, school[1]) for cx in (277, 279, 281, 283)]
    tap(*school)
    time.sleep(0.8)
    s = Shot("90-in-folder")
    check("a cover held and carried onto a folder goes in it", covers(s) == [1] and any(r > 150 and r > b + 40 for r, _, b in red), f"covers there: {covers(s)}, tab outline: {red}")

    # Several at once.
    tap(*folder_all)
    time.sleep(0.6)
    tap(2293, 160)  # Select
    time.sleep(0.6)
    tap(*card(0))  # no "New notebook" card now: the covers start here
    tap(*card(2))
    time.sleep(0.6)
    Shot("91-selected")
    tap(1088, 160)  # Delete
    time.sleep(0.8)
    Shot("92-sure")
    tap(1200, 824)  # Delete
    time.sleep(1)
    s = Shot("93-deleted")
    check("two notebooks selected and deleted: one is left", covers(s) == [1], f"covers left: {covers(s)}")
    no_crash(pid)


def writing():
    """The page: ink, selection, typing, erasing."""
    s = fresh_start("00-start")
    if (s.w, s.h) != (2560, 1600):
        sys.exit(f"Screen is {s.w}x{s.h}: use the PenNotes_Tablet emulator in landscape.")
    pid = sh(f"pidof {PKG}").strip()
    check("the welcome tour closes with Escape", Shot("01-tour-closed").changed(s, 900, 500, 1700, 1100) > 50)

    # One stylus tap picks a tool (it used to take several).
    for tool in ["highlighter", "eraser", "lasso", "pen"]:
        stylus_tap(*TOOLS[tool])
        time.sleep(0.5)
        got = picked_tool(Shot(f"02-tool-{tool}"))
        check(f"one stylus tap picks the {tool}", got == tool, f"picked: {got}")
    # A pen tap that slides a little is still a tap (some pens, TCL's T-Pen say, touch the
    # screen a moment before the tip lands): 24 px = 12 pt, past egui's own 6.
    for tool in ["eraser", "pen"]:
        x, y = TOOLS[tool]
        sh(f"input stylus swipe {x - 12} {y - 3} {x + 12} {y + 3} 150")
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
    check("the edit menu shows above it", len(items) == 6, f"{len(items)} items")

    # Dragging that handle makes only this shape wider; Ctrl+Z puts it back.
    sh(f"input touchscreen swipe {cx} {cy} {cx + 180} {cy} 700")
    time.sleep(0.6)
    tap(1980, 1300)  # an empty spot: deselects
    time.sleep(0.8)
    _, _, right2, _ = rect_edges(Shot("06-wider"), 1620, 420, 2400, 920)
    check("dragging a handle with a finger reshapes it", abs(right2 - right - 180) <= 20, f"right edge {right} -> {right2}")
    keys("KEYCODE_CTRL_LEFT", "KEYCODE_Z")
    _, _, right3, _ = rect_edges(Shot("07-undone"), 1620, 420, 2400, 920)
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
    stylus_tap(*TOOLS["lasso"])
    time.sleep(0.4)
    loop = [(round(1680 + 70 * math.cos(a / 24 * 2 * math.pi)), round(1050 + 70 * math.sin(a / 24 * 2 * math.pi))) for a in range(25)]
    stylus_path(loop)
    time.sleep(0.8)
    s2 = Shot("09-lasso")
    end_handle = s2.bright(line_right - 2, 1050 - 7) and s2.bright(line_right - 2, 1050 + 7)
    check("a lasso around part of a line selects the whole line", end_handle and not s.bright(line_right - 2, 1043))
    items = menu_items(s, s2, 1400, 850, 2500, 1045)

    # Copy from the touch menu, then touch and hold an empty spot: Paste puts it there.
    if len(items) == 6:
        tap(*items[1])  # Cut | Copy | Duplicate | Colour | Save as symbol | Delete
        time.sleep(0.6)
    keys("KEYCODE_ESCAPE")
    s = Shot("10-copied")
    sh("input touchscreen swipe 2100 1300 2100 1300 900")
    time.sleep(0.8)
    s2 = Shot("11-paste-menu")
    items2 = menu_items(s, s2, 1700, 1100, 2500, 1300)
    check("touch and hold on the page shows Paste", len(items2) == 2, f"{len(items2)} items")
    if items2:
        tap(*items2[0])
        time.sleep(0.6)
    keys("KEYCODE_ESCAPE")
    pasted = Shot("12-pasted").count_bright(1880, 1285, 2320, 1316, step=2)
    check("Copy and Paste by touch put the line where the page was held", len(items) == 6 and pasted > 30, f"{pasted} bright samples")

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
    stylus_tap(*TOOLS["more"])
    time.sleep(0.5)
    stylus_tap(*TEXT_ROW)
    time.sleep(0.5)
    stylus_tap(1600, 1420)
    time.sleep(2)
    area = (1450, 230, 2400, 750)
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
        stylus_tap(*TOOLS["pen"])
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
    stylus_tap(*TOOLS["pen"])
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
    stylus_path([(2030, 420), (2390, 420)])
    spring = [(2045, 420)] + [(2060 + 40 * k, 420 + (-24 if k % 2 == 0 else 24)) for k in range(8)] + [(2370, 420)]
    stylus_path(spring)
    time.sleep(0.3)
    sp_box = (2020, 380, 2400, 460)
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
    no_crash(pid)

    # Closed and opened again: the same notebook at the same place, with the same tool.
    stylus_tap(*TOOLS["highlighter"])
    sh("input touchscreen swipe 1000 1000 1000 700 300")
    time.sleep(3)
    s = Shot("38-before-closing")
    again = restart().changed(s, 0, 60, 2560, 1540, step=8)
    check("the app opens again where it was left", again < 60, f"{again} samples differ")
    if sh("id -u").strip() == "0":
        # What the device remembers is damaged: the notebooks open all the same.
        sh(f"am force-stop {PKG}; for f in $(find /data/data/{PKG} -name desk.json); do echo '{{oops' > $f; done")
        s = restart()
        check("a damaged desk.json: the notebook opens, with the usual pen", picked_tool(s) == "pen" and s.count_bright(*LEFT_PAGE) > 100, f"picked: {picked_tool(s)}")


if __name__ == "__main__":
    main()
