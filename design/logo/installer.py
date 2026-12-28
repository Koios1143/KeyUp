"""Draw the side and header images of the installer. Usage: python installer.py (needs Pillow and Microsoft Edge)."""

import subprocess
import tempfile
import pathlib
from PIL import Image
import mark as m

OUT = pathlib.Path(__file__).resolve().parents[2] / "apps/desktop/src-tauri/windows"
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
BG = "#0b0b0d"
x0, y0, x1, y1 = m.BOX


def put(w, x, y, o=1):
    s = w / (x1 - x0)
    return f'<g opacity="{o}" transform="translate({x} {y}) scale({s:.4f}) translate({-x0} {-y0})">{m.mark()}</g>'


def save(name, w, h, body, n=2):
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="{BG}"/>{body}</svg>'
    k = 4
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        t = pathlib.Path(t)
        (t / "a.html").write_text(
            f"<style>body{{margin:0}}svg{{display:block;width:{w * k}px;height:{h * k}px}}</style>{svg}",
            encoding="utf8",
        )
        subprocess.run(
            [
                EDGE,
                "--headless=new",
                "--disable-gpu",
                "--hide-scrollbars",
                "--force-device-scale-factor=1",
                f"--user-data-dir={t / 'p'}",
                f"--window-size={w * k},{h * k + 200}",
                f"--screenshot={t / 'a.png'}",
                (t / "a.html").as_uri(),
            ],
            check=True,
            capture_output=True,
            timeout=60,
        )
        Image.open(t / "a.png").convert("RGB").crop((0, 0, w * k, h * k)).resize(
            (w * n, h * n), Image.LANCZOS
        ).save(OUT / name)


# The right edge matches the background color, joining the text area beside it
save("sidebar.bmp", 164, 314, put(250, -76, 96, 0.07) + put(62, 30, 34))
save("header.bmp", 150, 57, put(24, 106, 16))
