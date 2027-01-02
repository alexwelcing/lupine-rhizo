# Rigid-ion models

Force fields for ionic crystals and melts: a fixed charge on every ion, summed over all periodic images, plus a short-range term for each pair of elements.

| File | Crystal | Lattice constant here | Published |
|---|---|---|---|
| `nacl-fumi-tosi.json` | NaCl | 5.683 Å at 298 K, by molecular dynamics | 5.683 Å |
| `lif-born-mayer.json` | LiF | 4.051 Å at 0 K | 4.051 Å |

## Run molecular dynamics

`lupinectl serve-ipi` computes the forces for any i-PI integrator, such as i-PI itself or ASE's `SocketIOCalculator`:

```sh
lupinectl serve-ipi --integrator-unix NAME --template start.extxyz \
    --rigid-ion-model distill/crates/lupine-atomistic/models/nacl-fumi-tosi.json
```

From Python, `lupine_distill.statics.rigid_ion.RigidIonCalculator` wraps this as an ASE calculator.

The cell must be periodic in all three directions and neutral. Each returned frame reports an upper bound on the error of the electrostatic sum. The first frame, and any that the guard escalates, is computed twice with different splits of that sum. The two must agree, which is proved in `lean-spec/OpenDistillationFactory/Materials/Theory/EwaldSplit.lean`; if they don't, the driver stops instead of returning forces.

The cost per step grows faster than the number of ions. On one CPU core it is about 5 ms for 216 ions, 20 ms for 512 and 100 ms for 1,728.

## Write a model

```json
{
  "schema": "dev.lupine.rigid-ion/v1",
  "name": "Short name for reports",
  "source": "Where the parameters were published",
  "charges_e": { "Na": 1.0, "Cl": -1.0 },
  "pairs": [
    { "elements": ["Na", "Cl"], "a_ev": 1256.31, "b_per_a": 3.1545, "c6_ev_a6": 7.0, "c8_ev_a8": 8.676, "core_a": [1.0, 1.7] }
  ],
  "cutoff_a": 12.0,
  "switch_width_a": 2.0
}
```

- Each pair of elements needs one entry, for `A exp(-B r) - C6/r⁶ - C8/r⁸`. `c6_ev_a6` and `c8_ev_a8` default to 0.
- The pair term fades to zero over the last `switch_width_a` before `cutoff_a`.
- Between the two distances in `core_a` the pair changes over to the repulsion between bare nuclei. Without that, the dispersion terms would pull ions together at very short range. Loading fails if any pair still attracts inside its core.
