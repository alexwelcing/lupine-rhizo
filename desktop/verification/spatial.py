#!/usr/bin/env python3
"""Check eight desktop pages in headless Chromium and replay the AgCu example.

Run after desktop/cloudflare/build_web.py. Requires Python Playwright and
Chromium (system install or python -m playwright install chromium).

    python3 desktop/verification/spatial.py --screenshots /tmp/lupine-layout

Only the locally built static bundle is served, on a temporary loopback port.
The test never contacts the live service or starts a cloud workload.
"""

import argparse
import json
import re
import shutil
import sys
import threading
from contextlib import contextmanager
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import Error, sync_playwright

DIST = Path(__file__).resolve().parents[1] / "cloudflare" / "dist"
VIEWPORTS = [(1600, 1050), (1280, 900), (1024, 800)]
# These labels belong to the content, never the common left rail or top index.
# Return to the observatory last so a broken Ctrl+1 cannot pass on initial boot.
PAGES = [
    (2, "precision", "SELECTED PAIR"),
    (3, "elastic", "Compared with"),
    (4, "falsification", "Verify ledgers offline"),
    (5, "durable", "Verify offline replay"),
    (6, "dimer", "REDUCED-UNIT SYMPLECTIC OBSERVABLES"),
    (7, "colophon", "Methods and sources"),
    (8, "periodic", "+1.318 THz"),
    (1, "observatory", "With Lupine"),
]

# Native Shell uses absolute .nsh-v layout boxes with separately positioned
# .nsh-run spans. Range measures rendered text, including runs in narrow boxes.
# Include content below the fold. The app owns its own vertical scrolling.
MEASURE = """() => {
    const root = document.querySelector('#app .nsh-root');
    if (!root) throw new Error('Missing Native Shell root');
    const failures = [];
    const record = (kind, child, parent, delta) => {
        if (delta <= 1.5) return;
        failures.push({
            kind, excess_px: Number(delta.toFixed(2)),
            label: (child.getAttribute('aria-label') || child.textContent)
                .trim().replace(/\\s+/g, ' ').slice(0, 95),
            parent_px: Number(parent.width.toFixed(2))
        });
    };
    let boxes = 0, texts = 0;
    const range = document.createRange();
    for (const el of root.querySelectorAll('.nsh-v, .nsh-run, [data-lupi-stage], [data-lupi-stage] *')) {
        if (!el.getClientRects().length || getComputedStyle(el).visibility === 'hidden') continue;
        const parent = el.parentElement.getBoundingClientRect();
        if (el.classList.contains('nsh-run')) {
            range.selectNodeContents(el);
            for (const line of range.getClientRects()) {
                texts++;
                record('text', el, parent, line.right - parent.right);
            }
        } else {
            const box = el.getBoundingClientRect();
            boxes++;
            record('box', el, parent, box.right - parent.right);
            if (el.matches('button')) {
                range.selectNodeContents(el);
                for (const line of range.getClientRects()) {
                    texts++;
                    record('text', el, box, line.right - box.right);
                }
            }
        }
    }
    const width = document.documentElement.scrollWidth;
    if (width > innerWidth) failures.push({kind: 'document', excess_px: width - innerWidth});
    return {boxes, texts, document_width: width, overflows: failures.length, examples: failures.slice(0, 12)};
}"""

STAGE = """() => {
    const stage = document.querySelector('[data-lupi-stage="webgl2"]');
    if (!stage) return {passed: false, reason: 'missing WebGL2 stage'};
    const r = stage.getBoundingClientRect();
    const gl = stage.querySelector('canvas')?.getContext('webgl2');
    const webgl = !!gl && !gl.isContextLost() && gl.drawingBufferWidth > 0 && gl.drawingBufferHeight > 0;
    return {height: r.height, width: r.width, bottom: r.bottom, webgl,
            passed: webgl && r.height >= 460 && r.width > 0 && r.top >= 0 && r.bottom <= innerHeight};
}"""

# A clipped control can have a full bounding box inside the viewport. Measure
# intersection through all clipping ancestors before any click or scroll.
CONTROL = """button => new Promise(resolve => {
    const observer = new IntersectionObserver(([entry]) => {
        observer.disconnect();
        const {height, width} = entry.boundingClientRect;
        const ratio = entry.intersectionRatio;
        resolve({height, visible_height: entry.intersectionRect.height, ratio,
                 passed: height > 0 && width > 0 && ratio === 1});
    });
    observer.observe(button);
})"""


class StaticFiles(SimpleHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass


@contextmanager
def local_site(directory):
    if not (directory / "index.html").is_file():
        raise FileNotFoundError("Build desktop/cloudflare/dist with build_web.py first.")
    handler = partial(StaticFiles, directory=str(directory))
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/"
        finally:
            server.shutdown()
            thread.join(timeout=3)


def settle(page):
    page.evaluate("""async () => {
        await document.fonts.ready;
        for (let i = 0; i < 3; ++i) await new Promise(requestAnimationFrame);
    }""")


def check_mode_file(page, report):
    """Save without a mounted WebGL stage. Verify again after switching structures."""
    def choose(label):
        page.get_by_role("button", name=label, exact=True).first.click()

    def open_study(content):
        with page.expect_file_chooser() as dialog:
            choose("Open study")
        dialog.value.set_files({"name": "test.lupine.json", "mimeType": "application/json", "buffer": content})

    choose("4³")
    page.get_by_text("−0.316 THz", exact=True).first.wait_for(state="visible")
    with page.expect_download() as download:
        choose("Save mode study")
    document = download.value.path().read_bytes()
    data = json.loads(document)
    if (data["case"] != "first-B1-AgCu-mode" or data["grid"] != 4
            or data["scan"]["decision"] != "negative" or data["minimum_repeat_images"] != 4):
        report["errors"].append("Saved mode study has the wrong selection or result")
    choose("Later AgCu")
    open_study(document)
    page.get_by_text("Verified the mode study", exact=False).first.wait_for(state="visible")
    page.get_by_text("−0.316 THz", exact=True).first.wait_for(state="visible")
    choose("Reset example")
    open_study(document.replace(b'"negative"', b'"positive"'))
    page.get_by_text("Periodic study changed", exact=False).first.wait_for(state="visible")
    page.get_by_text("+1.318 THz", exact=True).first.wait_for(state="visible")
    page.keyboard.press("Escape")
    report["mode_file"] = "Replayed saved 4³ result and rejected an edited decision"


def check_periodic(page, report, screenshots):
    """Exercise the navigation control and the grid-dependent evidence after Ctrl+8."""
    size = f"{page.viewport_size['width']}x{page.viewport_size['height']}"
    errors = report["errors"]
    steps = report.setdefault("periodic", {})[size] = []

    def grid(name):
        return page.get_by_role("button", name=name, exact=True).or_(
            page.get_by_role("tab", name=name, exact=True)
        )

    if page.viewport_size["width"] < 900:
        lens = page.get_by_role("button", name="PERIODIC MODES", exact=True)
    else:
        # The compact rail adds the physical scale to the tab's accessible name.
        lens = page.get_by_role("tab", name=re.compile(r"^V · PERIODIC MODES(?: \(.+\))?$"))
    if not lens.evaluate(CONTROL)["passed"]:
        errors.append(f"{size} periodic modes control is clipped")
    lens.click()
    for name, selected, expected in (
        ("initial", "2³", "+1.318 THz"),
        ("4³", "4³", "−0.316 THz"),
        ("8³", "8³", "−0.316 THz"),
        ("Later AgCu", "8³", "+0.157 THz"),
        ("Reset example", "2³", "+1.318 THz"),
    ):
        if name == selected:
            grid(name).click()
        elif name != "initial":
            page.get_by_role("button", name=name, exact=True).click()
        page.get_by_text(expected, exact=True).first.wait_for(state="visible")
        settle(page)
        # The two finer grids have the same minimum. A stale 4³ view must fail.
        active = [g for g in ("2³", "4³", "8³") if grid(g).get_attribute("aria-selected") == "true"]
        if active != [selected]:
            errors.append(f"{size} after {name} expected grid {selected}, found {active}")
        result = page.evaluate(MEASURE)
        steps.append({"step": name, "active": active, "minimum": expected, **result})
        if not result["boxes"] or not result["texts"] or result["overflows"]:
            errors.append(f"{size} periodic layout failed after {name}")
        if screenshots and name in ("8³", "Later AgCu"):
            suffix = "later" if name == "Later AgCu" else "refined"
            page.screenshot(path=screenshots / f"{size}-periodic-{suffix}.png")


def check_size(browser, url, width, height, screenshots):
    size = f"{width}x{height}"
    report = {"size": size, "pages": [], "errors": [], "passed": False}
    errors = report["errors"]
    context = browser.new_context(
        viewport={"width": width, "height": height},
        device_scale_factor=1,
        service_workers="block",
    )
    try:
        context.route(
            "**/*",
            lambda route: route.continue_() if route.request.url.startswith(url) else route.abort(),
        )
        page = context.new_page()
        page.set_default_timeout(30_000)
        page.on("pageerror", lambda err: errors.append(str(err)))
        page.goto(url, wait_until="domcontentloaded")
        page.wait_for_function("window.__lupineReady || window.__lupineErrors?.length")
        if not page.evaluate("window.__lupineReady"):
            errors.extend(page.evaluate("window.__lupineErrors"))
            return report
        page.locator("#boot-banner").wait_for(state="hidden")
        page.locator('[data-lupi-stage="webgl2"]').first.wait_for(state="visible")
        settle(page)
        report["boot"] = page.evaluate(STAGE)
        if not report["boot"]["passed"]:
            errors.append("Boot stage failed WebGL2 or viewport requirements")
        controls = report["boot"]["controls"] = {}
        for label in ("Ghost Diff", "Camera view FIT", "Optics & Slice ▾"):
            button = page.get_by_role("button", name=label, exact=True)
            if button.count() != 1:
                controls[label] = {"passed": False, "reason": "missing or duplicate button"}
            else:
                controls[label] = button.evaluate(CONTROL)
            if not controls[label]["passed"]:
                errors.append(f"Boot control missing or clipped: {label}")
                report["boot"]["passed"] = False
        if screenshots:
            page.screenshot(path=screenshots / f"{size}-boot.png")
        for key, name, label in PAGES:
            page.keyboard.press(f"Control+{key}")
            page.get_by_text(label, exact=True).first.wait_for(state="visible")
            if name == "colophon":
                page.get_by_text("Periodic Gaussian pair", exact=True).first.wait_for(state="visible")
                page.get_by_text("All three differences are within tolerance", exact=True).first.wait_for(
                    state="visible"
                )
            settle(page)
            # A distinct label must be present for only the requested page.
            visible = [
                n for _, n, text in PAGES if page.get_by_text(text, exact=True).first.is_visible()
            ]
            if visible != [name]:
                errors.append(f"Ctrl+{key} expected {name}, found {visible}")
            result = page.evaluate(MEASURE)
            report["pages"].append({"shortcut": key, "name": name, **result})
            if not result["boxes"] or not result["texts"] or result["overflows"]:
                errors.append(f"Ctrl+{key} ({name}) failed layout checks")
            if screenshots:
                page.screenshot(path=screenshots / f"{size}-{key}-{name}.png")
        check_periodic(page, report, screenshots)
        if width == max(w for w, _ in VIEWPORTS):
            check_mode_file(page, report)
        if width == min(w for w, _ in VIEWPORTS):
            # Also exercise the wrapped navigation under 900 px. The desktop
            # stage's above-the-fold requirement does not apply at this width.
            page.keyboard.press("Control+1")
            page.locator('[data-lupi-stage="webgl2"]').first.wait_for(state="visible")
            page.set_viewport_size({"width": 490, "height": 720})
            settle(page)
            check_periodic(page, report, screenshots)
        errors.extend(page.evaluate("window.__lupineErrors || []"))
        report["passed"] = not errors
    except Error as exc:
        errors.append(str(exc))
        if screenshots:
            page.screenshot(path=screenshots / f"{size}-failure.png")
    finally:
        context.close()
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--screenshots", type=Path)
    parser.add_argument("--chromium", default=shutil.which("chromium"))
    parser.add_argument("--dist", type=Path, default=DIST)
    args = parser.parse_args()
    if args.screenshots:
        args.screenshots.mkdir(parents=True, exist_ok=True)
    with local_site(args.dist) as url, sync_playwright() as playwright:
        browser = playwright.chromium.launch(
            executable_path=args.chromium,
            headless=True,
            args=[
                "--use-gl=angle",
                "--use-angle=swiftshader",
                "--enable-unsafe-swiftshader",
                "--disable-background-networking",
            ],
        )
        try:
            sizes = [check_size(browser, url, w, h, args.screenshots) for w, h in VIEWPORTS]
        finally:
            browser.close()
    passed = all(result["passed"] for result in sizes)
    print(json.dumps({"passed": passed, "viewports": sizes}, indent=2))
    return 0 if passed else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (Error, OSError) as exc:
        sys.exit(f"Spatial verification could not run. {exc}")
