"""Makes the speaker-detection fixture: two of macOS's own voices (Daniel and Samantha) taking turns
in a made-up garden-club chat, with silence between turns. Writes two-voices.m4a (16 kHz mono AAC)
and lines.json (each turn's words, times and the voice that said it).

Run on a Mac from this folder: python3 make-fixture.py
"""
import json
import os
import subprocess
import tempfile
import wave

RATE = 16000
GAP = 0.7
TURNS = [
    ("Daniel", "Good morning everyone, let's look at the pond plan for the spring."),
    ("Samantha", "Thanks. I walked round the beds yesterday and the soil is still very wet."),
    ("Daniel", "Then we should wait two more weeks before we plant the beans."),
    ("Samantha", "Agreed. I can order the seed potatoes in the meantime."),
    ("Daniel", "Lovely. Could you also ask about a second bench by the water?"),
    ("Samantha", "Yes, I will get a price from the timber yard this week."),
    ("Daniel", "Good. Next time we can choose the wood and the colour together."),
    ("Samantha", "Perfect, I will bring the catalogue and some samples along."),
]

here = os.path.dirname(os.path.abspath(__file__))
frames = bytearray()
lines = []
with tempfile.TemporaryDirectory() as tmp:
    for i, (voice, text) in enumerate(TURNS):
        part = os.path.join(tmp, f"{i}.wav")
        subprocess.run(["say", "-v", voice, "-o", part, "--file-format=WAVE", f"--data-format=LEI16@{RATE}", text], check=True)
        with wave.open(part) as w:
            assert w.getframerate() == RATE and w.getnchannels() == 1 and w.getsampwidth() == 2
            audio = w.readframes(w.getnframes())
        start = len(frames) / 2 / RATE
        frames += audio
        end = len(frames) / 2 / RATE
        lines.append({"text": text, "start": round(start, 3), "end": round(end, 3), "voice": voice})
        frames += bytes(int(GAP * RATE) * 2)
    whole = os.path.join(tmp, "whole.wav")
    with wave.open(whole, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(bytes(frames))
    out = os.path.join(here, "two-voices.m4a")
    if os.path.exists(out):
        os.remove(out)
    subprocess.run(["afconvert", "-f", "m4af", "-d", "aac", "-b", "48000", whole, out], check=True)
with open(os.path.join(here, "lines.json"), "w") as f:
    json.dump(lines, f, indent=2)
    f.write("\n")
print(f"{len(lines)} turns, {len(frames) / 2 / RATE:.1f} s")
