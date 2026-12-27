"""POSIX I/O bridge for the FTLC loop. Adapted from OpenStriker (LICENSE.OpenStriker)."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile


def atomic(path, text):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write(text.encode())
    Path(f.name).replace(path)


def report(raw):
    if len(raw) > 32768:
        raise ValueError("Agent response exceeds 32 KiB")
    data = json.loads(raw.decode())
    if not isinstance(data, dict) or data.get("status") not in ("continue", "candidate", "blocked"):
        raise ValueError("Invalid agent status")
    note = data.get("handoff")
    if not isinstance(note, str) or "\0" in note or not 0 < len(note.strip()) <= 4000:
        raise ValueError("Invalid handoff")
    note.encode()  # Reject unpaired surrogates before committing a checkpoint.
    return {"status": data["status"], "handoff": note.strip()}


def invoke(executable, directory, seconds, prompt=None):
    argv = [sys.executable, "-I", executable] if executable.suffix == ".py" else [executable]
    with tempfile.TemporaryFile(dir=directory) as output:
        child = subprocess.Popen(argv, cwd=directory, start_new_session=True,
                                 stdin=subprocess.PIPE, stdout=output,
                                 stderr=subprocess.STDOUT if prompt is None else subprocess.DEVNULL)
        try:
            child.communicate(prompt or b"", timeout=seconds)
        finally:
            if child.poll() is None:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait()
        if prompt is None and child.returncode in (0, 1):
            output.seek(max(0, output.tell() - 4096))
            tail = output.read(4096).decode(errors="replace").replace("\0", "")
            return child.returncode, "\n".join(tail.splitlines()[-10:])[-600:]
        if child.returncode:
            raise ValueError(f"Adapter exited {child.returncode}")
        output.seek(0)
        return report(output.read(32769))


def bridge(args, store, question, controller):
    def send(*fields):
        controller.stdin.write(b"".join(s.encode() + b"\0" for s in fields))
        controller.stdin.flush()

    def receipt(status):
        atomic(store / "verification.json", json.dumps({"round": number, "status": status}) + "\n")

    def checkpoint():
        status = previous["status"]
        atomic(store / "CURRENT.md", f"# Round {number} · {status}\n\n{question}\n\n{previous['handoff']}\n")
        if status == "candidate":
            receipt("pending")

    history = sorted(store.glob("round-*.json"))
    pin = store / "question.txt"
    if pin.exists() or history:
        if pin.read_text(encoding="utf-8") != question:
            raise ValueError("Question changed. Use a new workspace.")
    else:
        atomic(pin, question)
    previous = {"status": "start", "handoff": ""}
    for i, path in enumerate(history, 1):
        if path.name != f"round-{i:08d}.json" or previous["status"] == "blocked":
            raise ValueError("Invalid round history")
        previous = report(path.read_bytes())

    number = len(history)
    if number:
        checkpoint()
    controller.stdin.write(f"{number} {args.max_rounds} {int(bool(args.verify))}\n".encode())
    send(question, previous["status"], previous["handoff"])
    while True:
        action, sequence, size = controller.stdout.readline().split()
        current = int(sequence)
        if action == b"ask":
            if current != number + 1 or current > args.max_rounds:
                raise ValueError("Unexpected round")
            prompt = controller.stdout.read(int(size))
            if len(prompt) != int(size):
                raise ValueError("Incomplete prompt")
            previous = invoke(args.agent, args.workspace, args.seconds, prompt)
            number = current
            atomic(store / f"round-{number:08d}.json", json.dumps(previous, ensure_ascii=False) + "\n")
            checkpoint()
            send(previous["status"], previous["handoff"])
        elif action == b"verify" and current == number and args.verify:
            receipt("check_started")
            try:
                if args.verify.samefile(args.agent):
                    raise ValueError("Supply a separate checker")
                code, tail = invoke(args.verify, args.workspace, args.seconds)
            except (OSError, ValueError, subprocess.TimeoutExpired):
                receipt("check_error")
                raise
            result = "failed" if code else "passed"
            receipt(result)
            send(result, tail or "Verifier rejected this candidate.")
        elif action in (b"pending", b"checked", b"blocked", b"limit", b"rejected") and current == number:
            if controller.wait(timeout=5):
                raise ValueError("Controller failure")
            status = action.decode()
            print(f"Round {number} · {status}")
            return int(status == "rejected")
        else:
            raise ValueError("Invalid controller action")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for name in ["controller", "workspace", "question", "agent", "verify"]:
        cli.add_argument("--" + name, type=lambda p: Path(p).resolve(), required=name != "verify")
    cli.add_argument("--max-rounds", type=int, default=1)
    cli.add_argument("--seconds", type=int, default=30)
    args = cli.parse_args()
    if not 1 <= args.max_rounds <= 99999999 or args.seconds < 1:
        cli.error("Supply positive limits within the eight-digit checkpoint range")
    if args.workspace.is_relative_to(Path(__file__).resolve().parents[3]):
        cli.error("Keep the workspace outside this checkout")
    for cmd in (args.controller, args.agent, args.verify):
        if cmd and cmd.is_relative_to(args.workspace):
            cli.error("Commands must live outside the workspace")
    question = args.question.read_text(encoding="utf-8").strip()
    if not question or "\0" in question:
        cli.error("Supply a nonempty text question")
    store = args.workspace / ".research"
    if store.is_symlink():
        cli.error("Refusing symlinked checkpoint directory")
    store.mkdir(mode=0o700, parents=True, exist_ok=True)
    lock_fd = os.open(store / "lock", os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    with os.fdopen(lock_fd, "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with subprocess.Popen([args.controller], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as controller:
            return bridge(args, store, question, controller)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        sys.exit(str(exc))
