"""Serve on-demand molecular fields to Lupi through a local same-origin proxy.

Run `python -m lupine_distill.field_server --port 7432` with the fields extra.
Inputs and results stay in memory. Each solve or probe gets a disposable process
so a timed-out native calculation can be stopped and its memory reclaimed.
"""

from __future__ import annotations

import argparse
import json
import math
import multiprocessing
import os
import re
import signal
import struct
import sys
import uuid
from collections import OrderedDict
from contextlib import suppress
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from importlib.util import find_spec
from multiprocessing.connection import wait
from socket import socket
from threading import BoundedSemaphore, Lock

SCHEMA = "lupine.fields.v1"
PROBE_SCHEMA = "lupine.probes.v1"
PATH = "/v1/subatomic"
MAX_BODY = 64 * 1024
MAX_ENTRIES = 8  # At most 2,720,000 result bytes and 1,440,000 state bytes per entry.
TIMEOUT_SECONDS = 180
LARGE_TIMEOUT_SECONDS = 420
PROBE_TIMEOUT_SECONDS = 30


class FieldError(Exception):
    """Only fixed, public error messages cross the HTTP boundary."""

    def __init__(self, status: int, message: str):
        super().__init__(message)
        self.status = status


def _unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("Duplicate key")
    return obj


def _parse(raw: bytes) -> dict:
    from .fields import validate, validate_probes

    try:
        req = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object)
    except (ValueError, RecursionError):
        raise FieldError(400, "Malformed JSON.") from None
    if isinstance(req, dict) and req.get("schema") == PROBE_SCHEMA:
        if (
            req.keys() != {"schema", "calculationId", "probes"}
            or not isinstance(req["calculationId"], str)
            or not re.fullmatch("[a-f0-9]{32}", req["calculationId"])
        ):
            raise FieldError(400, "Invalid probe request.")
        try:
            validate_probes(req["probes"])
        except ValueError:
            raise FieldError(422, "Supply 1–64 finite xyz probes within ±10000 Å.") from None
        return req
    if (
        not isinstance(req, dict)
        or req.keys() != {"schema", "numbers", "positions", "charge", "multiplicity"}
        or req["schema"] != SCHEMA
    ):
        raise FieldError(400, "Invalid molecular field request.")
    try:
        validate(req["numbers"], req["positions"], req["charge"], req["multiplicity"])
    except (TypeError, ValueError, OverflowError):
        raise FieldError(422, "Unsupported geometry, elements, charge or spin.") from None
    return req


def _pack(result: dict) -> tuple[dict, bytes]:
    """Validate the solver boundary, including finiteness *after* narrowing."""
    import numpy as np

    shape = result["shape"]
    origin = result["origin"]
    points = result["points"]
    if (
        len(shape) != 3
        or any(type(n) is not int or n < 2 for n in shape)
        or math.prod(shape) > 250_000
        or len(origin) != 3
        or not all(map(math.isfinite, origin))
        or not math.isfinite(result["step"])
        or result["step"] <= 0
        or not math.isfinite(result["energyHartree"])
        or not isinstance(result["method"], str)
        or not 0 < len(result["method"]) <= 128
        or not 0 < len(points) <= 60_000
        or points.shape != (len(points), 3)
        or result["potential"].shape != tuple(shape)
        or result["deformation"].shape != tuple(shape)
    ):
        raise ValueError("Invalid field metadata")
    metadata = {key: result[key] for key in ("method", "energyHartree", "origin", "shape", "step")}
    metadata["pointCount"] = len(points)
    chunks = []
    for array in (points, result["potential"], result["deformation"]):
        values = np.asarray(array, dtype="<f4", order="C")
        if not np.isfinite(values).all():
            raise ValueError("Nonfinite field")
        chunks.append(values.tobytes())
    return metadata, b"".join(chunks)


def _thread_limits():
    # Apply before importing NumPy in both the validator and solver.
    os.environ.update(
        OMP_NUM_THREADS="2",
        OMP_THREAD_LIMIT="2",
        OPENBLAS_NUM_THREADS="1",
        MKL_NUM_THREADS="1",
        BLIS_NUM_THREADS="1",
        VECLIB_MAXIMUM_THREADS="1",
    )


def _worker(send, req: dict, probe: tuple[bytes, list] | None):
    # Native library diagnostics may contain the input geometry.
    with send, open(os.devnull, "wb") as sink:
        os.dup2(sink.fileno(), 1)
        os.dup2(sink.fileno(), 2)
        _thread_limits()
        if sys.platform == "linux":
            import resource

            resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
            _, hard = resource.getrlimit(resource.RLIMIT_AS)
            cap = 2 * 1024**3
            resource.setrlimit(resource.RLIMIT_AS, (cap if hard < 0 else min(hard, cap), hard))
            if os.access("/dev/shm", os.W_OK):
                os.environ["TMPDIR"] = "/dev/shm"
        from .fields import calculate_with_state, probe_fields

        try:
            args = req["numbers"], req["positions"], req["charge"], req["multiplicity"]
            if probe is None:
                result, state = calculate_with_state(*args)
                output = (*_pack(result), state)
            else:
                output = probe_fields(*args, *probe)
        except (RuntimeError, ValueError):
            send.send(None)
            return
        send.send(output)


def _solve(
    req: dict, client: socket, probe: tuple[bytes, list] | None = None
) -> tuple[dict, bytes, bytes] | dict:
    from .fields import orbital_count

    if probe is not None:
        timeout = PROBE_TIMEOUT_SECONDS
    else:
        timeout = LARGE_TIMEOUT_SECONDS if orbital_count(req["numbers"]) > 224 else TIMEOUT_SECONDS
    ctx = multiprocessing.get_context("spawn")
    receive, send = ctx.Pipe(duplex=False)
    with receive, send:
        process = ctx.Process(target=_worker, args=(send, req, probe), daemon=True)
        process.start()
        send.close()
        try:
            # The whole HTTP/1.0 request has been read. Watching the socket
            # alongside the pipe releases the CPU if the proxy disconnects.
            ready = wait([receive, client], timeout=timeout)
            if not ready:
                raise FieldError(504, "Calculation timed out.")
            if receive not in ready:
                raise ConnectionAbortedError
            try:
                result = receive.recv()
            except (EOFError, OSError):
                raise FieldError(503, "The molecular field solver stopped.") from None
            if result is None:
                if probe is not None:
                    raise FieldError(422, "Could not evaluate the probe points.")
                raise FieldError(422, "Could not obtain a converged electronic state.")
            return result
        finally:
            process.join(timeout=0.05)
            if process.is_alive():
                process.kill()
                process.join()
            process.close()


class FieldServer(ThreadingHTTPServer):
    """One calculation at a time. Other tabs can probe availability or hit the cache."""

    def __init__(self, port: int):
        super().__init__(("127.0.0.1", port), _Handler)
        self._cache = OrderedDict()
        self._lock = Lock()
        self._busy = Lock()
        self._slots = BoundedSemaphore(8)

    def process_request(self, request, client_address):
        if not self._slots.acquire(blocking=False):
            self.shutdown_request(request)
            return
        super().process_request(request, client_address)

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self._slots.release()

    def compute(self, req: dict, client: socket):
        key = json.dumps(req, sort_keys=True, separators=(",", ":"), allow_nan=False)
        with self._lock:
            if key in self._cache:
                self._cache.move_to_end(key)
                metadata, data, _ = self._cache[key]
                return metadata, data, True
            if not self._busy.acquire(blocking=False):
                raise FieldError(429, "The solver is busy. Try again shortly.")
        try:
            metadata, data, state = _solve(req, client)
            metadata["calculationId"] = uuid.uuid4().hex
            with self._lock:
                self._cache[key] = metadata, data, state
                if len(self._cache) > MAX_ENTRIES:
                    self._cache.popitem(last=False)
            return metadata, data, False
        finally:
            self._busy.release()

    def probe(self, req: dict, client: socket) -> dict:
        # Bind both geometry and AO matrices to a single successful calculation.
        # An expired id never triggers another SCF or falls back to the grid.
        with self._lock:
            for key in self._cache:
                metadata, _, state = self._cache[key]
                if metadata["calculationId"] == req["calculationId"]:
                    break
            else:
                raise FieldError(410, "Calculation no longer cached. Calculate the molecule again.")
            self._cache.move_to_end(key)
            if not self._busy.acquire(blocking=False):
                raise FieldError(429, "The solver is busy. Try again shortly.")
        try:
            return _solve(json.loads(key), client, (state, req["probes"]))
        finally:
            self._busy.release()


class _Handler(BaseHTTPRequestHandler):
    server: FieldServer
    timeout = 10

    def log_message(self, *args):
        # No request or access logs.
        pass

    def _reply(self, status: int, info: dict, data: bytes | None = None):
        header = json.dumps(info, separators=(",", ":"), allow_nan=False).encode()
        self.send_response(status)
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        if data is None:
            self.send_header("Content-Type", "application/json")
        else:
            self.send_header("Content-Type", "application/octet-stream")
            header = struct.pack("<I", len(header)) + header
        self.send_header("Content-Length", str(len(header) + len(data or b"")))
        self.end_headers()
        self.wfile.write(header)
        if data is not None:
            self.wfile.write(data)

    def _request(self):
        if self.path != PATH:
            raise FieldError(404, "Unknown route.")
        # The same-origin proxy rewrites Host. Reject direct cross-site requests
        # and DNS rebinding even when the listener is reachable over loopback.
        hosts = {f"{name}:{self.server.server_port}" for name in ("127.0.0.1", "localhost")}
        if self.headers.get("Host") not in hosts or self.headers.get("Sec-Fetch-Site") not in (
            None,
            "same-origin",
            "none",
        ):
            raise FieldError(403, "Local requests only.")
        if self.command == "GET":
            self._reply(200, {"schema": SCHEMA})
            return
        if (
            self.headers.get_content_type() != "application/json"
            or "Content-Encoding" in self.headers
        ):
            raise FieldError(415, "Send uncompressed application/json.")
        lengths = self.headers.get_all("Content-Length", [])
        if (
            "Transfer-Encoding" in self.headers
            or len(lengths) != 1
            or not lengths[0].isascii()
            or not lengths[0].isdigit()
        ):
            raise FieldError(400, "A single Content-Length is required.")
        if len(lengths[0]) > 6 or int(lengths[0]) > MAX_BODY:
            raise FieldError(413, "Request too large.")
        size = int(lengths[0])
        raw = self.rfile.read(size)
        if len(raw) != size:
            raise FieldError(400, "Incomplete request.")
        req = _parse(raw)
        if req["schema"] == PROBE_SCHEMA:
            self._reply(200, {**req, **self.server.probe(req, self.connection)})
            return
        metadata, data, cached = self.server.compute(req, self.connection)
        self._reply(200, {"schema": SCHEMA, "input": req, **metadata, "cached": cached}, data)

    def send_error(self, code, message=None, explain=None):
        self._reply(code, {"error": "Invalid HTTP request."})

    def _dispatch(self):
        try:
            self._request()
        except FieldError as error:
            self._reply(error.status, {"error": str(error)})
        except (ConnectionError, TimeoutError):
            self.close_connection = True
        except Exception:
            self._reply(503, {"error": "The molecular field solver is unavailable."})

    def do_GET(self):
        self._dispatch()

    def do_POST(self):
        self._dispatch()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=7432)
    args = parser.parse_args()
    if find_spec("pyscf") is None:
        parser.error("Install lupine-distill[fields] to run the molecular field server.")
    _thread_limits()
    # Let Python terminate daemon workers if the viewer's launcher exits.
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    with FieldServer(args.port) as server, suppress(KeyboardInterrupt):
        server.serve_forever()


if __name__ == "__main__":
    main()
