"""Convert the launch icon to release formats with rsvg-convert and Pillow."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from subprocess import check_output

from PIL import Image

HERE = Path(__file__).resolve().parent
source = HERE.parents[1] / "assets/lupine.svg"


def render(size, padding=0):
    png = check_output([
        "rsvg-convert", "--width", str(size - padding * 2), "--page-width", str(size),
        "--page-height", str(size), "--top", str(padding), "--left", str(padding), source,
    ])
    return Image.open(BytesIO(png)).convert("RGBA")


icon = render(1024)
icon.save(HERE / "lupine.png")
render(256).save(HERE / "lupine-256.png")
sizes = [(side, side) for side in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
icon.save(HERE / "lupine.ico", sizes=sizes)
# Match the macOS Dock's inset tile.
render(1024, 100).save(HERE / "lupine.icns")
(HERE / "source.sha256").write_text(sha256(source.read_bytes()).hexdigest() + "\n", encoding="ascii")
