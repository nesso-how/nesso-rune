#!/usr/bin/env python3
r"""Records target/app.webp, the animation in the README, from the scene "readme".

Needs cargo and ffmpeg. Run it with a folder to keep the frames there, and look at them: the places
below are in points of the window, so they move when the interface does.

The README shows the one in the branch "media". This puts the new one there, in place of its only
commit:

    file=$(git hash-object -w target/app.webp)
    tree=$(printf '100644 blob %s\tapp.webp\n' "$file" | git mktree)
    git push --force origin "$(git commit-tree "$tree" -m "docs: animate the README"):refs/heads/media"
"""

import json
import os
import pathlib
import subprocess
import sys
import tempfile

# On a screen with 2 pixels per point it fills the 840 points of the roadmap below it, with the same
# corners and border.
SIZE, SCALE = (960, 640), 1.75
# Played faster than it is recorded, so the animations of the app are faster too.
RECORDED, PLAYED = 28, 40

STEPS = [
    ("wait", 0.8),
    ("move", 887, 602, 0.8),  # Read and edit
    ("click",),
    ("wait", 0.8),
    ("again", 3),  # the concepts of the agent, then its relations
    ("wait", 0.4),
    ("again", 3),
    ("wait", 0.4),
    ("again", 3),
    ("wait", 0.4),
    ("again", 1),
    ("wait", 0.3),
    ("again", 1),
    ("wait", 0.7),
    ("move", 457, 481, 0.5),  # Feedback
    ("click",),
    ("wait", 0.3),
    ("move", 840, 200, 0.6),  # its note
    ("click",),
    ("wait", 0.3),
    ("type", "It shows where an idea:"),
    ("key", "Enter"),
    ("type", "- **holds**"),
    ("key", "Enter"),  # the list goes on by itself
    ("type", "*breaks*"),
    ("wait", 0.5),
    ("move", 489, 468, 0.6),  # the dot on its corner
    ("press",),
    ("move", 465, 380, 0.8),  # Understanding
    ("release",),
    ("wait", 0.3),
    ("move", 800, 100, 0.6),  # the type of the relation
    ("click",),
    ("wait", 0.2),
    ("type", "refines"),
    ("key", "Enter"),
    ("wait", 0.4),
    ("move", 465, 380, 0.6),
    ("click",),
    ("wait", 1.2),
    ("move", 320, 20, 0.6),  # Review
    ("click",),
    ("wait", 0.7),
    ("move", 245, 160, 0.6),  # Start
    ("click",),
    ("wait", 1.0),
    ("move", 280, 600, 0.5),  # Show answer
    ("click",),
    ("wait", 1.6),
    ("move", 412, 600, 0.4),  # Good
    ("click",),
    ("wait", 0.8),
    ("move", 60, 108, 0.6),  # Graph
    ("click",),
    ("wait", 0.3),
    ("move", 100, 400, 0.6),
    ("wait", 2.5),
]


def play():
    """The events for Rune, and where the pointer is, as (time, x, y)."""
    time, x, y = 0.1, 500, 560
    events, places = [], [(0, x, y)]

    def add(kind, **more):
        events.append({"t": round(time, 4), "type": kind, **more})

    for step, *values in STEPS:
        if step == "move":
            *end, seconds = values
            start, count = (x, y), round(seconds * 60)
            for i in range(1, count + 1):
                part = i / count
                part *= part * (3 - 2 * part)  # starts and stops gently
                x, y = (a + (b - a) * part for a, b in zip(start, end))
                time += seconds / count
                add("move", x=x, y=y)
                places.append((time, x, y))
        elif step == "type":
            add("type", text=values[0], every=0.05)
            time += len(values[0]) * 0.05 + 0.1
        elif step == "key":
            add("key", name=values[0])
            time += 0.15
        elif step == "again":
            for _ in range(values[0]):
                add("key", name="z", cmd=True, shift=True)
        elif step == "wait":
            time += values[0]
        else:
            add({"press": "down", "release": "up"}.get(step, step), x=x, y=y)
            time += 0.05
    return events, places, time


def record(folder):
    events, places, seconds = play()
    (folder / "events.json").write_text(json.dumps(events))
    subprocess.run(["cargo", "build", "-p", "nesso-app"], check=True)
    app = ["target/debug/nesso", "--scene", "readme", "--theme", "light"]
    app += ["--size", "{}x{}".format(*SIZE), "--scale", str(SCALE)]
    app += ["--script", folder / "events.json", "--duration", f"{seconds:.2f}"]
    app += ["--fps", str(RECORDED), "--out", folder]
    english = {**os.environ, "NESSO_LANGUAGE": "en"}
    subprocess.run(app, check=True, stdin=subprocess.DEVNULL, env=english)

    pointer = []
    for time, x, y in places:
        x, y = round(x * SCALE), round(y * SCALE)
        pointer.append(f"{time * RECORDED / PLAYED:.4f} overlay x {x}, overlay y {y};")
    (folder / "pointer.txt").write_text("\n".join(pointer))

    width, height = (int(side * SCALE) for side in SIZE)
    # How far a pixel is outside the rounded edge.
    outside = f"hypot(max(abs(X+.5-{width}/2)-{width}/2+29,0),max(abs(Y+.5-{height}/2)-{height}/2+29,0))-29"
    one = f"color=black:s={width}x{height}:r={PLAYED},trim=end_frame=1"
    # The buttons macOS draws on a window: Rune leaves them out, or adds guides around them (--chrome).
    button = f"round(clip(X/{SCALE}/23,1,3))"
    inside = f"7*{SCALE}+.5-hypot(X+.5-23*{SCALE}*{button},Y+.5-20*{SCALE})"
    red, green, blue = (
        f"if(eq({button},1),{close},if(eq({button},2),{minimize},{zoom}))"
        for close, minimize, zoom in [(255, 254, 40), (95, 188, 200), (87, 46, 64)]
    )
    # The first frames are left out: the map isn't fitted to the window yet.
    # Fewer colors, too close to tell apart, make the file a quarter smaller. A lossy one would leave
    # traces of the frames before.
    fewer = "min(255,round(val/4)*4)"
    filters = f"""
        [0]sendcmd=f={folder}/pointer.txt[app];
        [app][1]overlay=format=gbrp[pointed];
        {one},format=rgba,geq=r=220:g=223:b=227:a='255*clip({outside}+2.5,0,1)'[border];
        [pointed][border]overlay=format=gbrp[bordered];
        {one},format=rgba,geq=r='{red}':g='{green}':b='{blue}':a='255*clip({inside},0,1)'[buttons];
        [bordered][buttons]overlay=format=gbrp,lutrgb=r='{fewer}':g='{fewer}':b='{fewer}'[framed];
        {one},format=gray,geq=lum='255*clip(.5-({outside}),0,1)'[shape];
        [framed][shape]alphamerge,trim=start_frame=6,setpts=PTS-STARTPTS,format=bgra
    """
    video = ["ffmpeg", "-y", "-loglevel", "error", "-framerate", str(PLAYED)]
    video += ["-i", folder / "frame_%04d.png", "-i", "scripts/pointer.png"]
    video += ["-filter_complex", filters, "-c:v", "libwebp_anim", "-lossless", "1", "-loop", "0"]
    subprocess.run([*video, "target/app.webp"], check=True)


if len(sys.argv) > 1:
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(parents=True)
    record(folder)
else:
    with tempfile.TemporaryDirectory() as folder:
        record(pathlib.Path(folder))
