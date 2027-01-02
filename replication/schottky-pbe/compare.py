"""Compare the recorded Schottky panel with PBE in the same supercell and with experiment.

Run from the repository root: python replication/schottky-pbe/compare.py
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "python"), str(ROOT / "python" / "scripts")]

from run_schottky_panel import SCREENING  # noqa: E402

from lupine_distill.statics import build_structure, point_charge_energy_ev  # noqa: E402

# Conductivity-derived enthalpies quoted in paper/gates-licenses-paper/manuscript.md.
MEASURED = {"LiF": 2.42, "LiCl": 2.12, "LiBr": 1.80, "LiI": 1.34, "NaCl": 2.12}


def image_energy(formula: str, a0: float) -> float:
    """Leading attraction of the pair to itself and its images in a 2x2x2 supercell."""
    charge, epsilon = SCREENING[formula]
    cell = build_structure(formula, "rocksalt", a0).repeat((2, 2, 2))
    others = [i for i, z in enumerate(cell.numbers) if z != cell.numbers[0]]
    distances = cell.get_distances(0, others, mic=True)
    partner = others[int(distances.argmax())]
    sites = cell.positions[[0, partner]]
    return point_charge_energy_ev(cell.cell.array, sites, (-charge, charge)) / epsilon


def main() -> None:
    folder = ROOT / "data" / "defects"
    panel = json.loads((folder / "schottky_panel" / "panel_summary.json").read_text())
    pbe = json.loads((folder / "schottky_box_size" / "pbe_same_cell.json").read_text())
    reference = {c["formula"]: c for c in pbe["cells"] if c["supercell"] == 2}
    models = panel["models"]
    print("Pair energy in the 2x2x2 supercell (eV)\n")
    print("| | Measured, far apart | PBE | " + " | ".join(models) + " |")
    print("|---|" + "---:|" * (len(models) + 2))
    for formula, cell in reference.items():
        energies = panel["cross_model_dispersion"][formula]["pair_energy_by_model_ev"]
        row = [formula, f"{MEASURED[formula]:.2f}", f"{cell['schottky_pair_ev']:.2f}"]
        print("| " + " | ".join(row + [f"{energies[m]:.2f}" for m in models]) + " |")
    print("\nShortfall against experiment, and the part that PBE has too (eV)\n")
    print("| | PBE | of which images | " + " | ".join(f"{m} beyond PBE" for m in models) + " |")
    print("|---|" + "---:|" * (len(models) + 2))
    for formula, cell in reference.items():
        energies = panel["cross_model_dispersion"][formula]["pair_energy_by_model_ev"]
        value = cell["schottky_pair_ev"]
        row = [formula, f"{MEASURED[formula] - value:.2f}", f"{-image_energy(formula, cell['a0_angstrom']):.2f}"]
        print("| " + " | ".join(row + [f"{value - energies[m]:+.2f}" for m in models]) + " |")
    for m in models:
        errors = [
            panel["cross_model_dispersion"][f]["pair_energy_by_model_ev"][m] - c["schottky_pair_ev"]
            for f, c in reference.items()
        ]
        mean = sum(abs(e) for e in errors) / len(errors)
        print(f"\n{m}: mean absolute difference from PBE {mean:.2f} eV, largest {max(errors, key=abs):+.2f} eV")


if __name__ == "__main__":
    main()
