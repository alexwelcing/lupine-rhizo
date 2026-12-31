"""Independent finite check by counting unordered heavy-site subsets (standard library).

The order-d deck is the histogram of translation classes of k-subsets for
1 <= k <= d. For an ordered list of displacements including the origin,
discard repetitions to obtain W. Its anchored correlation equals the
histogram entry for W times the number of translations stabilizing W.
Conversely every nonempty k-subset has such an anchoring. Rotating the
whole deck once, never each entry separately, preserves relative directions.
No force matrices or Fourier arithmetic are used here.
"""

import json
from collections import Counter, defaultdict
from itertools import combinations, product
from math import comb

N = 4
CELLS = tuple(product(range(N), repeat=2))
SITES = tuple(range(16))


def check(ok, message):
    if not ok:
        raise ValueError(message)


def point_maps():
    # Metric of the 120-degree triangular basis. The six shortest translations
    # have coordinates in [-1,1]. Keep both possible orientations, then check
    # that N at (1,2)/3 returns to its own coset modulo the triangular lattice.
    rays = [(x, y) for x, y in product((-1, 0, 1), repeat=2) if x * x - x * y + y * y == 1]
    maps = []
    for (a, b), (c, d) in product(rays, repeat=2):
        if 2 * a * c + 2 * b * d - b * c - a * d != -1:
            continue
        if (a + 2 * c - 1) % 3 or (b + 2 * d - 2) % 3:
            continue
        maps.append(tuple(N * ((a * x + c * y) % N) + (b * x + d * y) % N for x, y in CELLS))
    return tuple(maps)


def compose(p, q):
    return tuple(p[i] for i in q)


def burnside(group):
    # Fixed binary patterns choose entire cycles. The polynomial coefficient
    # at x^k counts patterns with exactly k heavy sites fixed by a permutation.
    total = Counter()
    for permutation in group:
        remaining = set(SITES)
        poly = Counter({0: 1})
        while remaining:
            i = min(remaining)
            n = 0
            while i in remaining:
                remaining.remove(i)
                n += 1
                i = permutation[i]
            poly += Counter({k + n: v for k, v in poly.items()})
        total.update(poly)
    check(all(total[k] % len(group) == 0 for k in range(17)), "Burnside divisibility")
    return [total[k] // len(group) for k in range(17)]


def occupied(bits):
    return tuple(i for i in SITES if (bits >> i) & 1)


def transform(sites, p):
    return sum(1 << p[i] for i in sites)


def classes(group):
    # Descending seeds, then retain the smallest bit mask of every orbit.
    seen = set()
    reps = []
    for seed in range(65535, -1, -1):
        if seed in seen:
            continue
        sites = occupied(seed)
        orbit = {transform(sites, p) for p in group}
        check(seed == max(orbit) and seen.isdisjoint(orbit), "overlap")
        reps.append(min(orbit))
        seen.update(orbit)
    check(len(seen) == 65536, "uncovered pattern")
    return sorted(reps)


def deck_tables(points, shifts):
    # Index each translation class of a k-site subset by a unique slot. A
    # point operation merely permutes slots. Empty slots are retained.
    tables = []
    for k in (2, 3, 4):
        sets = tuple(combinations(SITES, k))
        canonical = {sum(1 << i for i in s): min(transform(s, p) for p in shifts) for s in sets}
        slots = sorted(set(canonical.values()))
        index = {mask: j for j, mask in enumerate(slots)}
        label = {mask: index[v] for mask, v in canonical.items()}
        rotations = [[label[transform(occupied(mask), p)] for mask in slots] for p in points]
        check(all(sorted(r) == list(range(len(slots))) for r in rotations), "deck action")
        stable = [sum(transform(occupied(mask), p) == mask for p in shifts) for mask in slots]
        tables.append((k, label, rotations, stable))
    return tables


def deck(sites, table):
    k, label, rotations, _ = table
    hist = [0] * len(rotations[0])
    for selected in combinations(sites, k):
        hist[label[sum(1 << i for i in selected)]] += 1
    return hist


def descriptors(code, tables):
    sites = occupied(code)
    rows = [[len(sites)] for _ in range(6)]
    keys = [(len(sites),)]
    for table in tables[:2]:
        hist = deck(sites, table)
        for row, rotation in zip(rows, table[2], strict=True):
            row.extend(hist[i] for i in rotation)
        keys.append(min(tuple(row) for row in rows))
    return keys


def summary(groups):
    return {
        "ambiguous_groups": len(groups),
        "ambiguous_orbits": sum(map(len, groups)),
        "unseparated_pairs": sum(comb(len(g), 2) for g in groups),
        "max_multiplicity": max(map(len, groups), default=1),
    }


def census(keys):
    history = []
    for k in range(3):
        grouped = defaultdict(list)
        for code, signature in keys.items():
            grouped[signature[k]].append(code)
        ambiguous = sorted(v for v in grouped.values() if len(v) > 1)
        history.append(summary(ambiguous))
    return history, ambiguous


def crosscheck():
    points = point_maps()
    shifts = [tuple(N * ((x + u) % N) + (y + v) % N for x, y in CELLS) for u, v in CELLS]
    inv = tuple(N * ((-x) % N) + (-y) % N for x, y in CELLS)
    group = {compose(t, p) for t in shifts for p in points}
    check(len(group) == 96 and inv not in group, "incorrect species group")
    check(all(compose(a, b) in group for a in group for b in group), "closure")
    fixed = burnside(group)
    reps = classes(group)
    counts = Counter(code.bit_count() for code in reps)
    check([counts[k] for k in range(17)] == fixed, "enumeration disagrees with Burnside")
    tables = deck_tables(points, shifts)
    keys = {code: descriptors(code, tables) for code in reps}
    all_history, pairs = census(keys)
    half_history, half_pairs = census({c: k for c, k in keys.items() if k[0] == (8,)})
    check(pairs == half_pairs, "collisions outside equal composition")
    check(pairs == [[507, 2034], [5100, 5562]], "third-order collision census")
    for a, b in pairs:
        u = occupied(a)
        check(all(transform(u, p) != b for p in group), "equivalent")
        check(any(transform(u, compose(p, inv)) == b for p in group), "inversion mismatch")
    # Count the ordered embeddings of the chosen support, with multiplicity
    # from its stabilizer. Verify the direct group sums against deck entries.
    chosen = (0, 1, 2, 4)
    rare = {code: deck(occupied(code), tables[2]) for g in pairs for code in g}
    _, label, rotations, stable = tables[2]

    def value(code, sites):
        j = label[sum(1 << i for i in sites)]
        return stable[j] * sum(rare[code][r[j]] for r in rotations)

    feature = [
        [sum((transform(chosen, p) & code) == transform(chosen, p) for p in group) for code in g]
        for g in pairs
    ]
    check(feature == [[value(c, chosen) for c in g] for g in pairs], "four-set count")
    check(all(x != y for x, y in feature), "unresolved")
    supports = [occupied(c) for c in reps if c.bit_count() == 4]
    outcomes = Counter(tuple(value(a, s) != value(b, s) for a, b in pairs) for s in supports)
    shape_audit = []
    for support in supports:
        code = transform(support, SITES)
        partner = min(transform(support, compose(p, inv)) for p in group)
        scores = [[value(a, support), value(b, support)] for a, b in pairs]
        direct = [transform(support, p) for p in group]
        check(
            scores
            == [[sum((image & c) == image for image in direct) for c in pair] for pair in pairs],
            "shape audit",
        )
        resolves = all(x != y for x, y in scores)
        check(not resolves or partner != code, "inversion-invariant discriminator")
        shape_audit.append(
            {
                "mask": code,
                "inverted_mask": partner,
                "counts": scores,
                "resolves_both": resolves,
            }
        )
    return {
        "four_site_shape_audit": shape_audit,
        "group_size": len(group),
        "by_heavy_count": fixed,
        "orbits": len(reps),
        "all_history": all_history,
        "half_history": half_history,
        "inversion_pairs": pairs,
        "feature": feature,
        "four_site_shape_classes": len(supports),
        "classes_resolving_first_only": outcomes[(True, False)],
        "classes_resolving_second_only": outcomes[(False, True)],
        "classes_resolving_both": outcomes[(True, True)],
        "classes_resolving_neither": outcomes[(False, False)],
    }


def pooled_crosscheck():
    """Contrast the full oriented descriptor with individually D3-summed motifs.

    Enumerate every inequivalent shape of two, three and four distinct sites.
    For a shape W count how many of the 96 placements gW lie inside each mask.
    This includes stabilizer multiplicity. No pairing of orientations between
    different motifs survives. The last search considers unweighted individual
    four-site counts, not arbitrary scalar functions of those counts.
    """
    points = point_maps()
    shifts = [tuple(N * ((x + u) % N) + (y + v) % N for x, y in CELLS) for u, v in CELLS]
    group = {compose(t, p) for t in shifts for p in points}
    reps = classes(group)
    supports = {k: [c for c in reps if c.bit_count() == k] for k in (2, 3, 4)}
    placements = {
        s: [transform(occupied(s), g) for g in group] for rows in supports.values() for s in rows
    }

    def count(code, shape):
        return sum((image & code) == image for image in placements[shape])

    keys = {c: (c.bit_count(),) for c in reps}
    stages = []
    collisions = []
    for motifs in (supports[2], supports[3], [23]):
        buckets = defaultdict(list)
        for code in reps:
            keys[code] += tuple(count(code, s) for s in motifs)
            buckets[keys[code]].append(code)
        bad = sorted(grouping for grouping in buckets.values() if len(grouping) > 1)
        stages.append(
            {
                "motifs_added": motifs,
                "classes": len(buckets),
                "summary": summary(bad),
                "half_summary": summary([v for v in bad if v[0].bit_count() == 8]),
            }
        )
        if len(stages) == 2:
            collisions = bad
    values = {c: {s: count(c, s) for s in supports[4]} for g in collisions for c in g}

    def separates(shapes):
        return all(
            len({tuple(values[c][s] for s in shapes) for c in g}) == len(g) for g in collisions
        )

    singles = [s for s in supports[4] if separates([s])]
    pairs = [list(p) for p in combinations(supports[4], 2) if separates(p)]
    check(not singles and [23, 85] in pairs, "pooled separation")
    return {
        "stages": stages,
        "third_order_collisions": collisions,
        "with_shape_23": bad,
        "single_trials": len(supports[4]),
        "single_solutions": singles,
        "pair_trials": comb(len(supports[4]), 2),
        "pair_solutions": pairs,
    }


if __name__ == "__main__":
    print(json.dumps(crosscheck(), indent=2))
