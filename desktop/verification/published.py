"""Exercise the actual 0.2.0 packages on disposable Windows and macOS runners.

The install test writes the runner account's Windows Start menu and uninstall
key. It refuses developer machines and any existing installation. Only the
public reference window belonging to the test child is eligible for capture.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from desktop import exercise, require

BASE = "https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/"
MAC = "Lupine-0.2.0-macos-universal-experimental.zip"
WIN = "Lupine-0.2.0-windows-x86_64.zip"
SETUP = "Lupine-0.2.0-windows-x86_64-setup.exe"
# Microsoft.msmpi 10.1.12498.52 from Microsoft's WinGet manifest.
MPI = "msmpisetup.exe"
MPI_URL = "https://download.microsoft.com/download/7/2/7/72731ebb-b63c-4170-ade7-836966263a8f/"
PINS = {
    MPI: "47443829114d8d8670f77af98939fe876d33eceb35d0ce4e0e85efeec4d87213",
    MAC: "b40751b7e0172504f90bc298c0a47f41307b0f7518b553f2bc1d7bdc77924d72",
    WIN: "56494af8a043112e89ea805e6035eeb93c8ca2885caf742e551ebfe1fe8cb133",
    SETUP: "dc6f6320038907ef48e1cce60fab498b392da3aa0c05ade9eaf6f4874be116f4",
}


def download(root, name):
    path = root / name
    origin = MPI_URL if name == MPI else BASE
    with urllib.request.urlopen(origin + name, timeout=90) as response:
        data = response.read(32 * 1024 * 1024)
    digest = hashlib.sha256(data).hexdigest()
    require(digest == PINS[name], f"Unexpected bytes for {name}")
    print(f"Checked {name}  {digest}", flush=True)
    path.write_bytes(data)
    return path


def run(*command, timeout=90):
    subprocess.run(list(command), check=True, timeout=timeout)


def windows_install(root, portable):
    import winreg

    home = Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Lupine"
    shortcut = Path(os.environ["APPDATA"]) / r"Microsoft\Windows\Start Menu\Programs\Lupine.lnk"
    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.lupine.Lupine"

    def registration():
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as uninstall:
                return Path(winreg.QueryValueEx(uninstall, "InstallLocation")[0])
        except FileNotFoundError:
            return None

    require(not home.exists() and not shortcut.exists() and registration() is None,
            "Existing Lupine installation or shortcut")
    setup = download(root, SETUP)
    run(setup, "/S")
    exe = home / "Lupine.exe"
    require(registration() == home and shortcut.is_file(), "Missing registration or shortcut")
    require(exe.read_bytes() == portable.read_bytes(), "Setup and portable executables differ")
    keep = home / "custom.csv"
    keep.write_bytes(b"base_ev,frame_ev\n-5,-4\n")
    run(setup, "/S")
    require(exe.read_bytes() == portable.read_bytes(), "Reinstall changed the executable")
    run(exe, "--self-test")
    uninstaller = home / "Uninstall.exe"
    run(uninstaller, "/S")
    for _ in range(60):
        if not any(p.exists() for p in (exe, shortcut, uninstaller)) and registration() is None:
            break
        time.sleep(0.5)
    else:
        raise RuntimeError("Windows removal left the program, shortcut or registry entry behind")
    require(keep.read_bytes() == b"base_ev,frame_ev\n-5,-4\n", "The user's file changed")
    print("Install, registration, reinstall, removal and preservation of a user file passed.")


def windows_window(pid):
    import win32gui
    import win32process

    handles = []

    def visit(hwnd, param):
        if win32gui.IsWindowVisible(hwnd) and win32process.GetWindowThreadProcessId(hwnd)[1] == pid:
            _, _, width, height = win32gui.GetClientRect(hwnd)
            if width > 500:
                handles.append((width * height, hwnd))

    for _ in range(40):
        win32gui.EnumWindows(visit, None)
        if handles:
            return max(handles)[1]
        time.sleep(0.5)
    raise RuntimeError("The native process did not present a window")


def windows_client(handle, pid):
    """Read the composited client pixels when PrintWindow misses Direct2D."""
    import win32con
    import win32gui
    import win32process
    import win32ui
    from PIL import Image

    win32gui.ShowWindow(handle, win32con.SW_MAXIMIZE)
    win32gui.SetWindowPos(handle, win32con.HWND_TOPMOST, 0, 0, 0, 0,
                          win32con.SWP_NOMOVE | win32con.SWP_NOSIZE)
    time.sleep(3)
    require(win32process.GetWindowThreadProcessId(handle)[1] == pid, "Lost window owner")
    _, _, width, height = win32gui.GetClientRect(handle)
    require(width > 500 and height > 380, "Client too small")
    # A DC from the HWND can be entirely white for a DXGI swap chain.
    # Copy only the client rectangle from the composed desktop. Verify that
    # its centre and inset corners still belong to the child first.
    x0, y0 = win32gui.ClientToScreen(handle, (0, 0))
    for x, y in ((10, 10), (10, height-10), (width-10, 10), (width-10, height-10),
                 (width//2, height//2)):
        owner = win32gui.WindowFromPoint((x0 + x, y0 + y))
        require(owner and win32process.GetWindowThreadProcessId(owner)[1] == pid,
                "Another process covers the chart window")
    raw = win32gui.GetDC(0)
    src = win32ui.CreateDCFromHandle(raw)
    dest = src.CreateCompatibleDC()
    bitmap = win32ui.CreateBitmap()
    bitmap.CreateCompatibleBitmap(src, width, height)
    previous = dest.SelectObject(bitmap)
    try:
        dest.BitBlt((0, 0), (width, height), src, (x0, y0), win32con.SRCCOPY | 0x40000000)
        return Image.frombytes("RGB", (width, height), bitmap.GetBitmapBits(True), "raw", "BGRX")
    finally:
        dest.SelectObject(previous)
        dest.DeleteDC()
        win32gui.ReleaseDC(0, raw)
        win32gui.DeleteObject(bitmap.GetHandle())


def mac_window(pid):
    script = r"""
import Foundation
import CoreGraphics
let owner = Int(CommandLine.arguments.last!)!
for _ in 0..<40 {
    if let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                               kCGNullWindowID) as? [[String: Any]] {
        for row in rows where row[kCGWindowOwnerPID as String] as? Int == owner
            && row[kCGWindowLayer as String] as? Int == 0 {
            let bounds = row[kCGWindowBounds as String] as! [String: Any]
            if let width = bounds["Width"] as? Double, width > 500 {
                print(row[kCGWindowNumber as String] as! Int, CGPreflightScreenCaptureAccess())
                exit(0)
            }
        }
    }
    Thread.sleep(forTimeInterval: 0.5)
}
exit(1)
"""
    handle, permission = subprocess.check_output(
        ["xcrun", "swift", "-e", script, str(pid)], text=True, timeout=90
    ).split()
    print("Visible native Mac window. Screen capture available:", permission)
    return int(handle) if permission == "true" else None


def check_chart(image):
    """A missing scatter plot can leave its two legend dots intact."""
    rgb = image.convert("RGB")
    width, height = rgb.size
    require(width > 500 and height > 380, "Unexpected window dimensions")
    print("Client size", rgb.size, "dominant colors",
          sorted(rgb.getcolors(width * height), reverse=True)[:6])
    pixels = rgb.load()
    for name, (red, green, blue) in (
        ("within", (121, 230, 194)), ("outside", (255, 177, 111)),
    ):
        columns = set()
        count = 0
        for y in range(height):
            for x in range(width):
                r, g, b = pixels[x, y]
                if abs(r - red) <= 21 and abs(g - green) <= 21 and abs(b - blue) <= 21:
                    columns.add(x * 50 // width)
                    count += 1
        print(name, count, "pixels across", len(columns), "of 50 column groups")
        require(count > 350 and len(columns) >= 8, f"Missing or collapsed {name} point cloud")


def window_check(binary, output):
    from PIL import ImageGrab

    if os.name == "nt":
        import ctypes
        ctypes.windll.user32.SetProcessDPIAware()
    with subprocess.Popen([binary]) as child:
        try:
            handle = windows_window(child.pid) if os.name == "nt" else mac_window(child.pid)
            time.sleep(3)
            require(child.poll() is None, "Process exited during the launch test")
            if handle is None:
                print("No pixel verdict. Screen capture is disabled on this runner.")
                return
            require(handle > 0, "No window handle")
            # Never fall back to capturing the full screen.
            view = ImageGrab.grab(window=handle)
            require(child.poll() is None, "Process exited during capture")
            try:
                check_chart(view)
            except ValueError:
                if os.name != "nt":
                    raise
                print("Checking the composed Windows client rectangle separately.")
                view = windows_client(handle, child.pid)
                check_chart(view)
            with output.open("xb") as dest:
                view.save(dest, format="PNG")
            print("Default window contains both marker classes.")
        finally:
            if child.poll() is None:
                child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()


def check_engine(binary, option, executable):
    result = subprocess.run([binary, option, executable], capture_output=True,
                            encoding="utf-8", errors="replace", timeout=150)
    print(result.stdout, result.stderr, flush=True)
    require(result.returncode == 0 and result.stdout.startswith("PASS")
            and "81 samples" in result.stdout, f"{option} did not validate a complete dimer run")
    if option == "--check-pytorch":
        require("Replayed 1238 pairs. 174 vs 0" in result.stdout, "PyTorch precision replay failed")


def live_checks(binary, root):
    """Run the same CPU adapters as the app. Never load model weights or user data."""
    win = sys.platform == "win32"
    intel_mac = sys.platform == "darwin" and platform.machine() == "x86_64"
    # The Intel Mac test exercises an older torch wheel using only the built-in dimer.
    versions = ["torch==2.2.2", "numpy==1.26.4"] if intel_mac else ["torch==2.15.0", "numpy==2.3.3"]
    pip = [sys.executable, "-m", "pip", "install", "--only-binary=:all:", "--disable-pip-version-check"]
    run(*pip, *versions, timeout=360)
    check_engine(binary, "--check-pytorch", sys.executable)
    if win:
        mpi = Path(os.environ["SystemRoot"]) / "System32" / "msmpi.dll"
        if not mpi.exists():
            run(download(root, MPI), "-unattend", timeout=180)
        require(mpi.is_file(), "Microsoft MPI is unavailable")
    run(*pip, "lammps==2025.7.22.4.0", *([] if win else ["mpich==5.0.2"]), timeout=240)
    # Select the native binary in the wheel, not a shell launcher.
    name = "lammps/lmp.exe" if win else "lammps/lmp"
    lmp = importlib.metadata.distribution("lammps").locate_file(name)
    require(lmp.is_file(), "Native LAMMPS executable missing")
    check_engine(binary, "--check-lammps", lmp)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--engines", action="store_true",
                        help="Install solvers on the disposable test runner and run both adapters")
    args = parser.parse_args()
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("GITHUB_ACTIONS") == "true", "Disposable hosted runner required")
    print(platform.system(), platform.release(), platform.machine(), flush=True)
    with tempfile.TemporaryDirectory(prefix="lupine-native-") as folder:
        root = Path(folder)
        if sys.platform == "darwin":
            run("ditto", "-x", "-k", download(root, MAC), root)
            app = root / "Lupine.app"
            binary = app / "Contents" / "MacOS" / "Lupine"
            run("lipo", binary, "-verify_arch", "x86_64", "arm64")
            run("codesign", "--verify", "--strict", "--all-architectures", "--verbose=2", app)
            print("Apple codesign verified both slices. This does not test notarization.")
        elif os.name == "nt":
            with zipfile.ZipFile(download(root, WIN)) as archive:
                archive.extractall(root)
            binary = root / "Lupine" / "Lupine.exe"
        else:
            raise RuntimeError("This test exercises the Windows and Mac packages")
        check_root = root / "round trip"
        check_root.mkdir()
        exercise(binary, check_root)
        if os.name == "nt":
            windows_install(root, binary)
        window_check(binary, args.image)
        if args.engines:
            live_checks(binary, root)


if __name__ == "__main__":
    main()
