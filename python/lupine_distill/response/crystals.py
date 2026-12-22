"""Starting structures. Only a starting point: every measurement settles the crystal first."""
from __future__ import annotations

from ase import Atoms
from ase.build import bulk

FCC = dict(Al=4.04, Cu=3.63, Ni=3.52, Ag=4.15, Au=4.16, Pt=3.97, Pd=3.94, Pb=5.03)
BCC = dict(Fe=2.83, Cr=2.85, Mo=3.16, W=3.18, V=3.00, Nb=3.31, Ta=3.32)
METALS = ["Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb", "Fe", "Cr", "Mo", "W", "V", "Nb", "Ta"]
MOMENT = dict(Fe=2.3, Ni=0.7, Cr=1.2)


def crystal(name: str, magnetic: str = "none", cell: str = "primitive") -> Atoms:
    """``cell='zone-boundary'`` doubles a one-atom metal so its shortest-wavelength phonon fits;
    ``cell='rival'`` is bcc for a close-packed metal and fcc for a bcc one."""
    if cell == "rival":  # the other common packing at the same volume per atom; it settles from there
        if name in FCC or name == "Ti":
            volume = FCC[name] ** 3 / 4 if name in FCC else 17.4
            atoms = bulk(name, "bcc", a=(2 * volume) ** (1 / 3))
        else:
            atoms = bulk(name, "fcc", a=(2 * BCC[name] ** 3) ** (1 / 3))
    elif name in FCC:
        a = FCC[name]
        if cell == "zone-boundary":  # X point: alternating (001) planes
            atoms = Atoms([name] * 2, cell=[[a / 2, a / 2, 0], [-a / 2, a / 2, 0], [0, 0, a]],
                          scaled_positions=[[0, 0, 0], [0.5, 0.5, 0.5]], pbc=True)
        else:
            atoms = bulk(name, "fcc", a=a)
    elif name in BCC:
        a = BCC[name]
        atoms = bulk(name, "bcc", a=a, cubic=cell == "zone-boundary" or magnetic == "afm")
    elif name == "Ti":
        atoms = bulk("Ti", "hcp", a=2.94, c=4.65)
    elif name == "Si":
        atoms = bulk("Si", "diamond", a=5.46)
    elif name == "MgO":
        atoms = bulk("MgO", "rocksalt", a=4.25)
    else:
        raise KeyError(name)
    if magnetic == "fm":
        atoms.set_initial_magnetic_moments([MOMENT[name]] * len(atoms))
    elif magnetic == "afm":
        atoms.set_initial_magnetic_moments([MOMENT[name], -MOMENT[name]])
    elif magnetic != "none":
        raise KeyError(magnetic)
    return atoms
