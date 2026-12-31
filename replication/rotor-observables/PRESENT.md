# A seven-minute research demonstration

[Manuscript](HiddenCrossing.pdf) · [Run locally](REPLAY.md) · [Gökmen’s source and proof dependencies](theory/SINAN.md)

**Opening question.** I hand you two spectra of the same molecule. Both contain 23 vibrations below 672 cm⁻¹. Can you prove that some pair of modes must meet between the two isotope assignments without calculating a single intermediate spectrum?

## First two minutes · Ask for the missing information

After [installation](REPLAY.md), run the endpoint calculation alone.

```sh
python -B demonstrate.py
```

Cover the graph on page 1 until the audience has seen the counts. The total is unchanged. A half-turn exchanges the rings, so a mode carries an even or odd label. The even count increases from 12 to 13. The odd count falls from 11 to 10. Introduce [Sinan Gökmen’s symmetry criterion](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Rooms.lean#L437-L449). The two integers distinguish endpoints that a single integer cannot.

## Minutes two through four · Make a prediction in public

Open [SectorTransfer.lean](theory/SectorTransfer.lean) beside [Gökmen’s path theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Rooms.lean#L96-L104). Explain why one application goes forward and the other backward. Each sector must contact the threshold. Then ask where the two modes meet each other. The two ordered levels exchange sides. Continuity forces equality somewhere, with no requirement that it happen at 672.

```sh
python -B demonstrate.py --reveal
```

Reveal page 1. The two colored dots on the horizontal line are the contacts. The black dot above it is the mutual crossing at 674.23 cm⁻¹. Intermediate masses define a mathematical path. No one observed a continuously tunable isotope in the lab.

## Minutes four through six · Try to fool the inference

Put ¹⁵N on just one end. The force matrix still has the symmetry but the masses no longer match. Page 3 shows how imposing the symmetry anyway produces a false crossing. The wrong method agrees with about 99.9% of sampled counts. The coupled calculation and a [separate interval proof](METHODS.md) reveal the positive gap. The demonstration recomputes the grid disagreement and quotes the archived bound. The full verifier checks that bound.

Turn to page 4. Which carbon matters most? A local dot product improves on displacement length but picks the wrong site in the first model. Allowing the mode shapes to respond recovers every rank in each model. The models still disagree on the leading atom. The observed spread is a question for electronic structure, even when the numerical linear algebra is under control.

## Last minute · Show the open proof

[Gökmen’s elimination algorithm](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Algorithm.lean#L77-L87) suggests a concrete extension. Can a small checked certificate turn the integer input matrices into the endpoint facts currently supplied as hypotheses? The answer would tighten the link between a formal theorem and a scientific calculation. It would still leave the much larger physical question of which electronic model to trust.

This outline is available for independent presentations. A speaker should distinguish the VIF source, the Rhizo application and any further work they personally undertook.
