#!/usr/bin/env python3
"""Video 3, "Your own AI, on your own server": composites the window take into a 1920x1080 film with an
animated cursor, camera moves, captions and title cards. Writes work/video.mp4 and work/events.json."""
import json
import math
import pathlib
import random
import subprocess
import sys

import cv2
import numpy as np

G = pathlib.Path(__file__).parent
WORK = G / "work"
A = G / "assets"
A.mkdir(exist_ok=True)
SRC_A = WORK / "takeA2.mp4"
SRC_B = WORK / "takeB2.mp4"
SRC_P = WORK / "page.mp4"
OFFB = 1000.0
ICON = str(pathlib.Path(__file__).resolve().parents[2] / "crates/app/assets/app-icon/icon-512.png")
W, H, FPS = 1920, 1080, 30
SW, SH = 2640, 1556
APP_W = 1459
K0 = APP_W / SW
APP_H = SH * K0
APP_X, APP_Y = (W - APP_W) / 2, 46.0
GREEN = "#A3D063"
TEXT = "#F2F5F0"
MUTED = "#9AA79F"
FONT = "System Font"
MONO = "Menlo"


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, **kw)


# ---------------------------------------------------------------- assets (SVG -> PNG)
def svg_png(name, w, h, body, defs=""):
    p = A / f"{name}.svg"
    p.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
                 f'width="{w}" height="{h}"><defs>{defs}</defs>{body}</svg>')
    run(["rsvg-convert", "-w", str(w), "-h", str(h), "-o", str(A / f"{name}.png"), str(p)])
    return cv2.imread(str(A / f"{name}.png"), cv2.IMREAD_UNCHANGED)


def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def txt(x, y, s, size, weight=400, fill=TEXT, family=FONT, anchor="middle", extra=""):
    return (f'<text x="{x}" y="{y}" font-family="{family}" font-size="{size}" font-weight="{weight}" '
            f'fill="{fill}" text-anchor="{anchor}" {extra}>{esc(s)}</text>')


BG_DEFS = """<radialGradient id="bg" cx="50%" cy="18%" r="100%">
<stop offset="0" stop-color="#1E3026"/><stop offset="0.5" stop-color="#101913"/><stop offset="1" stop-color="#070A08"/>
</radialGradient><filter id="sh" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="26"/></filter>
<linearGradient id="accent" x1="0" x2="1"><stop offset="0" stop-color="#A3D063"/><stop offset="1" stop-color="#5FA35A"/></linearGradient>"""


def make_assets():
    import base64
    icon = "data:image/png;base64," + base64.b64encode(pathlib.Path(ICON).read_bytes()).decode()
    a = {}
    a["plain"] = svg_png("plain", W, H, '<rect width="1920" height="1080" fill="url(#bg)"/>', BG_DEFS)[:, :, :3]
    a["stage"] = svg_png("stage", W, H, '<rect width="1920" height="1080" fill="url(#bg)"/>'
                         f'<rect x="{APP_X}" y="{APP_Y + 18}" width="{APP_W}" height="{APP_H}" rx="18" fill="#000" '
                         f'fill-opacity="0.6" filter="url(#sh)"/>'
                         f'<rect x="{APP_X - 1}" y="{APP_Y - 1}" width="{APP_W + 2}" height="{APP_H + 2}" rx="17" '
                         f'fill="none" stroke="#fff" stroke-opacity="0.12"/>', BG_DEFS)[:, :, :3]
    r = 16 / K0
    m = svg_png("mask", SW, SH, f'<rect width="{SW}" height="{SH}" rx="{r:.1f}" fill="#fff"/>')
    a["mask"] = m[:, :, 3]
    # macOS arrow cursor, drawn at 4x; hotspot at (8, 6) of the image.
    a["cursor"] = svg_png("cursor", 96, 128,
                          '<g transform="translate(8,6) scale(4)" filter="url(#cs)">'
                          '<path d="M0.5 0.5 L0.5 17.2 L4.6 13.4 L7.3 19.6 L10.3 18.3 L7.6 12.2 L13.2 12.2 Z" '
                          'fill="#111" stroke="#fff" stroke-width="1.2" stroke-linejoin="round"/></g>',
                          '<filter id="cs" x="-30%" y="-30%" width="160%" height="160%">'
                          '<feDropShadow dx="0" dy="0.8" stdDeviation="0.9" flood-opacity="0.45"/></filter>')
    # Intro layers.
    a["intro"] = [
        svg_png("i-icon", W, H, f'<image x="880" y="250" width="160" height="160" xlink:href="{icon}"/>'),
        svg_png("i-title", W, H, txt(960, 530, "Your own AI, on your own server", 86, 700)),
        svg_png("i-sub", W, H, txt(960, 600, "Connect a server over SSH, deploy a model there, and let an agent work on it.",
                                   36, 400, MUTED)),
        svg_png("i-bar", W, H, '<rect x="900" y="650" width="120" height="6" rx="3" fill="url(#accent)"/>', BG_DEFS),
    ]
    a["outro"] = [
        svg_png("o-icon", W, H, f'<image x="888" y="250" width="144" height="144" xlink:href="{icon}"/>'),
        svg_png("o-title", W, H, txt(960, 500, "Pistachio", 88, 700)),
        svg_png("o-sub", W, H, txt(960, 562, "Free and open source  ·  macOS, Linux and Windows", 34, 400, MUTED)),
        svg_png("o-url", W, H, txt(960, 640, "https://seba2390.github.io/pistachio/", 40, 600, GREEN)),
    ]
    return a


def caption_png(name, text, top=False):
    width = 92 + len(text) * 15.4
    x0 = (W - width) / 2
    y = 44 if top else H - 128
    body = (f'<rect x="{x0}" y="{y}" width="{width}" height="74" rx="37" fill="#0A100C" fill-opacity="0.86" '
            f'stroke="#FFFFFF" stroke-opacity="0.12"/><circle cx="{x0 + 40}" cy="{y + 37}" r="7" fill="{GREEN}"/>'
            + txt(x0 + 62, y + 47, text, 31, 500, TEXT, anchor="start"))
    return svg_png(name, W, H, body)


def chip_png(name, text):
    w = 70 + len(text) * 15
    x0 = W - 56 - w
    body = (f'<rect x="{x0}" y="70" width="{w}" height="56" rx="28" fill="#0A100C" fill-opacity="0.86" '
            f'stroke="{GREEN}" stroke-opacity="0.55"/>'
            f'<path d="M{x0 + 24} 87 l11 11 l-11 11 z M{x0 + 36} 87 l11 11 l-11 11 z" fill="{GREEN}"/>'
            + txt(x0 + 58, 107, text, 26, 600, TEXT, anchor="start"))
    return svg_png(name, W, H, body)


# ---------------------------------------------------------------- timeline
# Source times: take A as is, take B shifted by OFFB (1000 s).
# Pieces: ("play", a, b, rate); ("hold", t, dur); ("type", dur, spec) reveals a typed field.
P = []


def play(a, b, rate=1.0):
    P.append(("play", a, b, rate))


def hold(t, dur):
    P.append(("hold", t, dur))


def click_shot(c, after):
    play(c - 0.05, c + 0.7)
    hold(c + 0.7, max(0.05, after - 0.7))


TYPES = [{"empty": 21.98, "full": 22.05, "rect": (298, 342, 886, 1760)},   # Name: DGX Spark
         {"empty": 26.0, "full": 26.1, "rect": (420, 462, 886, 1760)}]     # Host (masked alias)
NAME = TYPES[0]

# --- take A: SSH connection, then deploy a model on the server
hold(3.6, 0.9)
click_shot(4.4, 1.05)      # Settings
click_shot(8.9, 1.05)      # SSH connections
click_shot(12.8, 2.4)      # + : the hosts from ~/.ssh/config
click_shot(17.1, 1.0)      # Custom connection...
play(21.4, 21.95)          # click into Name
P.append(("type", 0.9, TYPES[0]))
hold(22.05, 0.3)
play(25.8, 25.98)          # click into Host
P.append(("type", 1.0, TYPES[1]))
hold(26.1, 0.35)
play(30.15, 32.4)          # Add connection -> connecting -> a folder on the server
hold(32.4, 1.6)
click_shot(36.7, 0.95)     # close
click_shot(40.4, 1.0)      # pi & models
click_shot(44.0, 1.3)      # Add models...
click_shot(47.5, 1.1)      # Locally hosted model
click_shot(50.6, 1.6)      # Another device
play(275.25, 276.1)        # DGX Spark
hold(276.1, 1.6)
click_shot(280.4, 1.2)     # Deploy new model
play(284.95, 287.6)        # Scan its hardware -> results
hold(287.6, 1.8)
click_shot(291.2, 2.7)     # Suggest models
click_shot(300.7, 2.8)     # Download and run 28.7 GB -> confirmation
play(305.65, 307.5)        # confirm: download starts
TL_A = 44.0
play(307.5, 586.0, TL_A)   # download (time-lapse)
play(586.0, 594.4, 3.0)    # starting -> connected
hold(594.4, 1.6)
click_shot(603.1, 2.0)     # Save

# --- take B: a Code session on the server, with the model there
B = OFFB
hold(B + 1.0, 0.6)
click_shot(B + 1.8, 1.0)   # Code
click_shot(B + 5.7, 1.2)   # New session menu
play(B + 9.55, B + 11.0)   # DGX Spark -> folder on the server
hold(B + 11.0, 1.4)
click_shot(B + 16.9, 1.1)  # Open this folder
play(B + 25.95, B + 26.8)  # click into the box, type the greeting
hold(B + 26.8, 0.4)
play(B + 30.7, B + 33.0)   # send: the reply streams
hold(B + 33.0, 1.6)
play(B + 43.6, B + 45.6)   # type the request
hold(B + 45.6, 0.5)
play(B + 49.25, B + 51.0)  # send
hold(B + 51.0, 0.4)
play(B + 59.65, B + 63.5)  # expand the thinking: it streams
play(B + 63.5, B + 71.0, 2.5)
play(B + 71.3, B + 72.0)   # collapse
TL_B = 6.0
play(B + 72.0, B + 91.3, TL_B)    # writing index.html (time-lapse)
play(B + 91.3, B + 95.5)          # the summary streams
hold(B + 95.5, 2.8)

CLICKS = [(4.4, 135, 762), (8.9, 360, 431), (12.8, 921, 324), (17.1, 660, 433), (21.9, 660, 159),
          (25.95, 660, 220), (30.2, 660, 446), (36.7, 898, 98), (40.4, 350, 363), (44.0, 835, 534),
          (47.5, 660, 152), (50.6, 805, 178), (275.3, 660, 201), (280.4, 463, 392), (285.0, 663, 241),
          (291.2, 663, 402), (300.7, 663, 610), (305.7, 812, 481), (603.1, 922, 275),
          (B + 1.8, 136, 60), (B + 5.7, 800, 495), (B + 9.6, 726, 594), (B + 16.9, 847, 465),
          (B + 26.0, 776, 718), (B + 30.75, 1188, 752), (B + 43.65, 776, 718), (B + 49.3, 1188, 752),
          (B + 59.7, 471, 388), (B + 71.35, 471, 388)]

BLURS = []   # the app itself showed generic names (PISTACHIO_TEXT_MASK): nothing to blur


def out_time(t, nth_type=False):
    o = 0.0
    for p in P:
        if p[0] == "play":
            _, a, b, r = p
            if t < a - 1e-6:
                return o
            if t <= b:
                return o + (t - a) / r
            o += (b - a) / r
        elif p[0] == "hold":
            if t <= p[1] + 1e-6:
                return o
            o += p[2]
        else:
            if nth_type:
                return o
            o += p[1]
    raise ValueError(f"source time {t} is not in the timeline")


def total():
    return sum((p[2] - p[1]) / p[3] if p[0] == "play" else p[2] if p[0] == "hold" else p[1] for p in P)


def src_at(o):
    """('src', t) or ('type', progress, spec) for output time o."""
    for p in P:
        if p[0] == "play":
            d = (p[2] - p[1]) / p[3]
            if o < d:
                return "src", p[1] + o * p[3]
        elif p[0] == "hold":
            d = p[2]
            if o < d:
                return "src", p[1]
        else:
            d = p[1]
            if o < d:
                return "type", o / d, p[2]
        o -= d
    last = P[-1]
    return "src", last[1] if last[0] == "hold" else last[2]


# ---------------------------------------------------------------- source frames
class Decoder:
    def __init__(self, path, w, h):
        self.path, self.w, self.h = path, w, h
        self.proc = None

    def start(self, t):
        if self.proc:
            self.proc.kill()
        self.t0 = max(0.0, t - 0.02)
        self.proc = subprocess.Popen(["ffmpeg", "-v", "error", "-ss", f"{self.t0:.3f}", "-i", str(self.path), "-vf",
                                      f"fps={FPS},scale={self.w}:{self.h}", "-f", "rawvideo", "-pix_fmt", "bgr24", "-"],
                                     stdout=subprocess.PIPE, bufsize=self.w * self.h * 3 * 2)
        self.i = -1
        self.frame = None

    def read(self):
        n = self.w * self.h * 3
        buf = self.proc.stdout.read(n)
        if len(buf) < n:
            return False
        self.frame = np.frombuffer(buf, np.uint8).reshape(self.h, self.w, 3)
        self.i += 1
        return True

    def at(self, t):
        if self.proc is None or t < self.t0 + self.i / FPS - 0.05 or t > self.t0 + self.i / FPS + 4:
            self.start(t)
        while self.frame is None or self.t0 + (self.i + 0.5) / FPS < t:
            if not self.read():
                break
        return self.frame


DEC = {}


def frame_at(t):
    key, path, tt = ("B", SRC_B, t - OFFB) if t >= OFFB else ("A", SRC_A, t)
    if key not in DEC:
        DEC[key] = Decoder(path, SW, SH)
    return DEC[key].at(tt)


def still(t):
    path, tt = (SRC_B, t - OFFB) if t >= OFFB else (SRC_A, t)
    r = run(["ffmpeg", "-v", "error", "-ss", f"{tt:.3f}", "-i", str(path), "-frames:v", "1", "-vf",
             f"scale={SW}:{SH}", "-f", "rawvideo", "-pix_fmt", "bgr24", "-"], capture_output=True)
    return np.frombuffer(r.stdout, np.uint8).reshape(SH, SW, 3).copy()


def cover_lights(f):
    """Paints macOS traffic lights over the screen-recording pill at the window's top-left."""
    col = f[30, 200].tolist()
    cv2.rectangle(f, (6, 6), (152, 58), col, -1)
    for cx, c in ((32, (87, 95, 255)), (78, (46, 188, 254)), (124, (64, 200, 40))):
        cv2.circle(f, (cx, 32), 12, c, -1, cv2.LINE_AA)


def apply_blurs(f, t):
    for t0, t1, x0, y0, x1, y1 in BLURS:
        if t0 <= t <= t1:
            f[y0:y1, x0:x1] = cv2.GaussianBlur(f[y0:y1, x0:x1], (0, 0), 14)


def type_steps(empty, full, rect):
    TY0, TY1, TX0, TX1 = rect
    d = np.abs(full[TY0:TY1, TX0:TX1].astype(int) - empty[TY0:TY1, TX0:TX1].astype(int)).max(axis=(0, 2))
    ink = d > 40
    ends = [i + 1 for i in range(len(ink) - 1) if ink[i] and not ink[i + 1]]
    random.seed(3)
    ws = [random.uniform(0.6, 1.4) for _ in ends]
    acc, steps = 0.0, []
    for e, w in zip(ends, ws):
        acc += w
        steps.append((acc, e))
    return [(a / acc, e) for a, e in steps]


# ---------------------------------------------------------------- camera
def ease(u):
    u = min(1.0, max(0.0, u))
    return u * u * (3 - 2 * u) if u < 1 else 1.0


def ease_io(u):
    u = min(1.0, max(0.0, u))
    return 4 * u ** 3 if u < 0.5 else 1 - (-2 * u + 2) ** 3 / 2


def focus_for(s, pt):
    if pt is None or s <= 1.0001:
        return (W / 2, H / 2)
    fx, fy = APP_X + pt[0] * 2 * K0, APP_Y + pt[1] * 2 * K0
    out = []
    for f, lo, size, frame in ((fx, APP_X, APP_W, W), (fy, APP_Y, APP_H, H)):
        half = frame / 2 / s
        m = 20
        if 2 * half > size + 2 * m:
            f = lo + size / 2
        else:
            f = min(max(f, lo - m + half), lo + size + m - half)
        out.append(f)
    return tuple(out)


# (anchor source time, output offset, scale, window point, transition seconds)
CAM = [(3.2, 0, 1.0, None, 0.1),
       (7.7, 0.2, 1.22, (925, 330), 0.9),
       (13.4, 0.1, 1.3, (925, 450), 0.9),
       (18.5, 0.15, 1.35, (660, 350), 0.8),
       (21.8, 0.3, 1.6, (925, 690), 0.9),
       (169.8, 0.1, 1.45, (1060, 230), 0.8),
       (183.8, 0.1, 1.2, (925, 420), 0.8),
       (195.6, -0.95, 1.0, None, 0.75),
       (497.2, -0.9, 1.45, (760, 640), 0.8),
       (501.0, 0.6, 1.4, (802, 400), 1.0),
       (629.5, 0.0, 1.4, (802, 330), 0.8)]


def cam_keys():
    keys = []
    for t, off, s, pt, dur in CAM:
        keys.append((out_time(t) + off, dur, s, focus_for(s, pt)))
    return keys


def camera(o, keys):
    s, f = keys[0][2], keys[0][3]
    for start, dur, s1, f1 in keys:
        if o <= start:
            break
        u = ease_io((o - start) / dur)
        ls = math.log(s) + (math.log(s1) - math.log(s)) * u
        f = (f[0] + (f1[0] - f[0]) * u, f[1] + (f1[1] - f[1]) * u)
        s = math.exp(ls)
    return s, f


# ---------------------------------------------------------------- cursor
def cursor_track():
    """Click list in output time with positions; returns pos(o) -> (x, y, press)."""
    cl = [(out_time(t), x, y) for t, x, y in CLICKS]
    start = (760.0, 470.0)

    def pos(o):
        prev_t, prev = -10.0, start
        for tc, x, y in cl:
            dist = math.hypot(x - prev[0], y - prev[1])
            dur = min(0.95, max(0.42, 0.3 + dist / 900))
            arrive = tc - 0.16
            leave = max(prev_t + 0.18, arrive - dur)
            if o < leave:
                return prev[0], prev[1], press(o, prev_t)
            if o < arrive:
                u = ease_io((o - leave) / (arrive - leave))
                bow = 0.06 * dist * math.sin(math.pi * u)
                nx, ny = (-(y - prev[1]) / (dist or 1), (x - prev[0]) / (dist or 1))
                return (prev[0] + (x - prev[0]) * u + nx * bow, prev[1] + (y - prev[1]) * u + ny * bow, 0.0)
            prev_t, prev = tc, (x, y)
        return prev[0], prev[1], press(o, prev_t)

    def press(o, tc):
        d = o - tc
        return max(0.0, 1 - abs(d) / 0.12) if -0.12 < d < 0.12 else 0.0

    return pos, cl


# ---------------------------------------------------------------- drawing
def blend(dst, rgba, x, y, alpha=1.0):
    """Alpha-blends BGRA `rgba` onto BGR dst with its top-left at (x, y)."""
    h, w = rgba.shape[:2]
    x0, y0 = max(0, x), max(0, y)
    x1, y1 = min(dst.shape[1], x + w), min(dst.shape[0], y + h)
    if x0 >= x1 or y0 >= y1:
        return
    src = rgba[y0 - y:y1 - y, x0 - x:x1 - x]
    a = src[:, :, 3:4].astype(np.float32) * (alpha / 255.0)
    region = dst[y0:y1, x0:x1]
    region[:] = (region * (1 - a) + src[:, :, :3] * a).astype(np.uint8)


def layer(dst, rgba, alpha, dy=0):
    """Blends a full-frame layer, cropped to its visible box, shifted down by dy."""
    if alpha <= 0.003:
        return
    box = layer.boxes.get(id(rgba))
    if box is None:
        ys, xs = np.where(rgba[:, :, 3] > 0)
        box = (ys.min(), ys.max() + 1, xs.min(), xs.max() + 1)
        layer.boxes[id(rgba)] = box
    y0, y1, x0, x1 = box
    blend(dst, rgba[y0:y1, x0:x1], int(x0), int(y0 + dy), alpha)


layer.boxes = {}


def ring(dst, x, y, age, s):
    if not 0 <= age < 0.5:
        return
    u = age / 0.5
    r = (12 + 30 * ease(u)) * s
    a = 0.85 * (1 - u)
    pad = int(r + 6)
    patch = np.zeros((2 * pad, 2 * pad, 4), np.uint8)
    cv2.circle(patch, (pad, pad), int(r), (99, 208, 163, 255), max(2, int(3 * s)), cv2.LINE_AA)
    fill = np.zeros_like(patch)
    cv2.circle(fill, (pad, pad), int(r), (99, 208, 163, 70), -1, cv2.LINE_AA)
    patch = np.maximum(patch, fill)
    blend(dst, patch, int(x) - pad, int(y) - pad, a)


def draw_cursor(dst, cur, x, y, s, press):
    k = 0.35 * s ** 0.8 * (1 - 0.12 * press)
    img = cv2.resize(cur, (max(1, int(96 * k)), max(1, int(128 * k))), interpolation=cv2.INTER_AREA)
    blend(dst, img, int(round(x - 8 * k)), int(round(y - 6 * k)))


B = OFFB
# (anchor source time, output offset, scale, window point, transition seconds)
CAM = [(3.6, 0, 1.0, None, 0.1),
       (12.8, 0.2, 1.3, (660, 300), 0.8),
       (36.7, -0.1, 1.0, None, 0.6),
       (44.0, 0.25, 1.3, (660, 320), 0.8),
       (291.2, 0.2, 1.22, (660, 420), 0.8),
       (305.7, 0.3, 1.45, (660, 560), 0.8),
       (586.0, 0.1, 1.3, (660, 300), 0.8),
       (603.1, 0.1, 1.0, None, 0.8),
       (B + 1.0, 0, 1.0, None, 0.05),
       (B + 25.95, -0.35, 1.35, (790, 620), 0.7),
       (B + 30.75, 0.25, 1.0, None, 0.7),
       (B + 43.6, -0.3, 1.35, (790, 640), 0.7),
       (B + 49.3, 0.3, 1.0, None, 0.7),
       (B + 59.7, -0.1, 1.3, (700, 330), 0.7),
       (B + 72.0, 0.2, 1.0, None, 0.8),
       (B + 91.3, 0.0, 1.2, (790, 420), 1.0)]

PAGE_W = 1600
PAGE_CROP = (238, 1568)   # Safari's content area in the page take, source pixels (2704 wide)


def main():
    a = make_assets()
    caps = {
        "a1": ("Settings  →  SSH connections  →  add your server", 3.6, 30.2),
        "a2": ("Connected over SSH: pick a folder on the server", 30.2, 36.7),
        "a3": ("pi & models  →  Add models  →  Locally hosted  →  Another device", 36.7, 280.4),
        "a4": ("Deploy new model: Pistachio scans the server's hardware", 280.4, 291.2),
        "a5": ("Models that run well on this server", 291.2, 300.7),
        "a6": ("Qwen4-35B-A3B, run by llama.cpp on the server", 300.7, 307.5),
        "a7": ("Downloading 28.7 GB on the server", 307.5, 586.0),
        "a8": ("Running on the server, and connected to pi", 586.0, 620.0),
        "b1": ("Code  →  New session  →  on the server", B + 1.0, B + 16.9),
        "b2": ("An agent on the server, with Qwen 4 there. Live tokens per second at the top", B + 16.9, B + 43.6),
        "b3": ("Ask for an animated particle galaxy", B + 43.6, B + 49.3),
        "b4": ("Qwen 4 thinks on the server. Peek inside, then fold it away", B + 49.3, B + 72.0),
        "b5": ("…then writes index.html there", B + 72.0, B + 91.3),
        "b6": ("Done: one file, made on your own server", B + 91.3, None),
    }
    top = {"b3"}
    cap_imgs = {k: caption_png(f"cap-{k}", v[0], k in top) for k, v in caps.items()}
    cap_page = caption_png("cap-page", "The result: index.html, opened in a browser")
    chips = {"xa": (chip_png("chip-a", f"{TL_A:.0f}× speed"), 307.5, 586.0),
             "xb": (chip_png("chip-b", f"{TL_B:.0f}× speed"), B + 72.0, B + 91.3)}

    for spec in TYPES:
        empty, full = still(spec["empty"]), still(spec["full"])
        for f in (empty, full):
            cover_lights(f)
        spec["full_img"], spec["steps"] = full, type_steps(empty, full, spec["rect"])

    keys = cam_keys()
    pos, clicks_out = cursor_track()
    app_dur = total()
    INTRO, XF_IN, OUTRO, XF_OUT = 4.2, 0.7, 6.0, 0.8
    PAGE, XF_PAGE = 7.0, 0.7
    app0 = INTRO - XF_IN
    page0 = app0 + app_dur - XF_PAGE
    outro0 = page0 + PAGE - XF_OUT
    end = outro0 + OUTRO
    nframes = int(round(end * FPS))
    print(f"app {app_dur:.1f}s, total {end:.1f}s, {nframes} frames", flush=True)

    events = {"duration": end, "clicks": [app0 + t for t, _, _ in clicks_out], "keys": [],
              "drums_in": app0 + 0.2, "outro": outro0}
    o = 0.0
    for p in P:
        if p[0] == "type":
            for frac, _ in p[2]["steps"]:
                events["keys"].append(app0 + o + frac * p[1] * 0.92)
        o += (p[2] - p[1]) / p[3] if p[0] == "play" else p[2] if p[0] == "hold" else p[1]
    for s0, s1, n in ((B + 26.07, B + 26.5, 23), (B + 43.67, B + 45.4, 60)):
        o0, o1 = out_time(s0), out_time(s1)
        events["keys"] += [app0 + o0 + (o1 - o0) * i / (n - 1) for i in range(n)]

    enc = subprocess.Popen(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgr24", "-s", f"{W}x{H}",
                            "-r", str(FPS), "-i", "-", "-c:v", "libx264", "-crf", "16", "-preset", "slow",
                            "-profile:v", "high", "-pix_fmt", "yuv420p", "-movflags", "+faststart",
                            str(WORK / "video.mp4")], stdin=subprocess.PIPE)
    cap_spans = {k: (app0 + out_time(v[1]), app0 + (out_time(v[2]) if v[2] else app_dur + 5)) for k, v in caps.items()}
    chip_spans = {k: (img, app0 + out_time(t0), app0 + out_time(t1)) for k, (img, t0, t1) in chips.items()}

    def app_frame(o):
        kind, v, *rest = src_at(o)
        if kind == "src":
            f = frame_at(v).copy()
            cover_lights(f)
            apply_blurs(f, v)
        else:
            spec = rest[0]
            TY0, TY1, TX0, TX1 = spec["rect"]
            full, steps = spec["full_img"], spec["steps"]
            f = full.copy()
            u = min(1.0, v / 0.92)
            edge = 0
            for frac, e in steps:
                if frac <= u:
                    edge = e
            if u < 1:
                f[TY0:TY1, TX0 + edge:TX1] = full[TY0 + 4, TX1 - 6]
                cv2.rectangle(f, (TX0 + edge + 3, TY0 + 6), (TX0 + edge + 5, TY1 - 6), (232, 232, 232), -1)
        s, F = camera(o, keys)
        k = APP_W * s / SW
        nw, nh = int(round(SW * k)), int(round(SH * k))
        kx, ky = nw / SW, nh / SH
        tlx = (APP_X - F[0]) * s + W / 2
        tly = (APP_Y - F[1]) * s + H / 2
        M = np.float32([[s, 0, W / 2 - F[0] * s], [0, s, H / 2 - F[1] * s]])
        out = cv2.warpAffine(a["stage"], M, (W, H), flags=cv2.INTER_LINEAR, borderMode=cv2.BORDER_REFLECT)
        ix, iy = int(round(tlx)), int(round(tly))
        sx0 = max(0, int((-ix) / kx) - 2)
        sy0 = max(0, int((-iy) / ky) - 2)
        sx1 = min(SW, int((W - ix) / kx) + 3)
        sy1 = min(SH, int((H - iy) / ky) + 3)
        ox, oy = ix + int(round(sx0 * kx)), iy + int(round(sy0 * ky))
        tw, th = int(round((sx1 - sx0) * kx)), int(round((sy1 - sy0) * ky))
        win = cv2.resize(f[sy0:sy1, sx0:sx1], (tw, th), interpolation=cv2.INTER_AREA)
        msk = cv2.resize(a["mask"][sy0:sy1, sx0:sx1], (tw, th), interpolation=cv2.INTER_AREA)
        blend(out, np.dstack([win, msk]), ox, oy)

        def to_out(x, y):
            return ix + 2 * x * kx, iy + 2 * y * ky

        for tc, x, y in clicks_out:
            cx, cy = to_out(x, y)
            ring(out, cx, cy, o - tc + 0.02, s)
        x, y, pr = pos(o)
        cx, cy = to_out(x, y)
        draw_cursor(out, a["cursor"], cx, cy, s, pr)
        return out

    def captions(out, t):
        for k, (t0, t1) in cap_spans.items():
            if t0 - 0.1 <= t <= t1 + 0.4:
                al = ease((t - t0) / 0.35) * (1 - ease((t - (t1 - 0.3)) / 0.3))
                layer(out, cap_imgs[k], al, 10 * (1 - ease((t - t0) / 0.35)))
        for img, t0, t1 in chip_spans.values():
            if t0 - 0.1 <= t <= t1 + 0.4:
                al = ease((t - t0) / 0.3) * (1 - ease((t - (t1 - 0.25)) / 0.3))
                layer(out, img, al, -8 * (1 - ease((t - t0) / 0.3)))

    def card(layers, t, start_delays, base):
        out = base.copy()
        for img, d in zip(layers, start_delays):
            u = ease_io((t - d) / 0.7)
            layer(out, img, u, 22 * (1 - u))
        return out

    # The page take: Safari's content area as a rounded window on the stage.
    PW, PH = 2704, 1568
    pdec = Decoder(SRC_P, PW, PH)
    ch = PAGE_CROP[1] - PAGE_CROP[0]
    pw, ph = PAGE_W, int(round(PAGE_W * ch / PW))
    px, py = (W - pw) // 2, 70
    pmask = np.zeros((ph, pw), np.uint8)
    cv2.rectangle(pmask, (0, 0), (pw - 1, ph - 1), 255, -1)
    r = 18
    pmask[:r, :r] = pmask[:r, -r:] = pmask[-r:, :r] = pmask[-r:, -r:] = 0
    for cx, cy in ((r, r), (pw - r - 1, r), (r, ph - r - 1), (pw - r - 1, ph - r - 1)):
        cv2.circle(pmask, (cx, cy), r, 255, -1, cv2.LINE_AA)
    pstage = a["plain"].copy()
    sh = np.zeros((ph + 120, pw + 120, 4), np.uint8)
    cv2.rectangle(sh, (60, 76), (60 + pw, 76 + ph), (0, 0, 0, 170), -1)
    sh[:, :, 3] = cv2.GaussianBlur(sh[:, :, 3], (0, 0), 26)
    blend(pstage, sh, px - 60, py - 60)

    def page_frame(tp):
        f = pdec.at(1.0 + tp)[PAGE_CROP[0]:PAGE_CROP[1]]
        img = cv2.resize(f, (pw, ph), interpolation=cv2.INTER_AREA)
        out = pstage.copy()
        blend(out, np.dstack([img, pmask]), px, py)
        al = ease((tp - 0.5) / 0.4)
        layer(out, cap_page, al, 10 * (1 - al))
        return out

    intro_delays = [0.25, 0.65, 1.05, 1.35]
    outro_delays = [0.35, 0.65, 0.95, 1.35]
    last = None
    for n in range(nframes):
        t = n / FPS
        if t < app0:
            frame = card(a["intro"], t, intro_delays, a["plain"])
        elif t < page0 + XF_PAGE:
            frame = app_frame(min(t - app0, app_dur - 1e-3))
            captions(frame, t)
            if t < INTRO:
                u = ease_io((t - app0) / XF_IN)
                intro = card(a["intro"], t, intro_delays, a["plain"])
                frame = cv2.addWeighted(intro, 1 - u, frame, u, 0)
            if t >= page0:
                u = ease_io((t - page0) / XF_PAGE)
                frame = cv2.addWeighted(frame, 1 - u, page_frame(t - page0), u, 0)
        elif t < outro0:
            frame = page_frame(t - page0)
            last = frame
        else:
            ot = t - outro0
            frame = card(a["outro"], ot, outro_delays, a["plain"])
            if ot < XF_OUT:
                frame = cv2.addWeighted(page_frame(t - page0), 1 - ease_io(ot / XF_OUT), frame, ease_io(ot / XF_OUT), 0)
        if t < 0.6:
            frame = (frame * ease(t / 0.6)).astype(np.uint8)
        if t > end - 1.0:
            frame = (frame * (1 - ease((t - (end - 1.0)) / 1.0))).astype(np.uint8)
        enc.stdin.write(np.ascontiguousarray(frame).tobytes())
        if n % 300 == 0:
            print(f"frame {n}/{nframes}", flush=True)
    enc.stdin.close()
    enc.wait()
    (WORK / "events.json").write_text(json.dumps(events, indent=1))
    print("video done", end)


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "plan":
        print(f"app section {total():.1f}s")
        for t, x, y in CLICKS:
            print(f"click {t} -> {out_time(t):.2f}")
    else:
        main()
