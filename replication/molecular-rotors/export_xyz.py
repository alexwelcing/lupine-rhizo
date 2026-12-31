"""Export reference and follow-up structures as one multi-frame XYZ string."""

from pathlib import Path

from molecule import LABELS, NUMBERS, ROOT
from verify import load


def xyz(folder: Path):
    ref = load(folder / "structures.npz")
    opt = load(folder / "stationary.npz")
    alt = load(folder / "profile.npz")
    frames = [(label, ref[label]) for label in LABELS]
    frames.append(("opposite-amine_unconstrained", alt["independent"]))
    frames.extend(("refined_" + k, opt[k]) for k in LABELS[1:])
    lines = []
    for label, pose in frames:
        lines.extend(
            [
                str(len(NUMBERS)),
                f"4,4'-diaminobiphenyl {label} GFN2-xTB angstrom charge=0 multiplicity=1",
            ]
        )
        for z, (a, b, c) in zip(NUMBERS, pose, strict=True):
            el = {1: "H", 6: "C", 7: "N"}[z]
            lines.append(f"{el}  {a: .14f}  {b: .14f}  {c: .14f}")
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    print(xyz(ROOT), end="")
