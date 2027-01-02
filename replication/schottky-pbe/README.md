# Schottky energies in PBE

The PBE reference for `data/defects/schottky_panel`, in the same supercell and with the same pair of vacancies. Results: [`data/defects/schottky_box_size`](../../data/defects/schottky_box_size/README.md).

You need:

- Quantum ESPRESSO (`conda create -n qe -c conda-forge qe`), with `pw.x` and `mpirun` on your path
- the [GBRV v1.5 PBE pseudopotentials](https://www.physics.rutgers.edu/gbrv/) (`all_pbe_UPF_v1.5.tar.gz`), unpacked
- Python with numpy and ASE

```sh
python replication/schottky-pbe/pbe.py LiF --pseudo-dir all_pbe_UPF_v1.5 --work /tmp/lif
```

This prints the pair energy and writes it to `result.json`. The other salts are `LiCl`, `LiBr`, `LiI` and `NaCl`. Add `--size 3` for the 216-atom cell.

To rebuild the comparison tables from the recorded data:

```sh
python replication/schottky-pbe/compare.py
```
