# Python Distill packages

This directory is the single source of truth for active Python Distill code.

## What lives here

| Package | Path | Purpose |
| --- | --- | --- |
| `lupine_distill` | `python/lupine_distill/` | Benchmark schemas, backends, uplift, regime gate, and ODF promotion contracts. |
| `lupine_distill_runtime` | `python/lupine_distill_runtime/` | Instrumented runtime for MLIP cells: sessions, leakage guards, policy engine adapter, events. |

Retired Distill material lives in `archive/distiller-kb/` and `archive/lupine-distill-rust/`.

## Install

```bash
cd python
pip install -e .              # add [torchsim] for GPU benchmarks
```

The optional `[torchsim]` extra installs `torch-sim-atomistic` (import name `torch_sim`) for real GPU benchmarks. The unit-test suite does **not** require it.

## Run tests

Install the `[test]` extra for pytest and the nightly workflow YAML fixtures.
From `python/`:

```bash
pip install -e ".[test]"
python -m pytest -m unit -q
python -m pytest tests/test_nightly_ontology_feedback.py -k 'test_workflow_ or test_storage_ or test_scheduled_nightly_skips_remote_d1_for_placeholder_token' -q
```

Run the full collection from a fresh checkout without staged `nightly-input/`
data. Some integration tests may need `torch_sim`; to install both extras, use
`.[test,torchsim]`:

```bash
python -m pytest -q
```

From the repository root, `just path-replay` checks the [barrier path
examples](../glim-think/docs/anchored-barrier-evidence.md#replaying-the-handoff-14-december-2026)
using tracked inputs. `just shear-replay` also requires Lean. The runtime
smoke tests in `just verify` and `just verify-heavy` use Cargo to build the
locked Distill binary once per test module. They use the executable path
reported by Cargo, including when `CARGO_TARGET_DIR` is set.

## Package layout

```
python/
├── pyproject.toml
├── pytest.ini
├── lupine_distill/
│   ├── schemas.py          # canonical BenchmarkResult / BenchmarkMetrics contract
│   ├── benchmark.py        # benchmark runner
│   ├── backends/           # torchsim, ASE, mock backends
│   ├── uplift/             # distill_v_uplift and promotion recommendation
│   ├── regime/             # a-priori regime gate
│   └── odf/                # ODF / formal promotion gate and model cards
├── lupine_distill_runtime/
│   ├── session.py          # DistillSession / DistillSupportModel
│   ├── leakage.py          # LeakageGuard
│   ├── policy_engine.py    # Rust distill bridge
│   └── events.py           # OpenInference / OTLP event log
├── scripts/                # elastic, transfer, discovery and defect studies
└── tests/neural_symbolic/  # runtime decisions and checks against Lean declarations
```

From the repository root, run `just shear-replay` to check the recorded Ni shear
values, the current direction gate and local event log. This requires the
[Lean toolchain](../lean-spec/lean-toolchain). See the
[comparison and its limits](../docs/neural-symbolic-curvature-loop.md).

## Run the synthetic smoke test

The mock backend exercises the API. Its output is synthetic and cannot support
a scientific claim or model promotion.

```python
from lupine_distill.backends.mock import MockBenchmarkBackend
from lupine_distill.runner import run_suite
from lupine_distill.uplift import distill_v_uplift

def smoke(version):
    return run_suite(
        backend=MockBenchmarkBackend(model_id="example", distill_version=version),
        model_id="example", distill_version=version, suite="smoke",
    )

report = distill_v_uplift("example", smoke(0), smoke(1), version=1)
print(report["benchmarks_compared"])
```

## How it connects to the rest of the repo

- `distill/` supplies the Rust policy engine invoked by `lupine_distill_runtime/policy_engine.py`.
- `gcp/mlip-cell-runner/` imports `lupine_distill_runtime` for instrumented cells.
- `tools/mlip_regime_filter.py` and `tools/regime_gate_flywheel.py` import `lupine_distill.regime`.
- `lean-spec/` holds the theorems referenced by `lupine_distill.odf.promotion_gate`.

## Conventions

- All schemas are frozen Pydantic models (`ConfigDict(frozen=True, extra="forbid")`).
- `torch_sim` is optional; backends must degrade gracefully to mock or ASE.
- No `sorry` proofs may be introduced downstream of this package.

The optional [molecular fields service](../docs/molecular-fields.md) supplies density and electrostatic sections to Lupi.
