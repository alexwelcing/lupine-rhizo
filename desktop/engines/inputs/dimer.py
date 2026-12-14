"""Lupine CPU experiment. Invoked by Rust in an isolated temporary directory."""
import csv
import hashlib
import struct
import sys
from pathlib import Path

try:
    import torch
except ImportError as exc:
    sys.exit(f"Choose a Python environment with PyTorch installed. {exc}")

torch.set_num_threads(1)
torch.set_num_interop_threads(1)


def evaluate(x):
    """Return pair separation, energy and the negative spatial gradient."""
    x = x.detach().requires_grad_()
    r = (x[1] - x[0]).abs()
    inv6 = r.pow(-6)
    potential = 4 * (inv6.square() - inv6)
    gradient, = torch.autograd.grad(potential, x)
    return r.item(), potential.item(), -gradient


def readout():
    # Match the energy readout in TensorLean's halide specification. The CPU
    # calculation is an empirical cross-check of numerical values only.
    raw = Path("halides.csv").read_bytes()
    records = csv.DictReader(raw.decode("ascii").splitlines())
    values = [[float(row[k]) for k in ("frame_ev", "base_ev")] for row in records]
    totals = torch.tensor(values, dtype=torch.float64, device="cpu")
    if not (totals.abs() <= 131072).all().item() or len(values) >= 2**31:
        sys.exit("Totals exceed the TensorLean readout domain.")
    frame, base = totals.unbind(dim=1)
    delta = frame - base
    early = frame.float() - base.float()
    late = delta.float()
    early_error = (early.double() - delta).abs() * 1000
    late_error = (late.double() - delta).abs() * 1000
    exact = early.double() == frame.float().double() - base.float().double()

    # BugDisproof's synthetic FP32 counterexample is separate from the data.
    a, b = torch.tensor([-65536, 16384 - 1 / 256], dtype=torch.float32, device="cpu")
    control = abs((a - b).item() - (a.item() - b.item())) * 1000
    output = hashlib.sha256()
    for row in zip(delta.tolist(), early.tolist(), late.tolist()):
        output.update(struct.pack("<dff", *row))
    print("LUPINE_PRECISION", len(values), (early_error > 1.5).sum().item(),
          (late_error > 1.5).sum().item(), early_error.max().item(),
          late_error.max().item(), exact.sum().item(), control,
          hashlib.sha256(raw).hexdigest(), output.hexdigest())


def simulate():
    # Collinear motion, zero initial momentum, m = sigma = epsilon = 1.
    dt = 0.005
    x = torch.tensor([-0.6, 0.6], device="cpu", dtype=torch.float64)
    velocity = torch.zeros_like(x)
    r, potential, force = evaluate(x)
    print("LUPINE_BEGIN")
    print("Step v_separation PotEng KinEng TotEng")
    for step in range(401):
        if step:
            velocity = velocity + 0.5 * dt * force
            x = x + dt * velocity
            r, potential, force = evaluate(x)
            velocity = velocity + 0.5 * dt * force
        if step % 5 == 0:
            kinetic = 0.5 * velocity.square().sum().item()
            print(step, r, potential, kinetic, potential + kinetic)
    print("LUPINE_END")


if __name__ == "__main__":
    _, _, force = evaluate(torch.tensor([-0.6, 0.6], device="cpu", dtype=torch.float64))
    if abs(force[0].item() - 2.211693342223078) > 1e-10:
        sys.exit("The CPU gradient check failed.")
    print("LUPINE_TORCH", torch.__version__, sys.version.split()[0])
    if sys.argv[1:] == ["run"]:
        readout()
        simulate()
    elif sys.argv[1:] != ["probe"]:
        sys.exit("Expected probe or run.")
