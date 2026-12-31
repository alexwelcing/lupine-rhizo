"""Generate the cover art and the finite cage used in the printed note."""

import film as f
from PIL import Image


def plate():
    # Draw the measured fragment alone, with no unrelated labels or framing.
    f.cv = f.srf.getCanvas()
    f.cv.clear(f.paper)
    f.cv.save()
    f.cv.clipRect(f.sk.Rect.MakeLTRB(935, 134, 1808, 894))
    f.framework(5.47)
    f.cv.restore()
    img = Image.fromarray(f.buf[:, :, 2::-1])
    parts = img.crop((936, 136, 1807, 893))
    parts.save("assets/cage.png")
    f.cv.clear(f.paper)
    f.cv.save()
    f.cv.translate(0, -40)
    f.cv.clipRect(f.sk.Rect.MakeLTRB(935, 134, 1808, 894))
    f.framework(5.47)
    f.cv.restore()
    f.brand(59)
    f.label(1792, 90, "RHIZO    /    VIF × GLN", f.deep, size=29, align="r")
    f.line(120, 146, 1792, 146, f.grid, 2)
    f.label(121, 284, "A RESEARCH NOTE FOR SINAN GÖKMEN", f.blue, size=29)
    f.title(117, 469, "Where the", 143)
    f.title(117, 623, "count changes", 139, c=f.blue, fn="i")
    f.text(121, 755, "Crystal inertia and the two-row Müller bound", 41, f.ink, "r")
    f.line(120, 853, 1792, 853, f.grid, 2)
    f.dot(148, 920, 28, f.deep)
    f.stroke([(140, 908), (140, 932), (161, 920)], f.paper, 1, 1, True)
    f.label(205, 929, "WATCH THE FILM    /    02:00", f.ink, size=27)
    f.label(1792, 929, "IRMOF-1    /    SPRING MODEL", f.soft, align="r", size=24)
    Image.fromarray(f.buf[:992, :, 2::-1]).resize((1440, 744), Image.Resampling.LANCZOS).save(
        "cover.png"
    )


if __name__ == "__main__":
    plate()
