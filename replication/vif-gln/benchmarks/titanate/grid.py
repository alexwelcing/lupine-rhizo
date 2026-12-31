"""Equal-budget comparison on the two multihop routes and one single-band control."""

from fractions import Fraction


def uniform(last, budget):
    # Nearest index with a deterministic half-up convention.
    n = budget - 1
    return [(2 * i * last + n) // (2 * n) for i in range(budget)]


def scores(indices, coords, energy, ticks, common):
    if len(set(indices)) != len(indices) or indices[0] != 0 or indices[-1] != len(energy) - 1:
        raise ValueError("Grid coverage")
    chosen = [energy[i] for i in indices]
    loss = (max(energy) - min(energy)) - (max(chosen) - min(chosen))
    errors = []
    shared = []
    for a, b in zip(indices, indices[1:]):
        for i in range(a + 1, b):
            t = Fraction(coords[i] - coords[a], coords[b] - coords[a])
            errors.append(abs(energy[i] - energy[a] - t * (energy[b] - energy[a])))
            if i in common:
                shared.append(errors[-1])
    if len(errors) + len(indices) != len(energy):
        raise ValueError("Interpolation coverage")
    return dict(
        indices=indices,
        range_loss_mev=loss / ticks,
        common_omitted_mae_mev=round(float(sum(shared) / len(shared) / ticks), 6),
        omitted_mae_mev=round(float(sum(errors) / len(errors) / ticks), 6),
    )


def comparison(boundaries, table, joined):
    last = len(joined) - 1
    edges = boundaries or [0, last]
    mid = [(a + b) // 2 for a, b in zip(edges, edges[1:])]
    coords = table["distance_uA"]
    result = {}
    for variant, samples in (
        ("boundaries_and_centers", sorted(edges + mid)),
        ("centers_and_ends", [0] + mid + [last]),
    ):
        control = uniform(last, len(samples))
        common = sorted(set(range(last + 1)) - set(samples) - set(control))
        row = dict(budget=len(samples), total=last + 1, common_omitted=common)
        for name, energies, ticks in (
            ("component_join", [r["sigma0_e8"] for r in joined], 100000),
            ("deposited", table["energy_uev"], 1000),
        ):
            row[name] = dict(
                segmented=scores(samples, coords, energies, ticks, common),
                uniform=scores(control, coords, energies, ticks, common),
            )
        result[variant] = row
    return result
