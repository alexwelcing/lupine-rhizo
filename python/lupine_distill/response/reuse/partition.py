"""Find a reusable interior from nonzero translated blocks, independent of their values."""

from __future__ import annotations

from bisect import bisect_left
from dataclasses import dataclass
from heapq import heapify, heappop, heappush
from operator import index

Shift = tuple[int, int, int]
Edge = tuple[int, int, int, int, int]
_ZERO = (0, 0, 0)


@dataclass(frozen=True)
class Partition:
    interface: tuple[int, ...]
    gauge: tuple[Shift, ...]
    forced: tuple[int, ...]
    reason: str


def forced_partition(sites, edges, blocks):
    """Look up a translated self-edge per site without scanning a dense grid.

    Factories sort and combine coefficients. On an unsorted manual operator
    the lookups may miss, but every positive witness is checked explicitly.
    """
    for i in range(sites):
        pos = bisect_left(edges, (i, i))
        if pos < len(edges) and edges[pos] == (i, i, 0, 0, 0):
            pos += 1
        if (
            pos == len(edges)
            or edges[pos][:2] != (i, i)
            or edges[pos][2:] == _ZERO
            or not blocks[pos].any()
        ):
            return None
    ids = tuple(range(sites))
    return Partition(ids, (_ZERO,) * sites, ids, "self-image")


def _cover(conflicts: list[set[int]], degree: list[int]) -> set[int]:
    """Greedy vertex cover. Prefer high original degree to break conflict-count ties."""
    queue = [(-len(row), -degree[i], i) for i, row in enumerate(conflicts) if row]
    heapify(queue)
    boundary = set()
    while queue:
        priority, _, i = heappop(queue)
        if -priority != len(conflicts[i]):
            continue
        boundary.add(i)
        for j in conflicts[i]:
            conflicts[j].remove(i)
            if conflicts[j]:
                heappush(queue, (-len(conflicts[j]), -degree[j], j))
        conflicts[i].clear()
    return boundary


def _candidate(adj, forced, degree, order):
    # Each component gets a spanning tree. Propagate exact labels along tree
    # edges, recording *all* incompatible edges including parallel images.
    labels = [None] * len(adj)
    conflicts = [set() for _ in adj]
    for root in order:
        if labels[root] is not None:
            continue
        labels[root] = _ZERO
        queue = [root]
        for i in queue:
            a, b, c = labels[i]
            for j, x, y, z in adj[i]:
                proposed = (a + x, b + y, c + z)
                if labels[j] is None:
                    labels[j] = proposed
                    queue.append(j)
                elif labels[j] != proposed:
                    conflicts[i].add(j)
                    conflicts[j].add(i)

    # Hitting every conflict preserves the labels on every surviving edge.
    boundary = forced | _cover(conflicts, degree)
    gauge = tuple(_ZERO if i in boundary else label for i, label in enumerate(labels))
    return tuple(sorted(boundary)), gauge


def partition(n: int, edges: tuple[Edge, ...]) -> Partition:
    """Bounded heuristic, not a minimum separator proof.

    An edge i->j with phase exp(+2πi q·R) requires g[j] = g[i] + R.
    A shifted self-edge forces its site onto the interface. Otherwise try
    low- and high-degree roots per component, then verify the winning gauge.
    An empty interface means the entire operator admits fixed labels.
    """
    n = index(n)
    if n < 1:
        raise ValueError("Expected a positive number of sites")
    # Convert NumPy integer inputs to Python integers before arithmetic.
    support = [tuple(map(index, edge)) for edge in edges]
    forced = set()
    for i, j, x, y, z in support:
        if not (0 <= i < n and 0 <= j < n):
            raise ValueError("Block site outside operator")
        if i == j and (x, y, z) != _ZERO:
            forced.add(i)
    if len(forced) == n:
        sites = tuple(range(n))
        return Partition(sites, (_ZERO,) * n, sites, "self-image")

    neighbors = [set() for _ in range(n)]
    for i, j, x, y, z in support:
        if i != j and i not in forced and j not in forced:
            neighbors[i].add((j, x, y, z))
            neighbors[j].add((i, -x, -y, -z))
    adj = [sorted(row) for row in neighbors]
    degree = list(map(len, adj))
    active = sorted(set(range(n)) - forced, key=lambda i: (degree[i], i))
    best = _candidate(adj, forced, degree, active)
    if len(best[0]) > len(forced):
        best = min(
            best, _candidate(adj, forced, degree, reversed(active)), key=lambda p: (len(p[0]), p[0])
        )
    interface, gauge = best
    boundary = set(interface)
    for i, j, x, y, z in support:
        if i not in boundary and j not in boundary:
            a, b, c = gauge[i]
            if (a + x, b + y, c + z) != gauge[j]:
                raise ArithmeticError("Inconsistent interior label")
    return Partition(interface, gauge, tuple(sorted(forced)), "")
