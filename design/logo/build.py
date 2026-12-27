"""Draw every icon from the geometry in mark.py. Usage: python build.py (needs Pillow and Microsoft Edge)."""

import subprocess
import tempfile
import pathlib
from PIL import Image
import mark as m

ROOT = pathlib.Path(__file__).resolve().parents[2]
HERE = pathlib.Path(__file__).parent
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
WEB = ROOT / "web/public"
APP = ROOT / "apps/desktop/src-tauri/icons"


def render(svg, n=1024):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        t = pathlib.Path(t)
        (t / "a.html").write_text(
            f"<style>body{{margin:0}}svg{{display:block;width:{n}px;height:{n}px}}</style>{svg}",
            encoding="utf8",
        )
        subprocess.run(
            [
                EDGE,
                "--headless=new",
                "--disable-gpu",
                "--hide-scrollbars",
                "--force-device-scale-factor=1",
                "--default-background-color=00000000",
                f"--user-data-dir={t / 'p'}",
                f"--window-size={n},{n + 200}",
                f"--screenshot={t / 'a.png'}",
                (t / "a.html").as_uri(),
            ],
            check=True,
            capture_output=True,
            timeout=60,
        )
        i = Image.open(t / "a.png").convert("RGBA").crop((0, 0, n, n))
        # Only the base plate's edge is semi-transparent; unify it to the plate color to avoid a
        # light fringe
        al = i.getchannel("A")
        c = Image.merge("RGB", i.split()[:3])
        c.paste((11, 11, 13), mask=al.point(lambda v: 255 if v < 255 else 0))
        c.putalpha(al)
        return c


main = m.icon()
small = m.icon(size=0.7, rx=21)  # Enlarge the mark a little at 24 px and below
M, S = render(main), render(small)
MASK = render(m.icon(rx=0, size=0.46))
APPLE = render(m.icon(rx=0, size=0.56))
fit = lambda i, n: i.resize((n, n), Image.LANCZOS)
at = lambda n: fit(S if n <= 24 else M, n)
(WEB / "icon.svg").write_text(m.icon(size=0.64) + "\n", encoding="utf8", newline="\n")
for n in (192, 512):
    at(n).save(WEB / f"icons/icon-{n}.png", optimize=True)
fit(MASK, 512).save(WEB / "icons/maskable-512.png", optimize=True)
fit(APPLE, 180).save(WEB / "icons/apple-touch-icon.png", optimize=True)
for f, n in (("32x32", 32), ("128x128", 128), ("128x128@2x", 256), ("icon", 512)):
    at(n).save(APP / f"{f}.png", optimize=True)
sizes = (16, 20, 24, 32, 40, 48, 64, 256)
fr = [at(n) for n in sizes]
fr[-1].save(APP / "icon.ico", sizes=[(n, n) for n in sizes], append_images=fr[:-1])
# macOS icons need padding around them
mac = Image.new("RGBA", (1024, 1024))
mac.paste(fit(M, 824), (100, 100))
mac.save(APP / "icon.icns")
(HERE / "keyup-mark.svg").write_text(m.bare("#0b0b0d") + "\n", encoding="utf8")
(HERE / "keyup-mark-white.svg").write_text(m.bare("#fff") + "\n", encoding="utf8")
(HERE / "keyup-icon.svg").write_text(main + "\n", encoding="utf8")
