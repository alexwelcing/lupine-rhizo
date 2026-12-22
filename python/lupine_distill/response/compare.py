"""Split an error into the parts that add up to it.

    model(own shape) - reference
      = [functional - reference]                          what the training functional gets wrong
      + [model(own shape) - model(functional's shape)]    the model sits at the wrong size
      + [model(functional's shape) - functional]          the model bends wrongly at the right size

The three parts sum to the total by construction, whatever the property. Numerical error is not a
fourth part: it is a band around each number, and a part smaller than its band is not a finding.
"""
from __future__ import annotations


def split(own, at_functional, functional, reference) -> dict:
    """Any argument may be None; the parts that need it are then missing, not zero."""
    def minus(a, b):
        return None if a is None or b is None else a - b

    return dict(total=minus(own, reference), functional=minus(functional, reference),
                size=minus(own, at_functional), response=minus(at_functional, functional))


def settled(value, spread, others, floor, tolerance=0.10) -> tuple[bool, str]:
    """A reference number is settled when it stops moving and nobody independent contradicts it.

    ``spread``: how far it still moves with mesh, smearing and step. ``others``: the same quantity
    from independent published work with the same functional.
    """
    allowed = max(tolerance * abs(value), floor)
    if spread is None:
        return False, "no convergence test"
    if spread > allowed:
        return False, f"still moves by {spread:.1f} with a finer mesh"
    if others:
        lo, hi = min(others), max(others)
        gap = max(lo - value, value - hi, 0.0)
        if gap > max(1.5 * allowed, 2 * floor):
            return False, f"published values are {lo:.0f} to {hi:.0f}"
    return True, "checked against published values" if others else "converged; nothing published to check against"
