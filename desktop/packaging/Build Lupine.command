#!/bin/bash
# Run from Finder on a Mac with the Xcode command line tools and Rust installed.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
if [ "$(uname -s)" != Darwin ]; then
    echo "Run this launcher on macOS. On Linux or Windows use packaging/build.py."
    exit 1
fi
if ! command -v cargo >/dev/null || ! xcode-select -p >/dev/null 2>&1; then
    echo "Install Rust and Xcode command line tools as described in packaging/README.md."
    exit 1
fi
python3 packaging/build.py --preflight
python3 packaging/build.py
echo "The disk image is in the dist folder. Open it and drag Lupine to Applications."
