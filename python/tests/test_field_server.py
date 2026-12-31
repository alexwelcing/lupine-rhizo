"""Lupi/Rhizo molecular field wire contract and resource limits."""

from __future__ import annotations

import json
import struct
import time
from http.client import HTTPConnection
from socket import socketpair
from threading import Event, Thread

import numpy as np
import pytest
from lupine_distill import field_server as fs

H2 = {
    "schema": "lupine.fields.v1",
    "numbers": [1, 1],
    "positions": [[0, 0, 0], [0, 0, 0.74]],
    "charge": 0,
    "multiplicity": 1,
}


def _result():
    return {
        "method": "test",
        "energyHartree": -1.1,
        "origin": [-1.0, -1.0, -1.0],
        "shape": [2, 2, 2],
        "step": 1.0,
        "points": np.array([[0.5, 0.25, -0.5], [1, 2, 3]], dtype=">f8"),
        "potential": np.asfortranarray(np.arange(8).reshape(2, 2, 2)),
        "deformation": -np.arange(8).reshape(2, 2, 2),
    }


@pytest.fixture
def server():
    with fs.FieldServer(0) as httpd:
        assert httpd.server_address[0] == "127.0.0.1"
        thread = Thread(target=httpd.serve_forever, args=(0.01,), daemon=True)
        thread.start()
        try:
            yield httpd
        finally:
            httpd.shutdown()
            thread.join()


def _exchange(server, payload=H2, method="POST", path="/v1/subatomic", **headers):
    connection = HTTPConnection(*server.server_address, timeout=30)
    try:
        body = payload if isinstance(payload, bytes) else json.dumps(payload).encode()
        connection.request(method, path, body, {"Content-Type": "application/json", **headers})
        response = connection.getresponse()
        assert response.getheader("Cache-Control") == "no-store"
        assert response.getheader("Access-Control-Allow-Origin") is None
        raw = response.read()
        if response.getheader("Content-Type") == "application/json":
            return response.status, json.loads(raw), None
        assert response.getheader("Content-Type") == "application/octet-stream"
        size = struct.unpack_from("<I", raw)[0]
        return response.status, json.loads(raw[4 : size + 4]), raw[4 + size :]
    finally:
        connection.close()


def test_binary_contract_and_memory_cache(server, monkeypatch):
    monkeypatch.setattr(fs, "_solve", lambda req, client: fs._pack(_result()))
    assert _exchange(server, b"", "GET") == (200, {"schema": H2["schema"]}, None)
    status, header, data = _exchange(server)
    assert status == 200
    assert header == {
        "schema": H2["schema"],
        "input": H2,
        "cached": False,
        "method": "test",
        "energyHartree": -1.1,
        "origin": [-1, -1, -1],
        "shape": [2, 2, 2],
        "step": 1,
        "pointCount": 2,
    }
    assert data == struct.pack("<22f", 0.5, 0.25, -0.5, 1, 2, 3, *range(8), *range(0, -8, -1))
    assert _exchange(server)[1:] == (dict(header, cached=True), data)


def test_exact_input_lru(server, monkeypatch):
    monkeypatch.setattr(fs, "_solve", lambda req, client: fs._pack(_result()))
    monkeypatch.setattr(fs, "MAX_ENTRIES", 2)
    shifted = dict(H2, positions=[[0, 0, 0], [0, 0, 0.740000001]])
    triplet = dict(H2, multiplicity=3)
    for item, hit in [
        (H2, False),
        (shifted, False),
        (H2, True),
        (triplet, False),
        (shifted, False),
    ]:
        assert _exchange(server, item)[1]["cached"] is hit


def test_rejects_invalid_transport_before_compute(server, monkeypatch):
    monkeypatch.setattr(fs, "_solve", lambda req, client: pytest.fail("should not solve"))
    assert _exchange(server, path="/other")[0] == 404
    assert _exchange(server, Host="invalid.test")[0] == 403
    assert _exchange(server, **{"Sec-Fetch-Site": "cross-site"})[0] == 403
    assert _exchange(server, **{"Content-Type": "text/plain"})[0] == 415
    assert _exchange(server, **{"Content-Encoding": "gzip"})[0] == 415
    assert _exchange(server, b" " * (fs.MAX_BODY + 1))[0] == 413
    for body in [
        b"\xff",
        b"{",
        b'{"a":1,"a":2}',
        {},
        dict(H2, unexpected=1),
        dict(H2, schema="v2"),
    ]:
        assert _exchange(server, body)[0] == 400


@pytest.mark.parametrize(
    "change",
    [
        {"charge": True},
        {"charge": 2},
        {"multiplicity": 2},
        {"numbers": [1, False]},
        {"numbers": [1, 119]},
        {"numbers": [1] * 97, "positions": [[0, 0, n] for n in range(97)]},
        {"positions": [[0, 0, 0]]},
        {"positions": [[0, 0, 0], [0, 0, 0.01]]},
        {"positions": [[0, 0, 0], [0, 0, float("nan")]]},
        {"positions": [[0, 0, 0], [0, 0, "0.74"]]},
        {"positions": [[0, 0, 0], [0, 0, True]]},
    ],
)
def test_invalid_geometry_or_state(change):
    with pytest.raises(fs.FieldError) as error:
        fs._parse(json.dumps(H2 | change).encode())
    assert error.value.status == 422


def test_no_concurrent_solves_and_no_details_in_errors(server, monkeypatch):
    start, finish = Event(), Event()

    def fail(req, client):
        start.set()
        finish.wait(5)
        raise RuntimeError("private solver detail")

    monkeypatch.setattr(fs, "_solve", fail)
    thread = Thread(target=_exchange, args=(server,))
    thread.start()
    try:
        assert start.wait(2)
        assert _exchange(server)[0] == 429
        assert _exchange(server, b"", "GET")[0] == 200
    finally:
        finish.set()
        thread.join()
    status, header, _ = _exchange(server)
    assert status == 503
    assert "private" not in header["error"]
    monkeypatch.setattr(fs, "_solve", lambda req, client: fs._pack(_result()))
    assert _exchange(server)[1]["cached"] is False


def _stall(send, req):
    time.sleep(5)


def _stop(send, req):
    send.close()


@pytest.mark.parametrize(("worker", "timeout", "expected"), [(_stall, 0.05, 504), (_stop, 10, 503)])
def test_native_timeout_and_crash(monkeypatch, worker, timeout, expected):
    monkeypatch.setattr(fs, "_worker", worker)
    monkeypatch.setattr(fs, "TIMEOUT_SECONDS", timeout)
    client, proxy = socketpair()
    with client, proxy, pytest.raises(fs.FieldError) as error:
        fs._solve(H2, client)
    assert error.value.status == expected


def test_disconnected_proxy_cancels_the_solve(monkeypatch):
    monkeypatch.setattr(fs, "_worker", _stall)
    client, proxy = socketpair()
    proxy.close()
    with client, pytest.raises(ConnectionAbortedError):
        fs._solve(H2, client)


@pytest.mark.parametrize("key", ["points", "potential", "deformation"])
def test_invalid_binary_result_is_not_returned(key):
    result = _result()
    result[key] = result[key].astype(float)
    result[key].flat[0] = np.inf
    with pytest.raises(ValueError):
        fs._pack(result)


@pytest.mark.integration
def test_real_hydrogen_response(server):
    pytest.importorskip("pyscf")
    status, header, data = _exchange(server)
    assert status == 200, header
    assert header["input"] == H2
    assert -1.2 < header["energyHartree"] < -1.0
    values = np.frombuffer(data, dtype="<f4")
    assert len(values) == 3 * header["pointCount"] + 2 * np.prod(header["shape"])
    assert np.isfinite(values).all()
