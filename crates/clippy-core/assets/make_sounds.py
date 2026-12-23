"""Regenerates the built-in notification sounds (48 kHz mono WAV, stdlib only)."""
import math, random, struct, wave
from pathlib import Path

R = 48000


def tone(freq, at, decay, amp=1.0, attack=0.004):
    def f(t):
        t -= at
        if t < 0:
            return 0.0
        env = min(t / attack, 1.0) * math.exp(-t / decay)
        return amp * env * (math.sin(2 * math.pi * freq * t) + 0.18 * math.sin(4 * math.pi * freq * t))
    return f


def click(rng, at, decay, amp):
    state = [0.0]
    def f(t):
        # One-pole low-pass keeps the noise soft instead of hissy.
        state[0] += 0.35 * (rng.uniform(-1, 1) - state[0])
        return amp * state[0] * math.exp(-(t - at) / decay) if t >= at else 0.0
    return f


def write(name, secs, parts, peak):
    n = int(R * secs)
    s = [sum(p(i / R) for p in parts) for i in range(n)]
    fade = int(R * 0.01)
    s = [v * min(1.0, (n - i) / fade) for i, v in enumerate(s)]
    k = peak / max(abs(v) for v in s)
    with wave.open(str(Path(__file__).with_name(name)), "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(R)
        w.writeframes(b"".join(struct.pack("<h", int(v * k * 32767)) for v in s))


rng = random.Random(7)
write("chime.wav", 0.50, [tone(880, 0, 0.09), tone(1318.5, 0.09, 0.12)], 0.5)
write("shutter.wav", 0.16, [click(rng, 0, 0.008, 1.0), click(rng, 0.065, 0.014, 0.8)], 0.6)
write("ping.wav", 0.12, [tone(1760, 0, 0.022, attack=0.001)], 0.5)
write("game.wav", 0.40, [tone(330, 0, 0.10, attack=0.012)], 0.4)
