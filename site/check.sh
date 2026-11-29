#!/usr/bin/env bash
set -uo pipefail
SITE=$(cd "$(dirname "$0")" && pwd)
python3 - "$SITE" <<'PY'
import subprocess, sys, tempfile
from html.parser import HTMLParser
from pathlib import Path

site = Path(sys.argv[1])
media = site / "media"
errors = []

for webm in sorted(media.glob("*.webm")):
    for ext in ("mp4", "webp"):
        if not (media / f"{webm.stem}.{ext}").is_file():
            errors.append(f"{webm.stem}: no {ext}")

hero = [media / "hero.webm", media / "hero.webp"]
if all(p.is_file() for p in hero):
    size = sum(p.stat().st_size for p in hero)
    if size >= 1.5 * 1024 * 1024:
        errors.append(f"hero: video and poster are {size / 1048576:.2f} MB, limit 1.5")

page = [p for p in site.glob("*") if p.suffix in (".html", ".css", ".js", ".svg")]
page += list(media.glob("*.webp")) + list(media.glob("*.webm"))
total = sum(p.stat().st_size for p in page if p.is_file())
if total >= 12 * 1024 * 1024:
    errors.append(f"page weighs {total / 1048576:.2f} MB, limit 12")

def frame(src, out, last):
    args = ["ffmpeg", "-loglevel", "error", "-y"]
    args += ["-sseof", "-0.2"] if last else []
    args += ["-i", str(src), "-frames:v", "1", "-update", "1", str(out)]
    subprocess.run(args, check=True)

with tempfile.TemporaryDirectory() as tmp:
    for clip in sorted(list(media.glob("*.webm")) + list(media.glob("*.mp4"))):
        a, b = Path(tmp) / "a.png", Path(tmp) / "b.png"
        try:
            frame(clip, a, False)
            frame(clip, b, True)
        except subprocess.CalledProcessError:
            errors.append(f"{clip.name}: cannot read frames")
            continue
        r = subprocess.run(["magick", "compare", "-metric", "AE", "-fuzz", "19%", str(a), str(b), "null:"], capture_output=True, text=True)
        out = r.stderr.strip()
        try:
            changed = float(out.split()[0])
        except (IndexError, ValueError):
            errors.append(f"{clip.name}: cannot compare frames ({out})")
            continue
        if changed > 100:
            errors.append(f"{clip.name}: {changed:.0f} pixels differ between the last frame and the first, does not loop")

index = site / "index.html"
if index.is_file():
    class Videos(HTMLParser):
        def __init__(self):
            super().__init__()
            self.videos = []
            self.current = None
        def handle_starttag(self, tag, attrs):
            a = dict(attrs)
            if tag == "video":
                self.current = {"attrs": a, "sources": []}
                self.videos.append(self.current)
            elif tag == "source" and self.current is not None:
                self.current["sources"].append(a)
        def handle_endtag(self, tag):
            if tag == "video":
                self.current = None
    v = Videos()
    v.feed(index.read_text(encoding="utf-8"))
    for i, video in enumerate(v.videos):
        a = video["attrs"]
        name = a.get("poster", f"video {i + 1}")
        for need in ("width", "height", "poster"):
            if need not in a:
                errors.append(f"{name}: video has no {need}")
        webm = next((s.get("src") for s in video["sources"] if s.get("type") == "video/webm"), None)
        if webm and (site / webm).is_file() and "width" in a and "height" in a:
            r = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", str(site / webm)], capture_output=True, text=True)
            fw, fh = (int(n) for n in r.stdout.strip().split(","))
            if abs(int(a["width"]) * fh - int(a["height"]) * fw) > fw:
                errors.append(f"{name}: markup is {a['width']}x{a['height']} but the clip is {fw}x{fh}")
        types = [s.get("type", "") for s in video["sources"]]
        if types[:2] != ["video/webm", "video/mp4"]:
            errors.append(f"{name}: sources must be webm then mp4, got {types}")
        for ref in [a.get("poster")] + [s.get("src") for s in video["sources"]]:
            if ref and not (site / ref).is_file():
                errors.append(f"{name}: missing file {ref}")

for e in errors:
    print(e)
sys.exit(1 if errors else 0)
PY
