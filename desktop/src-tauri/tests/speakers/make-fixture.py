"""Makes the speaker-detection fixtures: macOS's own voices taking turns in made-up garden-club
chats, with silence between turns. For each fixture named on the command line (all when none) it
writes <name>.m4a (16 kHz mono AAC) and <name>.lines.json (each turn's words, times and voice).

  two-voices    Daniel and Samantha, 8 turns
  three-voices  Daniel, Samantha and Moira, 14 turns, one under a second long, so the grouping
                counts voices from at least 10 measured lines (its eigengap path)

Run on a Mac from this folder: python3 make-fixture.py [name ...]
The expected output of the earlier app's own code is made by the ignored test
`speaker_fixture_expected_for_new_app` in the earlier app (see its doc comment).
"""
import json
import os
import subprocess
import sys
import tempfile
import wave

RATE = 16000
GAP = 0.7
FIXTURES = {
    "two-voices": [
        ("Daniel", "Good morning everyone, let's look at the pond plan for the spring."),
        ("Samantha", "Thanks. I walked round the beds yesterday and the soil is still very wet."),
        ("Daniel", "Then we should wait two more weeks before we plant the beans."),
        ("Samantha", "Agreed. I can order the seed potatoes in the meantime."),
        ("Daniel", "Lovely. Could you also ask about a second bench by the water?"),
        ("Samantha", "Yes, I will get a price from the timber yard this week."),
        ("Daniel", "Good. Next time we can choose the wood and the colour together."),
        ("Samantha", "Perfect, I will bring the catalogue and some samples along."),
    ],
    "three-voices": [
        ("Daniel", "Right, the seed swap. We need tables, a sign and somebody on the door."),
        ("Moira", "I can bring two folding tables from the church hall on Saturday morning."),
        ("Samantha", "And I will paint the sign, something bright so people see it from the lane."),
        ("Daniel", "Lovely. Who would like to stand at the door and hand out the labels?"),
        ("Moira", "Yes."),
        ("Samantha", "Moira on the door, then. I will help with the tables after the sign is up."),
        ("Daniel", "Good. What about the tomato seedlings that came up in the greenhouse?"),
        ("Moira", "There are about forty of them, far too many for our own beds this year."),
        ("Samantha", "We could put them in small pots and give them away at the swap."),
        ("Daniel", "That is a fine idea. I will find some pots in the shed this week."),
        ("Moira", "Do not forget the watering can, the old one has a crack along the side."),
        ("Samantha", "I saw a cheap one at the market, I can pick it up on Thursday."),
        ("Daniel", "Then we are nearly ready. Let's meet again on Friday evening to check."),
        ("Moira", "Friday suits me, I will bring the list of everyone who signed up."),
    ],
}

here = os.path.dirname(os.path.abspath(__file__))
for name in sys.argv[1:] or list(FIXTURES):
    frames = bytearray()
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for i, (voice, text) in enumerate(FIXTURES[name]):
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
        out = os.path.join(here, f"{name}.m4a")
        if os.path.exists(out):
            os.remove(out)
        subprocess.run(["afconvert", "-f", "m4af", "-d", "aac", "-b", "48000", whole, out], check=True)
    with open(os.path.join(here, f"{name}.lines.json"), "w") as f:
        json.dump(lines, f, indent=2)
        f.write("\n")
    print(f"{name}: {len(lines)} turns, {len(frames) / 2 / RATE:.1f} s")
