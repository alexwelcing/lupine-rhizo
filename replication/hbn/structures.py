"""Export isotope-resolved structures in ASE extended XYZ, Angstrom and u."""

from math import sqrt

from lattice import ROOT, masses

CODES = [507, 2034, 5100, 37230, 7573, 15026, 17767, 19909]


def archive():
    lines = []
    for a in (2.504, 2.514):
        for c in CODES:
            weights = masses(c)[::2] / 1e6
            lines.extend(
                [
                    "32",
                    f'Lattice="{4 * a:.10f} 0 0 {-2 * a:.10f} {2 * sqrt(3) * a:.10f} 0 0 0 15" Properties=species:S:1:pos:R:3:masses:R:1 pbc="T T T" mask={c} lattice_a={a}',
                ]
            )
            for i, m in enumerate(weights):
                sub = i // 16
                r, s = divmod(i % 16, 4)
                x, y = r + sub / 3, s + 2 * sub / 3
                lines.append(
                    f"{'BN'[sub]} {a * (x - 0.5 * y):.10f} {a * y * sqrt(3) / 2:.10f} 7.5000000000 {m:.6f}"
                )
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    (ROOT / "sheets.extxyz").write_text(archive())
