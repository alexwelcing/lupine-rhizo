#!/usr/bin/env python3
"""Minimal stdlib-only i-PI *server* (the integrator role), written from the i-PI wire spec.

In the i-PI protocol the integrator is the server: i-PI itself or ASE ``SocketIOCalculator``
binds the socket, waits for a force engine (the client) to connect, then *sends*
``STATUS`` / ``INIT`` / ``POSDATA`` / ``GETFORCE`` and *reads* ``NEEDINIT`` / ``READY`` /
``HAVEDATA`` / ``FORCEREADY``. This script plays that role for tests. It needs no ASE and no
i-PI install, so CI can pair it with ``lupinectl serve-ipi`` and a stock engine such as
LAMMPS ``fix ipi``.

Wire format (little-endian, atomic units: Bohr, Hartree):
  header      12 ASCII bytes, space padded
  INIT        int32 bead index, int32 length, bytes
  POSDATA     9 f64 cell h (lattice vectors as columns, C order), 9 f64 h^-1,
              int32 natoms, 3*natoms f64 positions
  FORCEREADY  f64 energy, int32 natoms, 3*natoms f64 forces, 9 f64 virial,
              int32 nextra, nextra bytes

UNIX socket naming follows i-PI, ASE and LAMMPS: a bare NAME means ``/tmp/ipi_NAME``; a value
containing ``/`` is used as a path.

The structure is a 2x2x2 fcc Cu supercell (32 atoms, a = 3.615 A), the same box a LAMMPS
deck builds with ``lattice fcc 3.615`` / ``region b block 0 2 0 2 0 2`` / ``create_atoms``.
Each step applies a small deterministic displacement. ``--core-overlap-step K`` moves atom 1
to 0.85 A from atom 0 on step K, which a pre-commit guard must route away from the fast engine.

Prints one JSON object per completed step on stdout and, with ``--report``, writes a summary.
Exit status 0 only when every step returned a well-formed FORCEREADY.
"""

import argparse
import json
import math
import os
import socket
import struct
import sys

BOHR_A = 0.529177210903
HDR = 12


def sock_path(value):
    return value if "/" in value else "/tmp/ipi_" + value


def build_fcc_cu():
    a = 3.615
    base = [(0.0, 0.0, 0.0), (0.0, 0.5, 0.5), (0.5, 0.0, 0.5), (0.5, 0.5, 0.0)]
    pos = []
    for i in range(2):
        for j in range(2):
            for k in range(2):
                for bx, by, bz in base:
                    pos.append([(i + bx) * a, (j + by) * a, (k + bz) * a])
    return 2.0 * a, pos


class Peer:
    def __init__(self, conn):
        self.c = conn

    def send_hdr(self, word):
        self.c.sendall(word.encode("ascii").ljust(HDR))

    def recv_exact(self, n):
        buf = b""
        while len(buf) < n:
            chunk = self.c.recv(n - len(buf))
            if not chunk:
                raise EOFError("peer closed the connection after %d of %d bytes" % (len(buf), n))
            buf += chunk
        return buf

    def recv_hdr(self):
        return self.recv_exact(HDR).decode("ascii").strip()


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--unix", help="socket NAME (-> /tmp/ipi_NAME) or path containing '/'")
    g.add_argument("--tcp", help="HOST:PORT to listen on")
    ap.add_argument("--steps", type=int, default=3)
    ap.add_argument("--core-overlap-step", type=int, default=-1)
    ap.add_argument("--init", default='{"species":["Cu"]}', help="INIT string sent on NEEDINIT")
    ap.add_argument("--timeout", type=float, default=60.0)
    ap.add_argument("--no-exit", action="store_true", help="close without sending EXIT")
    ap.add_argument("--report", help="write a JSON summary here")
    ap.add_argument("--ready-file", help="touch this file once the socket is listening")
    args = ap.parse_args()

    if args.unix:
        path = sock_path(args.unix)
        if os.path.exists(path):
            os.unlink(path)
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        srv.bind(path)
        where = "unix:" + path
    else:
        host, port = args.tcp.rsplit(":", 1)
        srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        srv.bind((host, int(port)))
        path = None
        where = "tcp:%s:%d" % srv.getsockname()[:2]
    srv.listen(1)
    srv.settimeout(args.timeout)
    if args.ready_file:
        with open(args.ready_file, "w") as fh:
            fh.write(where + "\n")
    print(json.dumps({"listening": where}), flush=True)

    conn, _ = srv.accept()
    conn.settimeout(args.timeout)
    p = Peer(conn)

    box_a, pos_a = build_fcc_cu()
    box_b = box_a / BOHR_A
    h = [box_b, 0.0, 0.0, 0.0, box_b, 0.0, 0.0, 0.0, box_b]
    hi = [1.0 / box_b, 0.0, 0.0, 0.0, 1.0 / box_b, 0.0, 0.0, 0.0, 1.0 / box_b]
    steps = []
    init_sent = 0
    for step in range(args.steps):
        frame = [list(r) for r in pos_a]
        # small deterministic thermal-like displacement, never near core overlap
        for idx, r in enumerate(frame):
            for ax in range(3):
                r[ax] += 0.02 * math.sin(0.7 * idx + 1.3 * ax + 0.9 * step)
        if step == args.core_overlap_step:
            frame[1] = [frame[0][0] + 0.85, frame[0][1], frame[0][2]]

        p.send_hdr("STATUS")
        st = p.recv_hdr()
        if st == "NEEDINIT":
            blob = args.init.encode()
            p.send_hdr("INIT")
            conn.sendall(struct.pack("<ii", 0, len(blob)) + blob)
            init_sent += 1
            p.send_hdr("STATUS")
            st = p.recv_hdr()
        if st != "READY":
            raise SystemExit("step %d: expected READY, got %r" % (step, st))
        p.send_hdr("POSDATA")
        flat = [x / BOHR_A for r in frame for x in r]
        conn.sendall(
            struct.pack("<9d", *h)
            + struct.pack("<9d", *hi)
            + struct.pack("<i", len(frame))
            + struct.pack("<%dd" % len(flat), *flat)
        )
        p.send_hdr("STATUS")
        st = p.recv_hdr()
        if st != "HAVEDATA":
            raise SystemExit("step %d: expected HAVEDATA, got %r" % (step, st))
        p.send_hdr("GETFORCE")
        st = p.recv_hdr()
        if st != "FORCEREADY":
            raise SystemExit("step %d: expected FORCEREADY, got %r" % (step, st))
        (energy,) = struct.unpack("<d", p.recv_exact(8))
        (nat,) = struct.unpack("<i", p.recv_exact(4))
        forces = struct.unpack("<%dd" % (3 * nat), p.recv_exact(24 * nat))
        struct.unpack("<9d", p.recv_exact(72))
        (nx,) = struct.unpack("<i", p.recv_exact(4))
        extra = p.recv_exact(nx).decode("utf-8", "replace") if nx > 0 else ""
        if nat != len(frame):
            raise SystemExit("step %d: natoms %d != %d" % (step, nat, len(frame)))
        if not all(math.isfinite(x) for x in forces) or not math.isfinite(energy):
            raise SystemExit("step %d: non-finite FORCEREADY" % step)
        try:
            extra_json = json.loads(extra) if extra.strip() else None
        except ValueError:
            extra_json = None
        routed = extra_json.get("routed_backend") if isinstance(extra_json, dict) else None
        fmax = max(math.sqrt(forces[3 * i] ** 2 + forces[3 * i + 1] ** 2 + forces[3 * i + 2] ** 2) for i in range(nat))
        rec = {
            "step": step,
            "natoms": nat,
            "energy_ha": energy,
            "fmax_ha_bohr": fmax,
            "routed_backend": routed,
            "core_overlap_injected": step == args.core_overlap_step,
        }
        steps.append(rec)
        print(json.dumps(rec), flush=True)

    if not args.no_exit:
        try:
            p.send_hdr("EXIT")
        except OSError:
            pass
    conn.close()
    srv.close()
    if path and os.path.exists(path):
        os.unlink(path)
    summary = {"socket": where, "steps": steps, "init_sent": init_sent, "ok": True}
    if args.report:
        with open(args.report, "w") as fh:
            json.dump(summary, fh, indent=2)
            fh.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
