# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.edgeminer against Rust (mirrors 546).

Python is the oracle. Every case is an op-script over a fresh session:
``case("em", edge_specs, ops)``. Edges are ``[start, end, length|None,
payload|None]`` and are addressed by their index in the session edge table
(wrapped/reversed edges created by ops are appended to the table). Edge ids
are a global counter in Python, so results encode an edge as
``[table_index_of_id, is_reverse]``. The first exception aborts the script and
is reported as ``{"error": "<PythonExceptionTypeName>"}``.

Non-portable behaviour (documented, normalised instead of compared raw):

* Python ``set`` iteration order decides which edge ``find_all_simple_chains``,
  ``find_all_loops``, ``find_all_open_chains``, ``LoopFinder`` and
  ``filter_coincident_edges`` start from.  Their result *sets* are compared via
  a canonical form (min over both directions and, for closed chains, all
  rotations; the result list is sorted).
* ``find_loop`` / ``LoopFinder.find_any_loop`` return "any" loop: only
  emptiness, loop-ness and (for ``find_any_loop``) the start edge are compared,
  the exact loop only where the deposit holds a single loop.
* ``filter_close_vertices`` / ``Deposit.unique_vertices`` are documented as
  "not determined which vertex is returned"; the point set is only compared
  where the clusters are exact duplicates, otherwise the count.
* Watchdog timeouts are wall-clock; only the deterministic ``timeout < 0``
  path (always timed out) is compared and the partial ``solutions`` attached
  to ``TimeoutError`` are not.
* Python object identity (TestBasicRequirements, ``is`` checks, ``hash``)
  has no Rust counterpart.
"""

from __future__ import annotations

import random

from ezdxf import edgeminer as em
from ezdxf.math import Vec3, rtree

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def script(edges, ops) -> None:
    case("em", edges, ops)


def E(s, e, length=None, payload=None):
    return [list(s), list(e), length, payload]


def gt(x):
    return em.GAP_TOL if x is None else x


def to(x):
    return em.TIMEOUT if x is None else x


# --------------------------------------------------------------------------
# canonical forms (shared contract with the Rust runner)
# --------------------------------------------------------------------------


def _flip(chain):
    return [[i, not r] for i, r in reversed(chain)]


def canon(chain, closed):
    best = None
    for v in (chain, _flip(chain)):
        rots = range(len(v)) if closed and v else [0]
        for k in rots:
            cand = [[i, r] for i, r in (v[k:] + v[:k])]
            if best is None or cand < best:
                best = cand
    return best if best is not None else []


class Session:
    def __init__(self, spec):
        self.table: list[em.Edge] = []
        self.idx: dict[int, int] = {}
        self.deposits: list[em.Deposit] = []
        self.finders: list[em.LoopFinder] = []
        for s, e, length, payload in spec:
            self.add(
                em.make_edge(s, e, -1.0 if length is None else length, payload=payload)
            )

    def add(self, edge):
        self.table.append(edge)
        self.idx.setdefault(edge.id, len(self.table) - 1)
        return len(self.table) - 1

    def ref(self, r):
        return None if r is None else self.table[r]

    def refs(self, rs):
        return [self.ref(r) for r in rs]

    def chains(self, cs):
        return [self.refs(c) for c in cs]

    def enc(self, e):
        return [self.idx[e.id], e.is_reverse]

    def encs(self, es):
        return [self.enc(e) for e in es]

    def nest(self, x):
        if isinstance(x, list):
            return [self.nest(i) for i in x]
        return self.table[x]

    def canon_enc(self, chain, closed):
        return canon(self.encs(chain), closed)

    def closed_simple(self, chain, gap_tol):
        return len(chain) > 1 and em.isclose(chain[-1].end, chain[0].start, gap_tol=gap_tol)

    def run(self, op):  # noqa: C901
        name, *a = op
        t = self.table
        if name == "edge":
            e = t[a[0]]
            return [self.idx[e.id], e.is_reverse, list(e.start), list(e.end), e.length]
        if name == "reversed":
            return self.add(t[a[0]].reversed())
        if name == "eq":
            return t[a[0]] == t[a[1]]
        if name == "repr":
            return repr(t[a[0]])
        if name == "isclose":
            return em.isclose(Vec3(a[0]), Vec3(a[1]), gap_tol=gt(a[2]))
        if name == "is_forward_connected":
            return em.is_forward_connected(t[a[0]], t[a[1]], gap_tol=gt(a[2]))
        if name == "is_chain":
            return em.is_chain(self.refs(a[0]), gap_tol=gt(a[1]))
        if name == "is_loop":
            return em.is_loop(self.refs(a[0]), gap_tol=gt(a[1]))
        if name == "length":
            return em.length(self.refs(a[0]))
        if name == "shortest_chain":
            return self.encs(em.shortest_chain(self.chains(a[0])))
        if name == "longest_chain":
            return self.encs(em.longest_chain(self.chains(a[0])))
        if name == "reverse_chain":
            return self.encs(em.reverse_chain(self.refs(a[0])))
        if name == "find_sequential_chain":
            return self.encs(em.find_sequential_chain(self.refs(a[0]), gap_tol=gt(a[1])))
        if name == "find_all_sequential_chains":
            r = list(em.find_all_sequential_chains(self.refs(a[0]), gap_tol=gt(a[1])))
            return [self.encs(c) for c in r]
        if name == "unique_chains":
            return [self.encs(c) for c in em.unique_chains(self.chains(a[0]))]
        if name == "subtract_edges":
            return self.encs(em.subtract_edges(self.refs(a[0]), self.refs(a[1])))
        if name == "loop_key":
            key = em.loop_key(self.refs(a[0]), reverse=a[1])
            return [self.idx[i] for i in key]
        if name == "sort_edges_to_base":
            r = em.sort_edges_to_base(self.refs(a[0]), t[a[1]], gap_tol=gt(a[2]))
            return self.encs(r)
        if name == "wrap":
            return self.add(em.wrap_simple_chain(self.refs(a[0]), gap_tol=gt(a[1])))
        if name == "unwrap":
            return self.encs(em.unwrap_simple_chain(t[a[0]]))
        if name == "is_wrapped":
            return em.is_wrapped_chain(t[a[0]])
        if name == "wrapped_edges":
            return self.encs(t[a[0]].payload.edges)
        if name == "flatten":
            return self.encs(list(em.flatten(self.nest(a[0]))))
        if name == "fcv":
            rt = rtree.RTree(Vec3.list(a[0]))
            return len(em.filter_close_vertices(rt, gap_tol=a[1]))
        if name == "fcv_points":
            rt = rtree.RTree(Vec3.list(a[0]))
            return sorted(list(v) for v in em.filter_close_vertices(rt, gap_tol=a[1]))
        if name == "count_checker":
            return em.count_checker(a[0])(self.refs(a[1]))
        if name == "id_gen":
            g = em.make_id_generator(a[0])
            return [g() for _ in range(a[1])]
        if name == "deposit":
            self.deposits.append(em.Deposit(self.refs(a[0]), gap_tol=gt(a[1])))
            return len(self.deposits) - 1
        d = self.deposits[a[0]] if name.startswith(("d_", "find", "fce", "lf_new")) else None
        if name == "d_edges":
            return self.encs(d.edges)
        if name == "d_set_gap_tol":
            d.gap_tol = a[1]
            return None
        if name == "d_degree":
            return d.degree(a[1])
        if name == "d_degrees":
            return list(d.degrees(a[1]))
        if name == "d_degree_counter":
            return sorted([k, v] for k, v in d.degree_counter().items())
        if name == "d_max_degree":
            return d.max_degree
        if name == "d_unique_vertices_count":
            return len(d.unique_vertices())
        if name == "d_unique_vertices":
            return sorted(list(v) for v in d.unique_vertices())
        if name == "d_linked":
            return self.encs(d.edges_linked_to(a[1], -1 if a[2] is None else a[2]))
        if name == "d_nearest":
            e = d.find_nearest_edge(a[1])
            return None if e is None else self.enc(e)
        if name == "d_network":
            return sorted(self.idx[e.id] for e in d.find_network(t[a[1]]))
        if name == "d_all_networks":
            nets = [sorted(self.idx[e.id] for e in n) for n in d.find_all_networks()]
            return sorted(nets, key=lambda n: (len(n), n))
        if name == "d_leafs":
            return self.encs(list(d.find_leafs()))
        if name == "find_simple_chain":
            return self.encs(em.find_simple_chain(d, t[a[1]]))
        if name == "find_all_simple_chains":
            out = []
            for c in em.find_all_simple_chains(d):
                out.append(self.canon_enc(c, self.closed_simple(c, d.gap_tol)))
            return sorted(out)
        if name == "find_loop":
            r = em.find_loop(d, timeout=to(a[1]))
            return [len(r) > 0, em.is_loop(r, gap_tol=d.gap_tol) if len(r) else None]
        if name == "find_loop_canon":
            r = em.find_loop(d)
            assert len(em.find_all_loops(d)) <= 1, "authoring error: not a unique loop"
            return self.canon_enc(r, True)
        if name == "find_all_loops":
            r = em.find_all_loops(d, timeout=to(a[1]))
            return sorted(self.canon_enc(c, True) for c in r)
        if name == "find_all_open_chains":
            r = em.find_all_open_chains(d, to(a[1]))
            out = [self.canon_enc(c, False) for c in r]
            return sorted(out, key=lambda c: (len(c), c))
        if name == "find_loop_by_edge":
            return self.encs(em.find_loop_by_edge(d, t[a[1]], clockwise=a[2]))
        if name in ("fce_count", "fce_geom"):
            eq = em.line_checker() if a[1] is None else em.line_checker(a[1])
            r = em.filter_coincident_edges(d, eq)
            if name == "fce_count":
                return len(r)
            return sorted(sorted([list(e.start), list(e.end)]) for e in r)
        if name == "lf_new":
            self.finders.append(em.LoopFinder(d, timeout=to(a[1])))
            return len(self.finders) - 1
        f = self.finders[a[0]] if name.startswith("lf_") else None
        if name == "lf_search":
            f.search(t[a[1]], stop_at_first_loop=a[2])
            return None
        if name == "lf_any":
            r = f.find_any_loop(self.ref(a[1]))
            return [len(r) > 0, em.is_loop(r) if len(r) else None, self.enc(r[0]) if len(r) else None]
        if name == "lf_len":
            return len(f)
        if name == "lf_solutions":
            return sorted(self.canon_enc(c, True) for c in f)
        raise AssertionError(op)


_ERRORS = (
    TypeError,
    ValueError,
    IndexError,
    ZeroDivisionError,
    AttributeError,
    em.TimeoutError,
)


def python_expected(c: dict):
    spec, ops = c["args"]
    try:
        s = Session(spec)
        return [s.run(op) for op in ops]
    except _ERRORS as e:
        return {"error": type(e).__name__}


def test_edgeminer_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-edgeminer", "edgeminer_runner")


# ==========================================================================
# group 1: Edge, vertex helpers, pure chain functions
# ==========================================================================

# fmt: off
# upstream SimpleLoops (A..G); A has an explicit length of 0.5
#   0   1   2
# 1 +-C-+-G-+
#   |   |   |
#   D   B   F
#   |   |   |
# 0 +-A-+-E-+
SIMPLE = [
    E((0, 0), (1, 0), 0.5, "A"), E((1, 0), (1, 1), None, "B"),
    E((1, 1), (0, 1), None, "C"), E((0, 1), (0, 0), None, "D"),
    E((1, 0), (2, 0), None, "E"), E((2, 0), (2, 1), None, "F"),
    E((2, 1), (1, 1), None, "G"),
]
# upstream grid()
GRID = [
    E((0, 0), (1, 0), None, "A"), E((1, 0), (2, 0), None, "B"),
    E((2, 0), (2, 1), None, "C"), E((2, 1), (2, 2), None, "D"),
    E((2, 2), (1, 2), None, "E"), E((1, 2), (0, 2), None, "F"),
    E((0, 2), (0, 1), None, "G"), E((0, 1), (0, 0), None, "H"),
    E((1, 0), (1, 1), None, "I"), E((1, 1), (1, 2), None, "J"),
    E((0, 1), (1, 1), None, "K"), E((1, 1), (2, 1), None, "L"),
]
# upstream complex_loops()
COMPLEX = [
    E((0, 0), (1, 0), None, "A"), E((1, 0), (1, 1), None, "B"),
    E((1, 1), (0, 1), None, "C"), E((0, 1), (0, 0), None, "D"),
    E((2, 0), (3, 0), None, "E"), E((3, 0), (3, 1), None, "F"),
    E((3, 1), (2, 1), None, "G"), E((2, 1), (2, 0), None, "H"),
    E((1, 1), (2, 1), None, "I"), E((1, 0), (2, 0), None, "J"),
]
# upstream TestSequential: a 6 edge ring
SEQ = [
    E((0, 0), (1, 0), None, "A"), E((1, 0), (2, 0), None, "B"),
    E((2, 0), (2, 1), None, "C"), E((2, 1), (1, 1), None, "D"),
    E((1, 1), (0, 1), None, "E"), E((0, 1), (0, 0), None, "F"),
]
# upstream TestChainFinder
CHAIN = [
    E((0, 0), (1, 0), None, "A"), E((1, 0), (2, 0), None, "B"),
    E((2, 0), (3, 0), None, "C"), E((3, 0), (4, 0), None, "D"),
    E((4, 0), (5, 0), None, "E"), E((2, 0), (2, 1), None, "F"),
    E((2, 1), (2, 2), None, "G"), E((2, 0), (2, -1), None, "I"),
    E((2, -1), (2, -2), None, "J"),
]
# upstream TestOpenChainFinder.test_find_all_open_chains (shuffled H,C,E,D,B,G,F,A,I)
OPEN = [
    E((1, 1), (2, 1), None, "H"), E((2, 2), (3, 2), None, "C"),
    E((2, 3), (3, 3), None, "E"), E((2, 2), (2, 3), None, "D"),
    E((1, 2), (2, 2), None, "B"), E((1, 2), (1, 1), None, "G"),
    E((3, 3), (4, 3), None, "F"), E((0, 2), (1, 2), None, "A"),
    E((2, 1), (2, 0), None, "I"),
]
# upstream TestSortEdgesByAngle: star around (1, 1), A..H counter-clockwise
STAR = [
    E((1, 1), (2, 1), None, "A"), E((1, 1), (2, 2), None, "B"),
    E((1, 1), (1, 2), None, "C"), E((1, 1), (0, 2), None, "D"),
    E((1, 1), (0, 1), None, "E"), E((1, 1), (0, 0), None, "F"),
    E((1, 1), (1, 0), None, "G"), E((1, 1), (2, 0), None, "H"),
]
# fmt: on

ALL_SETS = [SIMPLE, GRID, COMPLEX, SEQ, CHAIN, OPEN, STAR]

# --- make_edge / Edge.reversed / equality / repr -------------------------
script([E((0, 0), (1, 0))], [["edge", 0]])
script([E((0, 0), (1, 0), 0.5)], [["edge", 0]])
script([E((0, 0, 0), (3, 4, 12))], [["edge", 0]])
script([E((1.5, 2.5, 3.5), (-1.25, 0.1, 7.0), 2.75)], [["edge", 0]])
script([E((0, 0), (0, 0))], [["edge", 0]])  # degenerate
script([E((0, 0), (1, 0), 0.0)], [["edge", 0]])  # explicit zero length
script([E((0, 0), (1, 0), -1.0)], [["edge", 0]])  # negative -> distance
script([E((0, 0), (1, 0), -0.5)], [["edge", 0]])
script([E((0, 0), (1, 0), -0.0)], [["edge", 0]])
script([E((0.1, 0.2), (0.7, 0.3))], [["edge", 0]])
script([E((0,), (1, 0))], [["edge", 0]])  # invalid vector
script([E((0, 0), (1, 0, 0, 0))], [["edge", 0]])
script([E((), (1, 0))], [["edge", 0]])
script(
    [E((0, 0), (1, 0), None, "A"), E((0, 0), (1, 0), None, "B")],
    [["eq", 0, 0], ["eq", 0, 1], ["reversed", 0], ["eq", 0, 2], ["edge", 2],
     ["reversed", 2], ["edge", 3], ["eq", 3, 0], ["eq", 2, 1]],
)
script(
    [E((0, 0), (1, 0), 0.25, "A")],
    [["reversed", 0], ["edge", 1], ["repr", 0], ["repr", 1]],
)
script(
    [E((0, 0), (1, 0), None, "A"), E((1, 0), (2, 0), None, "B"),
     E((2, 0), (3, 0), None, "C")],
    [["wrap", [0, 1], None], ["repr", 3], ["wrap", [3, 2], None], ["repr", 4],
     ["reversed", 4], ["repr", 5]],
)

# --- isclose / is_forward_connected --------------------------------------
for a, b, tol in [
    ((0, 0, 0), (0, 0, 0), None),
    ((0, 0, 0), (1e-9, 0, 0), None),  # exactly gap_tol
    ((0, 0, 0), (1.0000001e-9, 0, 0), None),
    ((0, 0, 0), (0.9e-9, 0.9e-9, 0), None),
    ((0, 0, 0), (0.6e-9, 0.6e-9, 0.6e-9), None),
    ((0, 0), (0, 0), 0.0),
    ((0, 0), (1e-300, 0), 0.0),
    ((0, 0), (3, 4), 5.0),  # exactly 5
    ((0, 0), (3, 4), 4.999999999999999),
    ((0, 0, 0), (1, 1, 1), 1.7320508075688772),
    ((0, 0), (1, 0), -1.0),
    ((1, 2, 3), (1, 2, 3), -1.0),
    ((0, 0), (0.1, 0.1), 0.2),
    ((0, 0), (0.1, 0.2), 0.1),
    ((0,), (0, 0), None),
    ((0, 0), (0, 0, 0, 0), None),
]:
    script([], [["isclose", list(a), list(b), tol]])

script(SEQ, [["is_forward_connected", 0, 1, None], ["is_forward_connected", 0, 5, None],
             ["is_forward_connected", 1, 0, None], ["is_forward_connected", 5, 0, None],
             ["is_forward_connected", 0, 2, 1.0], ["is_forward_connected", 0, 2, 1.5],
             ["is_forward_connected", 0, 0, None], ["is_forward_connected", 0, 0, 1.0],
             ["reversed", 1], ["is_forward_connected", 0, 6, None]])
script([E((0, 0), (1, 0)), E((1 + 1e-9, 0), (2, 0)), E((1 + 2e-9, 0), (3, 0))],
       [["is_forward_connected", 0, 1, None], ["is_forward_connected", 0, 2, None],
        ["is_forward_connected", 0, 2, 3e-9], ["is_forward_connected", 0, 1, 0.0]])
script(SEQ, [["is_forward_connected", 0, 1, -1.0]])

# --- is_chain / is_loop ---------------------------------------------------
script(SEQ, [["is_chain", [], None], ["is_chain", [0], None], ["is_chain", [0, 1], None],
             ["is_chain", [0, 1, 2, 3, 4, 5], None], ["is_chain", [0, 2], None],
             ["is_chain", [0, 2], 1.0], ["is_chain", [5, 0], None],
             ["is_chain", [1, 0], None], ["is_chain", [0, 1, 2, 4], None]])
script(SEQ, [["is_loop", [0, 1, 2, 3, 4, 5], None], ["is_loop", [0, 1, 2, 3, 4], None],
             ["is_loop", [0], None], ["is_loop", [0, 2], None], ["is_loop", [0, 2], 1.5],
             ["is_loop", [1, 2, 3, 4, 5, 0], None], ["is_loop", [0, 1, 2, 3, 4], 1.0],
             ["is_loop", [0, 1, 2, 3, 4], 0.99]])
script(SEQ, [["is_loop", [], None]])  # IndexError in the oracle
script([E((0, 0), (0, 0))], [["is_loop", [0], None], ["is_chain", [0], None]])
script([E((0, 0), (1, 0), None, "A")],
       [["reversed", 0], ["is_loop", [0, 1], None], ["is_chain", [0, 1], None],
        ["is_loop", [1, 0], None]])
script([E((0, 0), (1, 0), None, "A")], [["is_loop", [0], None], ["is_loop", [0], 1.0],
                                         ["is_loop", [0], 0.999]])

# --- length / shortest_chain / longest_chain ------------------------------
script(SIMPLE, [["length", []], ["length", [0]], ["length", [0, 1, 2, 3]],
                ["length", [0, 1, 2, 3, 4, 5, 6]]])
script([E((0, 0), (1, 0), 0.1), E((0, 0), (1, 0), 0.2), E((0, 0), (1, 0), 0.3)],
       [["length", [0, 1, 2]], ["length", [2, 1, 0]], ["length", [0, 0, 0]]])
# summation rounding (CPython 3.12 uses Neumaier compensated sum)
script([E((0, 0), (1, 0), 1e100), E((0, 0), (1, 0), 1.0), E((0, 0), (1, 0), 1e-100),
        E((0, 0), (1, 0), 0.1), E((0, 0), (1, 0), 0.7)],
       [["length", [0, 1, 2]], ["length", [1, 0, 2]], ["length", [0, 3, 4, 1]],
        ["length", [3, 4, 3, 4, 3, 4, 3, 4, 3, 4]], ["length", [0, 1, 0, 1, 2]]])
script([E((0, 0), (1, 0), 0.1)] * 10, [["length", list(range(10))]])
script([E((0, 0), (1, 0), -0.0), E((0, 0), (1, 0), -0.0)],
       [["length", [0]], ["length", [0, 1]]])
script(SIMPLE, [["shortest_chain", [[0, 1, 2, 3], [0, 4, 5, 6, 2, 3]]],
                ["longest_chain", [[0, 1, 2, 3], [0, 4, 5, 6, 2, 3]]],
                ["shortest_chain", [[0, 1, 2, 3], [1, 4, 5, 6]]],
                ["longest_chain", [[0, 1, 2, 3], [1, 4, 5, 6]]],
                ["shortest_chain", []], ["longest_chain", []],
                ["shortest_chain", [[]]], ["longest_chain", [[], [0]]],
                ["shortest_chain", [[0], [], [1]]],
                ["longest_chain", [[0, 1], [1, 0], [2, 3]]],  # ties: last wins
                ["shortest_chain", [[2], [1], [3]]]])  # ties: first wins

# --- reverse_chain --------------------------------------------------------
script(SEQ, [["reverse_chain", []], ["reverse_chain", [0]], ["reverse_chain", [0, 1, 2]],
             ["reverse_chain", [0, 1, 2, 3, 4, 5]], ["reverse_chain", [3, 3]],
             ["reversed", 2], ["reverse_chain", [6, 0]]])

# --- subtract_edges / unique_chains / loop_key ----------------------------
script(GRID, [["subtract_edges", list(range(12)), []], ["subtract_edges", [], list(range(12))],
              ["subtract_edges", list(range(12)), [0]], ["subtract_edges", list(range(12)), [0, 1]],
              ["subtract_edges", list(range(12)), list(range(12))],
              ["subtract_edges", [0, 0, 1], [0]], ["subtract_edges", [3, 1, 2], [1, 7]],
              ["reversed", 0], ["subtract_edges", [0, 12, 1], [12]],
              ["subtract_edges", [0, 12, 1], [0]]])
script(GRID, [["unique_chains", []], ["unique_chains", [[0, 1], [1, 0], [0, 1, 2]]],
              ["unique_chains", [[0], [0], [0]]], ["unique_chains", [[], []]],
              ["unique_chains", [[0, 1], [2, 3], [3, 2], [1, 0], [0]]],
              ["reversed", 0], ["unique_chains", [[0, 1], [12, 1]]],
              ["unique_chains", [[0, 0, 1], [0, 1]]]])
script(GRID, [["loop_key", [0, 1, 2], False], ["loop_key", [1, 2, 0], False],
              ["loop_key", [2, 0, 1], False], ["loop_key", [0, 1, 2], True],
              ["loop_key", [2, 1, 0], True], ["loop_key", [3], False],
              ["loop_key", [5, 4, 3, 2], False], ["loop_key", [5, 4, 3, 2], True],
              ["loop_key", [4, 4, 1], False], ["loop_key", [1, 4, 1], True]])
script(GRID, [["loop_key", [], False]])
script(GRID, [["loop_key", [], True]])

# --- find_sequential_chain / find_all_sequential_chains -------------------
script(SEQ, [["find_sequential_chain", [], None], ["find_sequential_chain", [0], None],
             ["find_sequential_chain", [0, 1, 2, 3, 4, 5], None],
             ["find_sequential_chain", [0, 2], None],
             ["find_sequential_chain", [0, 2], 1.0], ["find_sequential_chain", [0, 2], 1.5],
             ["find_sequential_chain", [5, 4, 3, 2, 1, 0], None],
             ["find_sequential_chain", [0, 1, 3, 4], None],
             ["find_sequential_chain", [0, 0], None]])
script(GRID, [["find_sequential_chain", list(range(12)), None],
              ["find_sequential_chain", [8, 9, 5, 4], None],
              ["find_sequential_chain", [0, 8, 9], None],
              ["find_sequential_chain", [11, 9, 10], None]])
script(COMPLEX, [["find_all_sequential_chains", list(range(10)), None],
                 ["find_all_sequential_chains", [], None],
                 ["find_all_sequential_chains", [0], None],
                 ["find_all_sequential_chains", [0, 2, 4, 6], None],
                 ["find_all_sequential_chains", [0, 2, 4, 6], 5.0],
                 ["find_all_sequential_chains", [3, 2, 1, 0], None]])
script(SEQ, [["find_all_sequential_chains", [0, 1, 2, 3, 4, 5], None],
             ["reversed", 1], ["reversed", 4],
             ["find_all_sequential_chains", [0, 6, 2, 3, 7, 5], None],
             ["find_all_sequential_chains", [5, 4, 3, 2, 1, 0], None]])
script(SEQ, [["find_sequential_chain", [0, None], None]])  # TypeError
script(SEQ, [["find_sequential_chain", [None], None]])
script(SEQ, [["find_all_sequential_chains", [0, 1, None], None]])
script(SEQ, [["find_all_sequential_chains", [None], None]])
script(SEQ, [["find_all_sequential_chains", [], None]])

# --- wrap / unwrap / flatten ---------------------------------------------
LINE5 = [E((i, 0), (i + 1, 0), None, "ABCDE"[i]) for i in range(5)]
script(LINE5, [["wrap", [0, 1, 2, 3, 4], None], ["is_wrapped", 5], ["is_wrapped", 0],
               ["wrapped_edges", 5], ["edge", 5], ["unwrap", 5], ["unwrap", 0],
               ["reversed", 5], ["unwrap", 6], ["edge", 6], ["is_wrapped", 6]])
script(LINE5, [["wrap", [], None]])
script(LINE5, [["wrap", [0], None]])
script(LINE5, [["wrap", [0, 2], None]])
script(LINE5, [["reversed", 0], ["wrap", [0, 5], None]])  # A, A' closed loop
script(LINE5, [["wrap", [0, 1], None], ["wrap", [0, 1, 2], 1.0],
               ["wrap", [0, 2], 1.0], ["wrap", [0, 2], 1.5]])
script(LINE5, [["wrap", [3, 4], None], ["wrap", [0, 1], None],
               ["wrap", [2, 5], None],  # C + (D,E)
               ["wrap", [6, 7], None], ["flatten", 8], ["flatten", [8]],
               ["flatten", [[8]]], ["flatten", [[6], 7]], ["flatten", []], ["flatten", [[], []]],
               ["flatten", 0], ["flatten", [0, 1, [2, [3, 4]]]],
               ["reversed", 8], ["flatten", 9], ["unwrap", 9], ["repr", 8]])
script(LINE5, [["wrap", [0, 1], None], ["reversed", 5], ["wrap", [6, 2], None],
               ["wrap", [5, 2], None], ["reversed", 7], ["flatten", 8], ["unwrap", 8],
               ["unwrap", 7]])
script([E((0, 0), (1, 0)), E((1, 0), (2, 0), 7.5), E((2, 0), (3, 0), 0.1)],
       [["wrap", [0, 1, 2], None], ["edge", 3]])
script([E((0, 0), (1, 0)), E((1, 0), (1, 0))],
       [["wrap", [0, 1], None], ["edge", 2]])  # zero length member
script([E((0, 0), (1, 0), None, "A"), E((1, 0), (0, 0), None, "B")],
       [["wrap", [0, 1], None]])  # loop of two
script([E((0, 0), (1, 0), None, "A"), E((1, 0), (0, 0.5), None, "B")],
       [["wrap", [0, 1], 1.0]])  # tolerance turns it into a loop

# --- count_checker / id generator ----------------------------------------
script(GRID, [["count_checker", 0, []], ["count_checker", 1, []], ["count_checker", 2, [0, 1]],
              ["count_checker", 3, [0, 1]], ["count_checker", 0, [0]],
              ["count_checker", -1, []], ["count_checker", 12, list(range(12))]])
script([], [["id_gen", 0, 0], ["id_gen", 0, 3], ["id_gen", 10, 4], ["id_gen", -3, 5]])

# --- filter_close_vertices (standalone) ----------------------------------
case("em", [], [["fcv", [[0, 0], [0, 0], [1, 1], [1, 1]], 1e-9]])  # upstream coincident
case("em", [], [["fcv_points", [[0, 0], [0, 0], [1, 1], [1, 1]], 1e-9]])
case("em", [], [["fcv", [[0, 0], [1, 0], [2, 0], [3, 0]], 1.0]])  # upstream chain
# fmt: off
_g4 = [[x, y] for y in range(4) for x in range(4)]
# fmt: on
case("em", [], [["fcv", _g4, 1.0]])  # upstream grid
case("em", [], [["fcv", _g4, 0.5]])
case("em", [], [["fcv_points", _g4, 0.5]])
case("em", [], [["fcv", _g4, 5.0]])
case("em", [], [["fcv", [[0, 0]], 1e-9]])
case("em", [], [["fcv_points", [[0, 0], [0, 0], [0, 0]], 0.0]])
case("em", [], [["fcv_points", [[0, 0], [5, 5], [10, 0, 3]], 1.0]])
case("em", [], [["fcv", [[0, 0], [10, 0], [20, 0], [0, 10], [10, 10]], 0.5]])
case("em", [], [["fcv_points", [[0, 0, 0], [0, 0, 1], [0, 0, 2]], 0.5]])
case("em", [], [["fcv", [[0, 0, 0], [0, 0, 1], [0, 0, 2]], 0.5]])
case("em", [], [["fcv", [], 1.0]])  # RTree: no points -> ValueError
case("em", [], [["fcv", [[0]], 1.0]])  # TypeError
case("em", [], [["fcv", [[0, 0], [0, 0]], -1.0]])

# --- sort_edges_to_base ---------------------------------------------------
# base := reversed edge so that its end is the star center
script(STAR, [["reversed", 0], ["sort_edges_to_base", [2, 1], 8, None],
              ["sort_edges_to_base", [6, 7], 8, None],
              ["sort_edges_to_base", [7, 1], 8, None],
              ["sort_edges_to_base", [0, 1, 2, 3, 4, 5, 6, 7], 8, None],
              ["sort_edges_to_base", [7, 6, 5, 4, 3, 2, 1, 0], 8, None],
              ["sort_edges_to_base", [], 8, None],
              ["sort_edges_to_base", [3], 8, None]])
script(STAR, [["reversed", 2], ["sort_edges_to_base", [0, 1], 8, None],
              ["sort_edges_to_base", [3, 4], 8, None],
              ["sort_edges_to_base", [1, 3], 8, None],
              ["sort_edges_to_base", [0, 1, 3, 4, 5, 6, 7], 8, None]])
script(STAR, [["reversed", 4], ["sort_edges_to_base", [0, 1, 2, 3, 5, 6, 7], 8, None]])
script(STAR, [["reversed", 6], ["sort_edges_to_base", [0, 1, 2, 3, 4, 5, 7], 8, None]])
script(STAR, [["reversed", 0], ["sort_edges_to_base", [0, 1], 8, None]])  # edge 0 sits on base
script(STAR, [["sort_edges_to_base", [1, 2], 0, None]])  # base end != center: ValueError
script(STAR, [["reversed", 0], ["sort_edges_to_base", [1], 8, None],
              ["sort_edges_to_base", [0, 1], 8, 0.0]])
# edges connected by their end vertex, mixed orientation
script([E((2, 1), (1, 1)), E((2, 2), (1, 1)), E((1, 2), (1, 1)), E((1, 1), (0, 2)),
        E((0, 1), (1, 1)), E((1, 1), (0, 0))],
       [["reversed", 0], ["sort_edges_to_base", [1, 2, 3, 4, 5], 6, None]])
# z values are ignored; tolerance in 2D
script([E((1, 1, 5), (2, 1, 9)), E((1, 1, -3), (1, 2, 7)), E((1, 1.0000000001), (0, 1))],
       [["reversed", 0], ["sort_edges_to_base", [1, 2], 3, None],
        ["sort_edges_to_base", [1, 2], 3, 0.0]])
script([E((1, 1), (1, 1)), E((1, 1), (2, 1))],  # degenerate base
       [["sort_edges_to_base", [1], 0, None]])
script([E((1, 1), (2, 1)), E((1, 1), (1, 2))],  # base angle exactly pi (wrap-around mod tau)
       [["reversed", 0], ["sort_edges_to_base", [0, 1], 2, None]])


# ==========================================================================
# group 2: Deposit, chain finders, loop finders
# ==========================================================================


def dscript(spec, ops, sel=None, gap_tol=None):
    """Script with deposit #0 built from `sel` (default: all edges)."""
    sel = list(range(len(spec))) if sel is None else sel
    script(spec, [["deposit", sel, gap_tol], *ops])


def pts_of(spec):
    return [list(p) for e in spec for p in e[:2]]


# --- Deposit construction errors -----------------------------------------
script(SIMPLE, [["deposit", [], None]])  # RTree needs points
script(SIMPLE, [["deposit", [0, None], None]])  # TypeError (type_check)
script(SIMPLE, [["deposit", [0], None], ["d_edges", 0], ["d_degree_counter", 0],
                ["d_max_degree", 0], ["d_unique_vertices", 0]])  # single edge

# --- degree / degrees / degree_counter / max_degree (TestEdgeDeposit) -----
dscript(SIMPLE, [["d_degree", 0, [0, 0]], ["d_degree", 0, [1, 0]], ["d_degree", 0, [-1, -1]],
                 ["d_degree", 0, [1, 0, 0]], ["d_degree", 0, [1, 0, 1e-10]],
                 ["d_degree", 0, [1, 0, 1e-8]], ["d_degree", 0, [1 + 1e-9, 0]],
                 ["d_degrees", 0, [[0, 0], [1, 0], [-1, -1]]], ["d_degrees", 0, []],
                 ["d_degree_counter", 0], ["d_max_degree", 0],
                 ["d_unique_vertices_count", 0], ["d_unique_vertices", 0], ["d_edges", 0]])
dscript(SIMPLE, [["d_degree", 0, [0]]])
dscript(SIMPLE, [["d_degree", 0, [1, 2, 3, 4]]])
dscript(SIMPLE, [["d_degrees", 0, [[0, 0], [0]]]])
dscript(SIMPLE, [["d_degree", 0, []]])
dscript(SIMPLE, [["d_degree", 0, [0, 0]]], sel=[0, 1, 2, 3])
for _set in ALL_SETS:
    dscript(_set, [["d_degree_counter", 0], ["d_max_degree", 0], ["d_unique_vertices", 0],
                   ["d_unique_vertices_count", 0], ["d_degrees", 0, pts_of(_set)],
                   ["d_leafs", 0], ["d_all_networks", 0]])
for _tol in (0.0, 1e-9, 0.5, 1e9):
    dscript(GRID, [["d_degree_counter", 0], ["d_max_degree", 0], ["d_unique_vertices_count", 0],
                   ["d_degrees", 0, pts_of(GRID)]], gap_tol=_tol)
for _tol in (1.0, 1.5, 2.0):
    dscript(SIMPLE, [["d_degree_counter", 0], ["d_max_degree", 0],
                     ["d_degrees", 0, pts_of(SIMPLE)]], gap_tol=_tol)
dscript(SIMPLE, [["d_degree", 0, [0, 0]], ["d_degree_counter", 0]], gap_tol=-1.0)  # 0 // 0
dscript(SIMPLE, [["d_degree", 0, [0, 0]], ["d_max_degree", 0]], gap_tol=-1.0)
dscript(SIMPLE, [["d_degree", 0, [0, 0]], ["d_unique_vertices_count", 0]], gap_tol=-1.0)
dscript(SIMPLE, [["d_degree_counter", 0], ["d_set_gap_tol", 0, 1.5], ["d_degree_counter", 0],
                 ["d_max_degree", 0], ["d_set_gap_tol", 0, 0.0], ["d_degree_counter", 0]])
# exact duplicate vertices (unique_vertices is deterministic here)
dscript([E((0, 0), (1, 1)), E((0, 0), (1, 1)), E((1, 1), (2, 2))],
        [["d_unique_vertices", 0], ["d_unique_vertices_count", 0], ["d_degree_counter", 0]])
dscript([E((0, 0), (1, 1)), E((1e-10, 0), (1, 1 + 1e-10)), E((1, 1), (2, 2))],
        [["d_degree_counter", 0], ["d_degree", 0, [0, 0]], ["d_degree", 0, [1, 1]]])

# --- edges_linked_to / find_nearest_edge ----------------------------------
dscript(SIMPLE, [["d_linked", 0, [0, 0], None], ["d_linked", 0, [1, 0], None],
                 ["d_linked", 0, [1, 1], None], ["d_linked", 0, [2, 1], None],
                 ["d_linked", 0, [5, 5], None], ["d_linked", 0, [0, 0], 1.0],
                 ["d_linked", 0, [0, 0], 1.5], ["d_linked", 0, [0, 0], 0.0],
                 ["d_linked", 0, [0.5, 0], 0.5], ["d_linked", 0, [0.5, 0], 0.4999999],
                 ["d_linked", 0, [0, 0], -5.0], ["d_linked", 0, [1, 0], 100.0],
                 ["d_linked", 0, [0], None]])
dscript(SIMPLE, [["d_linked", 0, [0, 0], None], ["d_linked", 0, [1, 0], None]], sel=[0, 1, 2, 3])
dscript(GRID, [["d_linked", 0, p, r] for p in ([0, 0], [1, 1], [2, 2], [1, 0], [0.5, 0.5], [3, 3])
               for r in (None, 0.75, 1.0, 1.5, 10.0)])
dscript(GRID, [["d_linked", 0, [1, 1], None]])
for _tol in (0.5, 1.0, 1.5):
    dscript(GRID, [["d_linked", 0, p, None] for p in ([0, 0], [1, 1], [0.5, 0], [2, 1])], gap_tol=_tol)
dscript(SIMPLE, [["d_nearest", 0, [0.5, 0.6]]], sel=[0, 1, 2, 3])  # upstream: C
dscript(SIMPLE, [["d_nearest", 0, p] for p in
                 ([0.5, 0.6], [0.5, -3], [0.4, 0.4], [10, 10], [-5, 0.5], [1, 0.5], [1.5, 0.5],
                  [2.2, 0.9], [0, 0], [1, 1], [0.5, 0.5, 4], [0.5, 1, 0])])
dscript(GRID, [["d_nearest", 0, p] for p in
               ([0.5, 0.5], [1.2, 0.9], [0.1, 1.9], [2, 2], [-1, -1], [3, 1], [1, 1], [0.9, 1.1],
                [1.0, 0.0], [1.5, 1.5, 3.0])])
dscript(GRID, [["d_nearest", 0, [0.5, 0.5]]], gap_tol=-1.0)  # nothing linked -> None
dscript(GRID, [["d_nearest", 0, [0.4, 0.5]]], gap_tol=1.5)
dscript(SIMPLE, [["d_nearest", 0, [0]]])  # TypeError
# degenerate edge: distance_point_line_3d raises ZeroDivisionError -> start distance
dscript([E((1, 1), (1, 1)), E((1, 1), (3, 1))], [["d_nearest", 0, [1, 2]], ["d_nearest", 0, [1.2, 0.2]],
                                                  ["d_nearest", 0, [0.9, 1.0]]])
dscript([E((0, 0), (1, 0)), E((0, 0), (0, 1))], [["d_nearest", 0, [0.2, 0.1]], ["d_nearest", 0, [0.1, 0.2]],
                                                  ["d_nearest", 0, [0.1, 0.1]], ["d_nearest", 0, [-1, -1]]])
dscript([E((0, 0, 0), (1, 0, 0)), E((0, 0, 0), (0, 1, 0)), E((0, 0, 0), (0, 0, 1))],
        [["d_nearest", 0, [0.2, 0.1, 0.05]], ["d_nearest", 0, [0.05, 0.2, 0.1]],
         ["d_nearest", 0, [0.1, 0.05, 0.2]], ["d_nearest", 0, [0.1, 0.1, 0.1]]])

# --- find_network / find_all_networks / find_leafs ------------------------
dscript(SIMPLE, [["d_network", 0, 0], ["d_network", 0, 1], ["d_network", 0, 5]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["d_network", 0, 0], ["d_network", 0, 2]], sel=[0, 2])  # solitary -> empty
dscript(SIMPLE, [["d_network", 0, 1], ["d_network", 0, 6], ["d_network", 0, 3]])
dscript(SIMPLE, [["d_all_networks", 0]])
dscript(SIMPLE, [["d_all_networks", 0]], sel=[0, 2, 5])  # solitary edges: no network
dscript(COMPLEX, [["d_all_networks", 0]], sel=[0, 1, 2, 3, 4, 5, 6, 7])  # upstream: 2 networks
dscript(COMPLEX, [["d_all_networks", 0]], sel=[7, 1, 5, 3, 4, 2, 6, 0])  # shuffled
dscript(COMPLEX, [["d_all_networks", 0], ["d_leafs", 0]])
dscript(COMPLEX, [["d_all_networks", 0]], sel=[0, 1, 6, 7, 9])
dscript(CHAIN, [["d_all_networks", 0], ["d_network", 0, 3], ["d_leafs", 0]])
dscript(SIMPLE, [["d_leafs", 0]], sel=[0, 4, 1, 2, 6])  # upstream: 4 loose ends
dscript(SIMPLE, [["d_leafs", 0]], sel=[0])  # single edge is a leaf
dscript(SIMPLE, [["d_leafs", 0]], sel=[0, 1, 2, 3])  # loops have none
dscript([E((0, 0), (1, 0)), E((1 + 4e-10, 0), (2, 0))], [["d_all_networks", 0], ["d_leafs", 0]])
dscript([E((0, 0), (1, 0)), E((1 + 4e-10, 0), (2, 0))], [["d_all_networks", 0], ["d_leafs", 0]],
        gap_tol=1e-10)
dscript([E((0, 0), (1, 0)), E((1.4, 0), (2, 0)), E((2.8, 0), (3, 0))],
        [["d_all_networks", 0], ["d_leafs", 0]], gap_tol=0.5)
dscript([E((0, 0), (1, 0)), E((1.4, 0), (2, 0)), E((2.8, 0), (3, 0))],
        [["d_all_networks", 0], ["d_leafs", 0]], gap_tol=0.4)
script(SIMPLE, [["reversed", 0], ["deposit", [0, 7, 1, 2], None], ["d_network", 0, 1],
                ["d_all_networks", 0], ["d_leafs", 0], ["d_edges", 0]])  # edge + its reversed copy

# --- find_simple_chain / find_all_simple_chains (TestChainFinder) ---------
dscript(CHAIN, [["find_simple_chain", 0, i] for i in range(9)])
dscript(CHAIN, [["find_simple_chain", 0, i] for i in range(5)], sel=[0, 1, 2, 3, 4])  # upstream
dscript(CHAIN, [["find_all_simple_chains", 0]])  # upstream: 4 chains
dscript(CHAIN, [["find_all_simple_chains", 0]], sel=[8, 6, 4, 2, 0, 1, 3, 5, 7])
for _set in ALL_SETS:
    dscript(_set, [["find_all_simple_chains", 0]])
    dscript(_set, [["find_simple_chain", 0, i] for i in range(len(_set))])
dscript(SIMPLE, [["find_simple_chain", 0, i] for i in range(4)], sel=[0, 1, 2, 3])  # upstream closed loop
dscript(SIMPLE, [["find_all_simple_chains", 0]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["find_all_simple_chains", 0]], sel=[0])
dscript(SIMPLE, [["find_all_simple_chains", 0]], sel=[0, 2])
dscript(SIMPLE, [["find_all_simple_chains", 0]], sel=[3, 2, 1, 0])
dscript(COMPLEX, [["find_all_simple_chains", 0]], sel=[0, 1, 2, 3, 4, 5, 6, 7])
dscript(COMPLEX, [["find_all_simple_chains", 0]], sel=[0, 1, 2, 3, 9])  # loop + tail
dscript([E((0, 0), (1, 0)), E((0, 0), (1, 0)), E((1, 0), (2, 0))],
        [["find_all_simple_chains", 0]])  # parallel edges
dscript([E((0, 0), (1, 0)), E((1, 0), (0, 0))], [["find_all_simple_chains", 0],
                                                  ["find_simple_chain", 0, 0], ["find_simple_chain", 0, 1]])
dscript([E((0, 0), (0, 0))], [["find_all_simple_chains", 0], ["find_simple_chain", 0, 0]])  # degenerate
dscript([E((0, 0), (1, 0)), E((1, 0), (1, 0)), E((1, 0), (2, 0))],
        [["find_all_simple_chains", 0]])  # degenerate in the middle (degree 4 vertex)
dscript([E((0, 0), (1, 0)), E((1 + 5e-10, 0), (2, 0)), E((2 - 5e-10, 0), (3, 0))],
        [["find_all_simple_chains", 0], ["find_simple_chain", 0, 1]])  # gap_tol linked
dscript([E((0, 0), (1, 0)), E((1 + 5e-10, 0), (2, 0)), E((2 - 5e-10, 0), (3, 0))],
        [["find_all_simple_chains", 0]], gap_tol=1e-10)
dscript([E((0, 0), (1, 0)), E((1.4, 0), (2, 0)), E((2.8, 0), (3, 0))],
        [["find_all_simple_chains", 0]], gap_tol=0.5)
dscript([E((0, 0), (1, 0)), E((1, 0), (2, 0)), E((2, 0), (3, 0))],
        [["reversed", 1], ["find_simple_chain", 0, 3], ["find_simple_chain", 0, 0],
         ["find_simple_chain", 0, 2]])
dscript([E((0, 0), (1, 0)), E((2, 0), (1, 0)), E((2, 0), (3, 0))],  # mixed orientation chain
        [["find_all_simple_chains", 0], ["find_simple_chain", 0, 1], ["find_simple_chain", 0, 2]])
dscript(SIMPLE, [["find_simple_chain", 0, 5]], sel=[0, 1])  # start edge not in deposit
dscript(SIMPLE, [["find_all_simple_chains", 0]], gap_tol=-1.0)

# --- find_loop ------------------------------------------------------------
# NOTE: find_loop starts the LoopFinder at an arbitrary (set order) packed edge, so
# only deposits where every edge lies on a loop (or no loop exists) are order independent
for _set, _sel in [(SIMPLE, None), (GRID, None), (COMPLEX, None), (SEQ, None),
                   (SIMPLE, [0, 1, 2, 3]), (COMPLEX, [0, 1, 2, 3, 4, 5, 6, 7]),
                   (COMPLEX, [0, 1, 2, 3, 9]),  # loop + tail: pure loop chain returned
                   (CHAIN, None), (OPEN, None), (STAR, None), (SIMPLE, [0]), (SIMPLE, [0, 2]),
                   (SIMPLE, [0, 1]), (SIMPLE, [0, 1, 2]), (SIMPLE, [3, 2, 1, 0]), (GRID, [0, 1, 8, 9, 10, 11, 7, 6, 5, 4, 3, 2])]:
    dscript(_set, [["find_loop", 0, None]], sel=_sel)
dscript(SIMPLE, [["find_loop", 0, 30.0]])
dscript(SIMPLE, [["find_loop", 0, -1.0]])  # TimeoutError (LoopFinder reached)
dscript(GRID, [["find_loop", 0, -1.0]])
dscript(CHAIN, [["find_loop", 0, -1.0]])
dscript(SIMPLE, [["find_loop", 0, -1.0]], sel=[0, 1, 2, 3])  # pure loop returns before the finder
dscript(SIMPLE, [["find_loop", 0, -1.0]], sel=[0])
dscript(SIMPLE, [["find_loop_canon", 0]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["find_loop_canon", 0]], sel=[3, 1, 0, 2])
dscript(COMPLEX, [["find_loop_canon", 0]], sel=[0, 1, 2, 3, 9])
dscript(COMPLEX, [["find_loop_canon", 0]], sel=[4, 5, 6, 7, 9])
dscript(SEQ, [["find_loop_canon", 0]])
dscript([E((0, 0), (1, 0)), E((1, 0), (1, 1)), E((1, 1), (0, 0))], [["find_loop_canon", 0]])
dscript([E((0, 0), (1, 0)), E((1, 1), (1, 0)), E((1, 1), (0, 0))], [["find_loop_canon", 0]])  # mixed
dscript([E((0, 0), (1, 0)), E((1, 0), (0, 0))], [["find_loop_canon", 0], ["find_loop", 0, None]])  # two edge loop
dscript(SIMPLE, [["find_loop", 0, None]], gap_tol=-1.0)

# --- find_all_loops (TestAPIFunction, TestFindAllDisconnectedLoops, grid) -
dscript(SIMPLE, [["find_all_loops", 0, None]])  # upstream: 3 loops
dscript(GRID, [["find_all_loops", 0, None]])  # upstream: 13 loops
dscript(COMPLEX, [["find_all_loops", 0, None]])
dscript(COMPLEX, [["find_all_loops", 0, None]], sel=[0, 1, 2, 3, 4, 5, 6, 7])  # 2 disconnected
dscript(COMPLEX, [["find_all_loops", 0, None]], sel=[7, 1, 5, 3, 4, 2, 6, 0])  # shuffled
dscript(COMPLEX, [["find_all_loops", 0, None]], sel=[0, 1, 2, 3, 9])  # loop + tail
dscript(COMPLEX, [["find_all_loops", 0, None]], sel=[0, 1, 2, 3, 4])  # loop + solitary edge: quirk
dscript(COMPLEX, [["find_all_loops", 0, None]], sel=[0, 1, 2, 3, 4, 5])
dscript(COMPLEX, [["find_all_loops", 0, None]], sel=[0, 1, 2, 3, 8, 9])
dscript(SIMPLE, [["find_all_loops", 0, None]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["find_all_loops", 0, None]], sel=[0])
dscript(SIMPLE, [["find_all_loops", 0, None]], sel=[0, 2])
dscript(SIMPLE, [["find_all_loops", 0, None]], sel=[0, 1])
dscript(SEQ, [["find_all_loops", 0, None]])
dscript(CHAIN, [["find_all_loops", 0, None]])
dscript(OPEN, [["find_all_loops", 0, None]])
dscript(STAR, [["find_all_loops", 0, None]])
dscript(SIMPLE, [["find_all_loops", 0, 30.0]])
dscript(SIMPLE, [["find_all_loops", 0, -1.0]])  # TimeoutError
dscript(GRID, [["find_all_loops", 0, -1.0]])
dscript(SIMPLE, [["find_all_loops", 0, -1.0]], sel=[0, 1, 2, 3])  # pure loop: no finder
dscript(CHAIN, [["find_all_loops", 0, -1.0]])
dscript([E((0, 0), (1, 0)), E((1, 0), (0, 0))], [["find_all_loops", 0, None]])
dscript([E((0, 0), (1, 0)), E((1, 0), (0, 0)), E((1, 0), (2, 0))], [["find_all_loops", 0, None]])
# theta graph: two junctions linked by three paths
dscript([E((0, 0), (1, 0)), E((1, 0), (2, 0)), E((2, 0), (2, 1)), E((2, 1), (1, 1)),
         E((1, 1), (0, 1)), E((0, 1), (0, 0)), E((1, 0), (1, 1))],
        [["find_all_loops", 0, None], ["find_all_simple_chains", 0], ["find_loop", 0, None]])
dscript([E((0, 0), (1, 0)), E((1, 0), (1, 1)), E((1, 1), (0, 1)), E((0, 1), (0, 0)),
         E((1 + 4e-10, 0), (2, 0)), E((2, 0), (2, 1)), E((2, 1), (1, 1 - 3e-10))],
        [["find_all_loops", 0, None], ["find_all_simple_chains", 0]])  # gap_tol joins
dscript([E((0, 0), (1, 0)), E((1.2, 0), (1.2, 1)), E((1, 1), (0, 1)), E((0, 1), (0, 0))],
        [["find_all_loops", 0, None]], gap_tol=0.3)
dscript([E((0, 0), (1, 0)), E((1.2, 0), (1.2, 1)), E((1, 1), (0, 1)), E((0, 1), (0, 0))],
        [["find_all_loops", 0, None]], gap_tol=0.1)
dscript(SIMPLE, [["find_all_loops", 0, None]], gap_tol=-1.0)

# --- find_all_open_chains (TestOpenChainFinder) ---------------------------
dscript(OPEN, [["find_all_open_chains", 0, None]])  # upstream: 6 chains
dscript(CHAIN, [["find_all_open_chains", 0, None]])
dscript(SIMPLE, [["find_all_open_chains", 0, None]], sel=[0, 1, 2, 3])  # closed loop: none
dscript(SIMPLE, [["find_all_open_chains", 0, None]], sel=[0, 1, 2, 3, 4])  # indirect loop: none
dscript(SIMPLE, [["find_all_open_chains", 0, None]])
dscript(SIMPLE, [["find_all_open_chains", 0, None]], sel=[0])
dscript(SIMPLE, [["find_all_open_chains", 0, None]], sel=[0, 2, 5])
dscript(STAR, [["find_all_open_chains", 0, None]])  # chains pass through the junction
dscript(GRID, [["find_all_open_chains", 0, None]])
dscript(COMPLEX, [["find_all_open_chains", 0, None]])
dscript(COMPLEX, [["find_all_open_chains", 0, None]], sel=[0, 1, 2, 3, 9])
dscript(SEQ, [["find_all_open_chains", 0, None]])
dscript(SEQ, [["find_all_open_chains", 0, None]], sel=[0, 1, 2, 3])
dscript(OPEN, [["find_all_open_chains", 0, None]], sel=[8, 7, 6, 5, 4, 3, 2, 1, 0])
dscript(OPEN, [["find_all_open_chains", 0, 30.0]])
dscript(OPEN, [["find_all_open_chains", 0, -1.0]])  # TimeoutError
dscript(CHAIN, [["find_all_open_chains", 0, -1.0]])
dscript(SIMPLE, [["find_all_open_chains", 0, -1.0]], sel=[0, 1, 2, 3])  # no leafs: no search
dscript([E((0, 0), (1, 0)), E((1 + 5e-10, 0), (2, 0)), E((2 - 5e-10, 0), (2, 1))],
        [["find_all_open_chains", 0, None]])
dscript([E((0, 0), (1, 0)), E((1.4, 0), (2, 0)), E((2.8, 0), (3, 0))],
        [["find_all_open_chains", 0, None]], gap_tol=0.5)
dscript([E((0, 0), (1, 0)), E((1, 0), (1, 1)), E((1, 1), (0, 1)), E((0, 1), (0, 0))],
        [["reversed", 1], ["deposit", [0, 4, 2, 3], None], ["find_all_open_chains", 1, None]])
dscript(SIMPLE, [["find_all_open_chains", 0, None]], gap_tol=-1.0)

# --- find_loop_by_edge (TestFindLoopByEdge) -------------------------------
dscript(GRID, [["find_loop_by_edge", 0, 0, True], ["find_loop_by_edge", 0, 0, False]])  # upstream
dscript(GRID, [["find_loop_by_edge", 0, i, cw] for i in range(12) for cw in (True, False)])
dscript(SIMPLE, [["find_loop_by_edge", 0, i, cw] for i in range(7) for cw in (True, False)])
dscript(COMPLEX, [["find_loop_by_edge", 0, i, cw] for i in range(10) for cw in (True, False)])
dscript(SEQ, [["find_loop_by_edge", 0, i, True] for i in range(6)])
dscript(CHAIN, [["find_loop_by_edge", 0, i, cw] for i in range(9) for cw in (True, False)])  # dead ends
dscript(STAR, [["find_loop_by_edge", 0, i, True] for i in range(8)])
dscript(SIMPLE, [["find_loop_by_edge", 0, 0, True]], sel=[0])  # < 2 edges
dscript(SIMPLE, [["find_loop_by_edge", 0, 0, True], ["find_loop_by_edge", 0, 1, False]], sel=[0, 1])
dscript(SIMPLE, [["find_loop_by_edge", 0, 0, True], ["find_loop_by_edge", 0, 2, False]],
        sel=[0, 1, 2, 3])
dscript(SIMPLE, [["find_loop_by_edge", 0, 4, True]], sel=[0, 1, 2, 3])  # start not in deposit
dscript(GRID, [["reversed", 0], ["reversed", 4], ["find_loop_by_edge", 0, 12, True],
               ["find_loop_by_edge", 0, 13, False], ["find_loop_by_edge", 0, 13, True]])
dscript(GRID, [["find_loop_by_edge", 0, 0, True]], gap_tol=-1.0)
# z is ignored by the angle sort but not by the vertex search
dscript([E((0, 0, 0), (1, 0, 0)), E((1, 0, 0), (1, 1, 0)), E((1, 1, 0), (0, 0, 0)),
         E((1, 0, 0), (1, -1, 0)), E((1, -1, 0), (0, 0, 0))],
        [["find_loop_by_edge", 0, 0, True], ["find_loop_by_edge", 0, 0, False]])

# --- LoopFinder -----------------------------------------------------------
dscript(SIMPLE, [["lf_new", 0, None]], sel=[0])  # ValueError: two or more edges
dscript(SIMPLE, [["lf_new", 0, None]], sel=[0, 1])
dscript(SIMPLE, [["lf_new", 0, None], ["lf_len", 0], ["lf_solutions", 0]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, False], ["lf_len", 0],
                 ["lf_solutions", 0]], sel=[0, 1, 2, 3])  # upstream A,B,C,D
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 3, False], ["lf_len", 0],
                 ["lf_solutions", 0]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, False], ["lf_search", 0, 3, False],
                 ["lf_search", 0, 1, False], ["lf_len", 0], ["lf_solutions", 0]],
        sel=[0, 1, 2, 3])  # unique solutions
dscript(SIMPLE, [["lf_new", 0, 10], ["lf_search", 0, 0, False], ["lf_len", 0],
                 ["lf_solutions", 0]])  # upstream A..G: 2 loops
dscript(SIMPLE, [["lf_new", 0, None], ["lf_any", 0, 0], ["lf_len", 0]])  # upstream: len > 3
dscript(SIMPLE, [["lf_new", 0, None], ["lf_any", 0, None]])
dscript(SIMPLE, [["lf_new", 0, None], ["lf_any", 0, 5]])  # F is on a loop
dscript(SIMPLE, [["lf_new", 0, None], ["lf_any", 0, 4]], sel=[0, 1, 2, 3, 4])  # pendant: no loop
dscript(CHAIN, [["lf_new", 0, None], ["lf_any", 0, 0], ["lf_len", 0], ["lf_solutions", 0]])
dscript(GRID, [["lf_new", 0, None], ["lf_search", 0, 0, False], ["lf_len", 0],
               ["lf_solutions", 0]])
dscript(GRID, [["lf_new", 0, None]] + [["lf_search", 0, i, False] for i in range(12)]
        + [["lf_len", 0], ["lf_solutions", 0]])
dscript(GRID, [["lf_new", 0, None], ["lf_any", 0, 4], ["lf_len", 0]])
dscript(COMPLEX, [["lf_new", 0, None]] + [["lf_search", 0, i, False] for i in range(10)]
        + [["lf_len", 0], ["lf_solutions", 0]])
dscript(SIMPLE, [["lf_new", 0, -1.0], ["lf_search", 0, 0, False]])  # TimeoutError
dscript(SIMPLE, [["lf_new", 0, -1.0], ["lf_any", 0, None]])
dscript(SIMPLE, [["lf_new", 0, -1.0], ["lf_len", 0]])  # no search: no timeout
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, True], ["lf_len", 0]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, True], ["lf_search", 0, 4, True],
                 ["lf_len", 0]])
dscript(SIMPLE, [["lf_new", 0, None], ["d_set_gap_tol", 0, 0.1], ["lf_search", 0, 0, False],
                 ["lf_len", 0]], sel=[0, 1, 2, 3])
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, False], ["lf_len", 0]], gap_tol=1.2)
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, False], ["lf_len", 0],
                 ["lf_solutions", 0]], gap_tol=0.6)
dscript(SIMPLE, [["lf_new", 0, None], ["lf_search", 0, 0, False], ["lf_len", 0]],
        gap_tol=-1.0)

# --- filter_coincident_edges ----------------------------------------------
dscript(GRID * 2, [["fce_count", 0, None], ["fce_geom", 0, None]])  # upstream: 12
_rev = [E(e[1], e[0]) for e in GRID]
dscript(GRID + _rev, [["fce_count", 0, None], ["fce_geom", 0, None]])  # reversed duplicates
dscript(GRID, [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript(SIMPLE, [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript(SIMPLE + SIMPLE[:3], [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript(GRID * 3, [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript(CHAIN + [E((0, 0), (5, 0))], [["fce_count", 0, None], ["fce_geom", 0, None]])  # different length
dscript(STAR + STAR, [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript([E((0, 0), (1, 0)), E((0, 1e-10), (1, 0)), E((0, 0), (1, 1e-8))],
        [["fce_count", 0, None], ["fce_count", 0, 0.0], ["fce_count", 0, 1e-7], ["fce_count", 0, 1e-12]])
dscript([E((0, 0, 0), (1, 0, 0)), E((0, 0, 1e-8), (1, 0, 0))],
        [["fce_count", 0, None], ["fce_count", 0, 1e-7], ["fce_count", 0, 1e-9]])
dscript([E((0, 0), (1, 0)), E((1, 0), (0, 0))], [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript([E((0, 0), (1, 0)), E((0, 0), (1, 0)), E((5, 5), (6, 6)), E((5, 5), (6, 6))],
        [["fce_count", 0, None], ["fce_geom", 0, None]])  # disconnected groups
dscript([E((0, 0), (0, 0)), E((0, 0), (0, 0))], [["fce_count", 0, None], ["fce_geom", 0, None]])
dscript([E((0, 0), (1, 0)), E((0, 0), (1, 0))], [["fce_count", 0, None]], gap_tol=-1.0)
dscript([E((0, 0), (1, 0)), E((0, 0), (1, 0)), E((10, 0), (11, 0))],
        [["fce_count", 0, None], ["fce_geom", 0, None]], gap_tol=0.0)

# --- seeded random graphs (exercise rtree order / tolerance clustering) ---
def rand_graph(seed, npts, nedges, near=False):
    rnd = random.Random(seed)
    pts = [[round(rnd.uniform(0, 10), 3), round(rnd.uniform(0, 10), 3)] for _ in range(npts)]
    pairs, out = set(), []
    for _ in range(400):
        if len(out) >= nedges:
            break
        i, j = rnd.sample(range(npts), 2)
        if (min(i, j), max(i, j)) in pairs:
            continue
        pairs.add((min(i, j), max(i, j)))
        s, e = list(pts[i]), list(pts[j])
        if near:
            s[0] += rnd.choice([0.0, 3e-10])
            e[1] += rnd.choice([0.0, -3e-10])
        out.append(E(s, e))
    return out, pts, rnd


for _seed in range(24):
    _n = 4 + _seed % 5
    _g, _pts, _rnd = rand_graph(_seed, _n, 4 + _seed % 7, near=bool(_seed % 2))
    _probe = [_rnd.uniform(0, 10) for _ in range(2)]
    dscript(_g, [
        ["d_degree_counter", 0], ["d_max_degree", 0], ["d_leafs", 0], ["d_all_networks", 0],
        ["d_degrees", 0, _pts], ["d_linked", 0, _pts[0], None], ["d_linked", 0, _probe, 3.0],
        ["d_nearest", 0, _probe], ["d_network", 0, 0],
        ["find_all_simple_chains", 0], ["find_all_open_chains", 0, None],
        ["find_all_loops", 0, None], ["fce_count", 0, None],
        *[["find_simple_chain", 0, i] for i in range(len(_g))],
        *[["find_loop_by_edge", 0, i, cw] for i in range(len(_g)) for cw in (True, False)],
    ])
# a grid of random radii over a bigger pool: tree with several levels
_g, _pts, _rnd = rand_graph(99, 30, 40)
dscript(_g, [["d_degree_counter", 0], ["d_leafs", 0], ["d_all_networks", 0],
             *[["d_linked", 0, _pts[i], _rnd.uniform(0, 5)] for i in range(10)],
             *[["d_nearest", 0, [_rnd.uniform(0, 10), _rnd.uniform(0, 10)]] for _ in range(10)],
             ["find_all_simple_chains", 0]])
for _seed in range(3):
    _g, _pts, _rnd = rand_graph(200 + _seed, 40, 60)
    dscript(_g, [["d_degree_counter", 0], ["d_max_degree", 0], ["d_leafs", 0], ["d_all_networks", 0],
                 *[["d_linked", 0, _pts[i], 0.0] for i in range(40)],
                 ["find_all_simple_chains", 0], ["fce_count", 0, None]])
