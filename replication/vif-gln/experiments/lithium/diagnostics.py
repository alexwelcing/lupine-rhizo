"""Post hoc tests using privileged relaxed images. No feedback into the primary model."""

import numpy as np

from extract import require


def profile(records, pred, k):
    edges = sorted(records)
    selected = set(sorted(edges, key=lambda e: pred[e]["augmented"])[:k])
    rows = []
    for e in edges:
        y = np.asarray(records[e]["relative_ev"])
        require(len(y) % 2 == 1, "No unique center")
        ends = y[[0, -1]]
        full, partial, span = np.ptp(y), np.ptp(y[[0, len(y) // 2, -1]]), np.ptp(ends)
        well = ends.min() - y.min()
        crest = y.max() - ends.max()
        require(abs(span + well + crest - full) < 1e-10 and span <= partial <= full, "Sample bound")
        rows.append(
            dict(
                edge=e,
                chosen=e in selected,
                range=full,
                span=span,
                center=partial,
                dip=well,
                rise=crest,
                pred=pred[e]["augmented"],
            )
        )

    def describe(group):
        def guard(which):
            # More than 1e-10 eV margin over 0.4 avoids edge cases from float conversion.
            return dict(
                excluded=sum(int(r[which] > 0.4000000001) for r in group),
                # If each observed image is within eps of its archived value, the
                # observed span can shrink by 2 eps. The lower bound loses 2 eps more.
                robust_for_all_perturbations_mev={
                    str(eps): sum(int(r[which] > 0.4000000001 + 4 * eps / 1000) for r in group)
                    for eps in (10, 25, 50, 100)
                },
                center_missed_high={
                    r["edge"]: [float(r[which]), float(r["range"])]
                    for r in group
                    if which == "center" and r["range"] > 0.4 and r[which] <= 0.4000000001
                },
                mean_under_ev=float(np.mean([r["range"] - r[which] for r in group])),
                worst_under_ev=float(max(r["range"] - r[which] for r in group)),
            )

        return dict(
            n=len(group),
            exceed=sum(int(r["range"] > 0.4) for r in group),
            below_lower_endpoint=sum(int(r["dip"] > 1e-10) for r in group),
            above_higher_endpoint=sum(int(r["rise"] > 1e-10) for r in group),
            endpoints=guard("span"),
            endpoints_center=guard("center"),
        )

    chosen = [r for r in rows if r["chosen"]]
    return dict(
        all=describe(rows),
        selected=describe(chosen),
        worst_selected=max(chosen, key=lambda r: r["range"]),
        lowest_missed=min((r for r in rows if not r["chosen"]), key=lambda r: r["range"]),
    )


def swaps(edges, augmented, base, direct, pred, truth, k):
    def differing(a, b):
        return {e: float(truth[i]) for i, e in enumerate(edges) if a[i] <= k < b[i]}

    return dict(
        enter=differing(augmented, base),
        leave=differing(base, augmented),
        direct_order_changes=int((augmented != direct).sum()),
        max_direct_displacement_ev=max(abs(r["augmented"] - r["real"]) for r in pred.values()),
    )
