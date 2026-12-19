"""Convert the launch icon to release formats with librsvg (rsvg-convert or gi.repository.Rsvg) and Pillow."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import shutil
from subprocess import check_call, check_output
import tempfile

from PIL import Image

HERE = Path(__file__).resolve().parent
source = HERE.parents[1] / "assets/lupine.svg"


def render_svg_png(draw_size, page_size, padding):
    if shutil.which("rsvg-convert"):
        return check_output([
            "rsvg-convert",
            "--width", str(draw_size),
            "--page-width", str(page_size),
            "--page-height", str(page_size),
            "--top", str(padding),
            "--left", str(padding),
            str(source),
        ])
    try:
        import cairo
        import gi

        gi.require_version("Rsvg", "2.0")
        from gi.repository import Rsvg

        handle = Rsvg.Handle.new_from_file(str(source))
        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, page_size, page_size)
        ctx = cairo.Context(surface)
        viewport = Rsvg.Rectangle()
        viewport.x = float(padding)
        viewport.y = float(padding)
        viewport.width = float(draw_size)
        viewport.height = float(draw_size)
        if not handle.render_document(ctx, viewport):
            raise RuntimeError("librsvg failed to render lupine.svg")
        buf = BytesIO()
        surface.write_to_png(buf)
        return buf.getvalue()
    except (ImportError, KeyError, TypeError, RuntimeError):
        if shutil.which("inkscape"):
            with tempfile.TemporaryDirectory() as tmp:
                raw_png = Path(tmp) / "icon.png"
                check_call([
                    "inkscape",
                    str(source),
                    "--export-type=png",
                    f"--export-filename={raw_png}",
                    "-w", str(draw_size),
                    "-h", str(draw_size),
                ])
                drawn = Image.open(raw_png).convert("RGBA")
                canvas = Image.new("RGBA", (page_size, page_size), (0, 0, 0, 0))
                canvas.paste(drawn, (padding, padding), drawn)
                buf = BytesIO()
                canvas.save(buf, format="PNG")
                return buf.getvalue()
        raise


def render(size, padding=0):
    draw_size = size - padding * 2
    png = render_svg_png(draw_size, size, padding)
    return Image.open(BytesIO(png)).convert("RGBA")


icon = render(1024)
icon.save(HERE / "lupine.png")
render(256).save(HERE / "lupine-256.png")
sizes = [(side, side) for side in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
icon.save(HERE / "lupine.ico", sizes=sizes)
# Match the macOS Dock's inset tile.
render(1024, 100).save(HERE / "lupine.icns")
(HERE / "source.sha256").write_text(sha256(source.read_bytes()).hexdigest() + "\n", encoding="ascii")
