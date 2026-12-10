#!/usr/bin/env python3
"""Composes the soundtrack for video 1 from work/events.json: a soft electronic bed (pad, electric-piano
arpeggio, sub bass, light drums) plus quiet UI clicks and key ticks. Writes work/music.wav (48 kHz stereo)."""
import json
import pathlib

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, fftconvolve, sosfilt

G = pathlib.Path(__file__).parent
WORK = G / "work"
ev = json.loads((WORK / "events.json").read_text())
SR = 48000
DUR = ev["duration"]
N = int(DUR * SR) + SR
rng = np.random.default_rng(7)

BPM = 92
BEAT = 60 / BPM
BAR = 4 * BEAT


def midi(n):
    return 440.0 * 2 ** ((n - 69) / 12)


def lp(x, f, order=2):
    return sosfilt(butter(order, f, "low", fs=SR, output="sos"), x, axis=0)


def hp(x, f, order=2):
    return sosfilt(butter(order, f, "high", fs=SR, output="sos"), x, axis=0)


def add(buf, sig, t, pan=0.0, gain=1.0):
    i = int(t * SR)
    if i >= N or i + len(sig) <= 0:
        return
    s = sig[: max(0, N - i)]
    l, r = np.cos((pan + 1) * np.pi / 4), np.sin((pan + 1) * np.pi / 4)
    buf[i:i + len(s), 0] += s * l * gain * 1.414
    buf[i:i + len(s), 1] += s * r * gain * 1.414


def env_adsr(n, a, d, s, r, hold):
    t = np.arange(n) / SR
    e = np.where(t < a, t / a, 1.0)
    e = np.where((t >= a) & (t < a + d), 1 - (1 - s) * (t - a) / d, e)
    e = np.where(t >= a + d, s, e)
    rel = t >= hold
    e = np.where(rel, e * np.exp(-(t - hold) / r), e)
    return e


# Progression: Dmaj9, Bm9, Gmaj9, A6/9 (sus feel) — voicings in MIDI notes.
CHORDS = [
    (38, [54, 57, 61, 64]),   # D: F#3 A3 C#4 E4
    (35, [54, 57, 61, 62]),   # Bm9: F#3 A3 C#4 D4
    (31, [54, 57, 59, 62]),   # Gmaj9: F#3 A3 B3 D4
    (33, [52, 57, 59, 64]),   # A6/9sus: E3 A3 B3 E4
]
ARP = [0, 2, 3, 1, 2, 3, 1, 2]

nbars = int(np.ceil(DUR / BAR)) + 1
drum_start = ev["drums_in"]
drum_bar0 = int(np.ceil((drum_start - 0.05) / BAR))
outro = ev["outro"]
last_full_bar = int(np.floor((outro + 1.5) / BAR))       # drums play up to here
end_bar = int(np.floor((DUR - 2.0) / BAR))               # the final chord's bar

pad = np.zeros((N, 2))
keys = np.zeros((N, 2))
bass = np.zeros((N, 2))
drums = np.zeros((N, 2))
sfx = np.zeros((N, 2))


def saw(f, n, detune_cents):
    t = np.arange(n) / SR
    ph = (f * 2 ** (detune_cents / 1200) * t + rng.random()) % 1.0
    return 2 * ph - 1


for b in range(nbars):
    t0 = b * BAR
    if t0 > DUR:
        break
    final = b >= end_bar
    root, notes = CHORDS[0] if final else CHORDS[b % 4]
    length = BAR * (2.6 if final else 1.25)
    n = int(length * SR)
    # Pad: detuned saws, filtered soft; overlaps into the next bar.
    for note in notes:
        f = midi(note)
        for ch, det in ((0, -6), (1, 6)):
            sig = (saw(f, n, det) + saw(f, n, -det * 0.5) + 0.5 * saw(f / 2, n, det * 0.3)) / 2.5
            e = env_adsr(n, 0.9, 0.5, 0.85, 0.9, length - 1.1)
            s = sig * e
            pad[int(t0 * SR):int(t0 * SR) + n, ch][: len(s)] += s[: max(0, N - int(t0 * SR))] * 0.05
    # Bass: sine + a little 2nd harmonic, on beat 1 and the "and" of 3.
    if b >= drum_bar0 - 1 or final:
        for off, dur in ((0, 1.6), (2.5, 1.2)) if not final else ((0, 4.0),):
            m = int(dur * BEAT * SR)
            tt = np.arange(m) / SR
            f = midi(root)
            sig = np.sin(2 * np.pi * f * tt) + 0.25 * np.sin(4 * np.pi * f * tt)
            e = env_adsr(m, 0.012, 0.2, 0.75, 0.12, dur * BEAT - 0.12)
            add(bass, sig * e, t0 + off * BEAT, 0.0, 0.32 if b >= drum_bar0 else 0.18)
    # Electric-piano arpeggio (FM), 8th notes; sparse in the intro and at the end.
    if not final:
        for k in range(8):
            if b < drum_bar0 and k % 2:
                continue
            note = notes[ARP[k] % 4] + 12
            f = midi(note)
            m = int(1.6 * SR)
            tt = np.arange(m) / SR
            idx = 1.8 * np.exp(-tt * 7)
            sig = np.sin(2 * np.pi * f * tt + idx * np.sin(2 * np.pi * f * tt)) * np.exp(-tt * 3.2)
            sig += 0.15 * np.sin(2 * np.pi * 2 * f * tt) * np.exp(-tt * 6)
            att = np.minimum(1, tt / 0.004)
            vel = 0.75 + 0.25 * ((k % 4) == 0) + rng.uniform(-0.08, 0.08)
            add(keys, sig * att, t0 + k * BEAT / 2 + rng.uniform(0, 0.008), 0.35 if k % 2 else -0.3, 0.085 * vel)
    else:
        for k, note in enumerate(sorted(notes) + [notes[-1] + 5]):
            f = midi(note + 12)
            m = int(3.5 * SR)
            tt = np.arange(m) / SR
            sig = np.sin(2 * np.pi * f * tt + 1.2 * np.exp(-tt * 5) * np.sin(2 * np.pi * f * tt)) * np.exp(-tt * 1.2)
            add(keys, sig, t0 + k * 0.11, -0.3 + k * 0.15, 0.075)
    # Drums.
    if drum_bar0 <= b <= last_full_bar:
        for beat in (0, 2):
            m = int(0.45 * SR)
            tt = np.arange(m) / SR
            f = 46 + 70 * np.exp(-tt * 28)
            kick = np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-tt * 7.5)
            kick += 0.3 * rng.standard_normal(m) * np.exp(-tt * 300)
            add(drums, kick, t0 + beat * BEAT, 0, 0.5)
        for beat in (1, 3):
            m = int(0.3 * SR)
            tt = np.arange(m) / SR
            nz = hp(lp(rng.standard_normal(m), 5200), 900) * np.exp(-tt * 18)
            body = np.sin(2 * np.pi * 185 * tt) * np.exp(-tt * 30)
            add(drums, nz * 0.6 + body * 0.35, t0 + beat * BEAT + 0.004, 0.05, 0.28)
        for k in range(8):
            m = int(0.09 * SR)
            tt = np.arange(m) / SR
            hat = hp(rng.standard_normal(m), 7500, 4) * np.exp(-tt * (55 if k % 2 else 80))
            add(drums, hat, t0 + k * BEAT / 2 + (0.012 if k % 2 else 0), 0.25, 0.2 if k % 2 else 0.1)
    # A soft swell into the drums.
    if b == drum_bar0 - 1:
        m = int(BAR * SR)
        tt = np.arange(m) / SR
        sw = lp(hp(rng.standard_normal(m), 2500), 9000) * (tt / BAR) ** 3
        add(drums, sw, t0, 0, 0.05)

# Pad ducks under the kick a little (a gentle pump).
duck = np.ones(N)
for b in range(drum_bar0, last_full_bar + 1):
    for beat in (0, 2):
        i = int((b * BAR + beat * BEAT) * SR)
        m = int(0.5 * SR)
        if i < N:
            seg = 1 - 0.35 * np.exp(-np.arange(min(m, N - i)) / SR * 9)
            duck[i:i + len(seg)] *= seg
pad = lp(pad, 2200) * duck[:, None]

# Space: an echo on the keys and a shared reverb.
d = int(BEAT * 0.75 * SR)
echo = np.zeros_like(keys)
echo[d:] += keys[:-d] * 0.32
echo[2 * d:] += keys[:-2 * d] * 0.12
keys_wet = keys + lp(echo[:, ::-1], 3500)
irn = int(2.6 * SR)
tt = np.arange(irn) / SR
ir = np.stack([lp(rng.standard_normal(irn), 6000) * np.exp(-tt * 2.6) for _ in range(2)], axis=1) * 0.03
send = pad * 0.5 + keys_wet * 0.45 + drums * 0.18
verb = np.stack([fftconvolve(send[:, c], ir[:, c])[:N] for c in range(2)], axis=1)
def db(x):
    return 20 * np.log10(np.sqrt(np.mean(x[int(8 * SR):int(50 * SR)] ** 2)) + 1e-9)


bass = hp(bass, 38)
drums = hp(drums, 40)
TARGET = {"pad": -27.0, "keys": -25.0, "bass": -27.5, "drums": -26.0}
stems = {"pad": pad, "keys": keys_wet, "bass": bass, "drums": drums}
for k, x in stems.items():
    g = 10 ** ((TARGET[k] - db(x)) / 20)
    print(f"{k}: {db(x):.1f} dB -> {TARGET[k]} (x{g:.2f})")
    stems[k] = x * g
verb = verb * 10 ** ((TARGET["pad"] + 2 - db(pad)) / 20)
music = sum(stems.values()) + verb
music = hp(music, 30)

# UI sounds: soft clicks and key ticks.
for t in ev["clicks"]:
    m = int(0.05 * SR)
    tt = np.arange(m) / SR
    c = (np.sin(2 * np.pi * 1900 * tt) * np.exp(-tt * 160) * 0.5 + hp(rng.standard_normal(m), 3000) * np.exp(-tt * 400) * 0.5)
    add(sfx, c, t - 0.01, 0, 0.16)
for t in ev["keys"]:
    m = int(0.03 * SR)
    tt = np.arange(m) / SR
    c = hp(rng.standard_normal(m), 2500) * np.exp(-tt * 260) + np.sin(2 * np.pi * 1300 * tt) * np.exp(-tt * 200) * 0.3
    add(sfx, c, t, rng.uniform(-0.1, 0.1), 0.07)

# The level is set from the approved mix (music + clicks); then the music alone is cut by 20 %.
ref = (music + sfx)[: int(DUR * SR)]
gain = 10 ** (-21 / 20) / np.sqrt(np.mean(ref[int(8 * SR):int(50 * SR)] ** 2))
mix = (music * 0.8 + sfx)[: int(DUR * SR)] * gain
# Fades: in over 1 s, out over the last 2.5 s.
n = len(mix)
fade = np.ones(n)
fi, fo = int(1.0 * SR), int(2.5 * SR)
fade[:fi] = np.linspace(0, 1, fi) ** 2
fade[-fo:] = np.linspace(1, 0, fo) ** 1.5
mix *= fade[:, None]
mix = np.where(np.abs(mix) > 0.7, np.sign(mix) * (0.7 + 0.25 * np.tanh((np.abs(mix) - 0.7) / 0.25)), mix)
print("peak", round(float(np.abs(mix).max()), 3))
wavfile.write(WORK / "music.wav", SR, (mix * 32767).astype(np.int16))
print("music", round(n / SR, 2), "s, bars", nbars, "drums", drum_bar0, "-", last_full_bar, "end bar", end_bar)
