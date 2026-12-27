# Offline materials handoff check

Run this check from the Rhizo repository root on Linux x86-64 or arm64
with Python 3.11+ and the official [FTLC 0.4.28 Linux binary](https://github.com/rysana-os/ftlc/releases/tag/0.4.28).
Set `FTLC` to the executable path if `ftlc` is outside PATH. Use a temporary
directory outside the checkout for `TMPDIR`.

```sh
tools/openstriker/check-linux.sh
```

The script checks the compiler against the release SHA-256 digest before
running the [material tests](README.md), [loop tests](loop/README.md) and
the combined handoff. A missing or mismatched compiler fails the check.
Two optional upstream comparisons are skipped by default. To include them,
point to a trusted, clean local checkout of
[OpenStriker at 7c0726b8](https://github.com/Toolbloxindex/OpenStriker/tree/7c0726b8adb92a072ceff1a818054b1e561969bd).

```sh
OPENSTRIKER=../OpenStriker tools/openstriker/check-linux.sh
```

The handoff freezes and verifies the MC6 bundle, then feeds its question
to a scripted adapter through the compiled controller. The adapter preserves
the recorded Z2 abstention and stops at round one. The test checks the local
task ID, the SHA-256 digest of the stripped UTF-8 question, and the review
requirement. Resuming must preserve the same checkpoint without invoking
the adapter again. A blocked outcome creates no verification pass.

This check uses temporary files, requires no credentials and contacts no
services. It creates no real agenda task, publishes no result and makes no
scientific claim. The local runner executes trusted programs with the
caller's permissions. Keep untrusted code and private credentials outside
the test environment.
