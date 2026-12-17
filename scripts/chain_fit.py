#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Does a chain of straight edges of OUR STEP file have ONE curve behind it? For each chain (two or more sharp edges of ours that sit on one sharp
edge of the CAD's own file: the `c-chain` of `kit_targets.py edges`) it fits a line, a circle, an ellipse and a cubic B-spline with few control
points to the VERTICES of the chain (they are on the true curve, the chords are a sagitta inside it: h*h/(8r)), measures each residual and the
distance of the fitted curve from the true edge, and says what the CAD's edge is (kind, radius, centre) and what the faces around it are (a strip of
flat facets whose normals are all perpendicular to one direction is an extrusion; whose tips lie on a small circle of the unit sphere, a surface of
revolution).

    python3 chain_fit.py OURS.step ORIGINAL.step [--min-edge-mm 2.0] > rows.jsonl      (one JSON line per chain)

`verdict` is the simplest curve that keeps every vertex within the uncertainty that OUR file declares (`U`, mm): line, circle, ellipse, spline
(the fewest control points, at most two thirds of the vertices) or none. No threshold of its own: a fit counts only if numbers are left after its
unknowns (2n - 6 for a circle, 2n - 8 for an ellipse, 2n - 3c for a spline of c control points: n vertices and one position along the curve each);
below that it is an interpolation and `verdict` is `unconstrained`.

Needs OpenCASCADE and numpy (`venv/bin/pip install cadquery-ocp numpy`, `doc/building.md`).
"""
import argparse
import collections
import json
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.GeomAPI import GeomAPI_ProjectPointOnCurve
    from OCP.GeomAbs import GeomAbs_BezierCurve, GeomAbs_BSplineCurve, GeomAbs_Circle, GeomAbs_Ellipse, GeomAbs_Hyperbola, GeomAbs_Line, GeomAbs_Parabola
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_VERTEX
    from OCP.TopExp import TopExp
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Pnt

    CURVES = {GeomAbs_Line: "line", GeomAbs_Circle: "circle", GeomAbs_Ellipse: "ellipse", GeomAbs_Hyperbola: "hyperbola", GeomAbs_Parabola: "parabola",
              GeomAbs_BSplineCurve: "bspline", GeomAbs_BezierCurve: "bspline"}

DEGREE = 3


def uncertainty(path):
    """The uncertainty (mm) that the file declares: the first UNCERTAINTY_MEASURE_WITH_UNIT of the STEP (our files are in mm)."""
    with open(path, encoding="utf-8", errors="replace") as f:
        m = re.search(r"UNCERTAINTY_MEASURE_WITH_UNIT\(LENGTH_MEASURE\(([-+0-9.eE]+)\)", f.read())
    return float(m.group(1)) if m else None


# ---- the chains of a file: the same grouping as `kit_targets.classify_edges`, but with all the pieces ----

def chains_of(ours, original, min_edge=2.0):
    """[{pieces: [row indices of ours], twin: row of the original}] for every original sharp edge that two or more sharp edges of ours sit on
    (the three points test of `kit_targets.twins`) and whose lengths add up to the original's (`kit_targets.SIZE`), `min_edge` mm or longer."""
    rows, orows = kt.edge_rows(ours)[0], kt.edge_rows(original)[0]
    near = kt.NEAR * original.diagonal
    by = collections.defaultdict(list)
    for n, m in kt.twins(rows, orows, near).items():
        by[m].append(n)
    found = []
    for m, ns in sorted(by.items()):
        total = sum(rows[n]["length"] for n in ns)
        if len(ns) > 1 and total >= min_edge and abs(total - orows[m]["length"]) <= kt.SIZE * max(total, orows[m]["length"]) + near:
            found.append({"pieces": ns, "twin": m})
    return rows, orows, found


def vertex_points(step):
    """{vertex id as `edge_rows` numbers it: xyz}."""
    ids = fcl.ShapeMap()
    TopExp.MapShapes_s(step.shape, TopAbs_VERTEX, ids)
    return {i - 1: np.array(BRep_Tool.Pnt_s(TopoDS.Vertex(ids.FindKey(i))).Coord()) for i in range(1, ids.Extent() + 1)}


def path_of(rows, ns):
    """(vertex ids in order along the chain, closed, simple): simple = every vertex has at most two pieces of the chain (a path or a loop)."""
    at = collections.defaultdict(list)
    for n in ns:
        for v in rows[n]["ends"]:
            at[v].append(n)
    simple = all(len(p) <= 2 for p in at.values())
    start = next((v for v, p in at.items() if len(p) == 1), next(iter(at)))
    order, seen, v = [start], set(), start
    while True:
        nxt = [n for n in at[v] if n not in seen]
        if not nxt:
            break
        n = nxt[0]
        seen.add(n)
        a, b = rows[n]["ends"]
        v = b if a == v else a
        if v == start:
            break
        order.append(v)
    return order, v == start and len(order) > 2, simple and len(seen) == len(ns)


# ---- the fits: each gives (residuals at the points: 3D distance from each point to the curve, parameters) ----

def frame(P):
    """(centre, rows of an orthonormal basis: two in the plane of best fit, then its normal)."""
    c = P.mean(axis=0)
    return c, np.linalg.svd(P - c)[2]


def unwrapped(angles, closed):
    """The parameters of a chain along a closed curve (an angle each): the whole turn when the chain is closed, else the span of the unwrapped angles."""
    a = np.unwrap(angles)
    return np.linspace(a[0], a[0] + 2 * math.pi, 120) if closed else np.linspace(a[0], a[-1], 120)


def fit_line(P):
    c, b = frame(P)
    return np.linalg.norm((P - c) @ b[1:].T, axis=1), {"direction": b[0], "centre": c, "sample": lambda ordered, closed: np.array([ordered[0] + (ordered[-1] - ordered[0]) * k / 59 for k in range(60)])}


def circle_2d(q):
    """Algebraic (Kasa) circle, then Gauss-Newton on the distances: (centre xy, radius)."""
    A = np.c_[2 * q, np.ones(len(q))]
    s = np.linalg.lstsq(A, (q * q).sum(axis=1), rcond=None)[0]
    c, r = s[:2], math.sqrt(max(s[2] + s[0] ** 2 + s[1] ** 2, 1e-30))
    for _ in range(20):
        d = q - c
        rho = np.linalg.norm(d, axis=1)
        J = np.c_[-d / rho[:, None], -np.ones(len(q))]
        step = np.linalg.lstsq(J, r - rho, rcond=None)[0]
        c, r = c + step[:2], r + step[2]
        if np.abs(step).max() < 1e-12 * (1 + r):
            break
    return c, r


def fit_circle(P):
    c0, b = frame(P)
    q, h = (P - c0) @ b[:2].T, (P - c0) @ b[2]
    c, r = circle_2d(q)
    rho = np.linalg.norm(q - c, axis=1)

    def sample(ordered, closed):
        d = (ordered - c0) @ b[:2].T - c
        t = unwrapped(np.arctan2(d[:, 1], d[:, 0]), closed)
        return c0 + (c[0] + r * np.cos(t))[:, None] * b[0] + (c[1] + r * np.sin(t))[:, None] * b[1]

    return np.hypot(rho - r, h), {"radius": r, "centre": c0 + c[0] * b[0] + c[1] * b[1], "axis": b[2], "sample": sample}


def ellipse_distance(q, p):
    """Distance from each point of q (n x 2, in the frame of the ellipse: centre at 0, axes on x and y) to the ellipse x^2/a^2 + y^2/b^2 = 1."""
    a, b = p
    t = np.linspace(0, 2 * math.pi, 721)[:-1]
    e = np.c_[a * np.cos(t), b * np.sin(t)]
    t0 = t[np.argmin(((q[:, None, :] - e[None]) ** 2).sum(axis=2), axis=1)]
    for _ in range(12):  # Newton on the foot point: d/dt |E(t) - q|^2 / 2 = 0
        s, c = np.sin(t0), np.cos(t0)
        f = (a * a - b * b) * s * c - a * q[:, 0] * s + b * q[:, 1] * c
        df = (a * a - b * b) * (c * c - s * s) - a * q[:, 0] * c - b * q[:, 1] * s
        t0 = t0 - f / np.where(abs(df) < 1e-30, 1e-30, df)
    return np.hypot(a * np.cos(t0) - q[:, 0], b * np.sin(t0) - q[:, 1])


def ellipse_residuals(q, x):
    cx, cy, a, b, phi = x
    c, s = math.cos(phi), math.sin(phi)
    local = (q - [cx, cy]) @ np.array([[c, -s], [s, c]])
    return ellipse_distance(local, (abs(a), abs(b)))


def fit_ellipse_2d(q):
    """Halir-Flusser direct ellipse fit, then Levenberg-Marquardt on the true distances: (cx, cy, a, b, phi) or None."""
    m, scale = q.mean(axis=0), np.abs(q - q.mean(axis=0)).max() or 1.0
    z = (q - m) / scale
    D1, D2 = np.c_[z[:, 0] ** 2, z[:, 0] * z[:, 1], z[:, 1] ** 2], np.c_[z, np.ones(len(z))]
    S1, S2, S3 = D1.T @ D1, D1.T @ D2, D2.T @ D2
    try:
        T = -np.linalg.solve(S3, S2.T)
        M = S1 + S2 @ T
        M = np.array([M[2] / 2, -M[1], M[0] / 2])
        w, v = np.linalg.eig(M)
    except np.linalg.LinAlgError:
        return None
    ok = [k for k in range(3) if abs(w[k].imag) < 1e-9 and 4 * v[0, k].real * v[2, k].real - v[1, k].real ** 2 > 0]
    if not ok:
        return None
    a1 = v[:, ok[0]].real
    A, B, C, D, E, F = *a1, *(T @ a1)
    cen = np.linalg.solve([[2 * A, B], [B, 2 * C]], [-D, -E])
    F2 = F + (D * cen[0] + E * cen[1]) / 2
    lam, vec = np.linalg.eigh([[A, B / 2], [B / 2, C]])
    if np.any(-F2 / lam <= 0):
        return None
    ax = np.sqrt(-F2 / lam)
    x = np.array([cen[0] * scale + m[0], cen[1] * scale + m[1], ax[0] * scale, ax[1] * scale, math.atan2(vec[1, 0], vec[0, 0])])
    lam_lm = 1e-3
    for _ in range(60):
        r0 = ellipse_residuals(q, x)
        J = np.zeros((len(q), 5))
        for k in range(5):
            dx = np.zeros(5)
            dx[k] = 1e-6 * (abs(x[k]) + 1e-3)
            J[:, k] = (ellipse_residuals(q, x + dx) - r0) / dx[k]
        step = np.linalg.solve(J.T @ J + lam_lm * np.diag(np.diag(J.T @ J) + 1e-12), -J.T @ r0)
        if (ellipse_residuals(q, x + step) ** 2).sum() < (r0 ** 2).sum():
            x, lam_lm = x + step, lam_lm / 3
            if np.abs(step).max() < 1e-10 * (1 + np.abs(x).max()):
                break
        else:
            lam_lm *= 5
            if lam_lm > 1e8:
                break
    return x


def fit_ellipse(P):
    c0, b = frame(P)
    q, h = (P - c0) @ b[:2].T, (P - c0) @ b[2]
    x = fit_ellipse_2d(q)
    if x is None or min(x[2], x[3]) <= 0:
        return None, None
    major, minor = max(abs(x[2]), abs(x[3])), min(abs(x[2]), abs(x[3]))
    cs, sn = math.cos(x[4]), math.sin(x[4])

    def sample(ordered, closed):
        d = ((ordered - c0) @ b[:2].T - x[:2]) @ np.array([[cs, -sn], [sn, cs]])
        t = unwrapped(np.arctan2(d[:, 1] / x[3], d[:, 0] / x[2]), closed)
        e = np.c_[x[2] * np.cos(t), x[3] * np.sin(t)] @ np.array([[cs, sn], [-sn, cs]]) + x[:2]
        return c0 + e[:, :1] * b[0] + e[:, 1:] * b[1]

    return np.hypot(ellipse_residuals(q, x), h), {"major": major, "minor": minor, "centre": c0 + x[0] * b[0] + x[1] * b[1], "axis": b[2], "sample": sample}


def basis(knots, t):
    """Cubic B-spline basis (len(t) x control points) by Cox-de Boor, clamped, t in [0, 1]."""
    n = len(knots) - DEGREE - 1
    t = np.clip(t, 0.0, 1.0 - 1e-12)
    N = np.zeros((len(t), len(knots) - 1))
    for i in range(len(knots) - 1):
        N[:, i] = (knots[i] <= t) & (t < knots[i + 1])
    for d in range(1, DEGREE + 1):
        M = np.zeros((len(t), len(knots) - 1 - d))
        for i in range(len(knots) - 1 - d):
            a, b = knots[i + d] - knots[i], knots[i + d + 1] - knots[i + 1]
            M[:, i] = (((t - knots[i]) / a) * N[:, i] if a > 0 else 0) + (((knots[i + d + 1] - t) / b) * N[:, i + 1] if b > 0 else 0)
        N = M
    return N[:, :n]


def spline_curve(P, controls):
    """Least-squares cubic B-spline with `controls` control points through the points in order (chord-length parameters, corrected 4 times
    by the foot points): (distance of each point to the curve, control points, knots). shortcut: uniform inner knots; upgrade if a chain
    needs fewer control points than this finds."""
    n = len(P)
    t = np.r_[0.0, np.cumsum(np.linalg.norm(np.diff(P, axis=0), axis=1))]
    t /= t[-1]
    knots = np.r_[np.zeros(DEGREE + 1), np.linspace(0, 1, controls - DEGREE + 1)[1:-1], np.ones(DEGREE + 1)]
    grid = np.linspace(0, 1, 2001)
    for _ in range(5):
        N = basis(knots, t)
        ctrl = np.linalg.lstsq(N, P, rcond=None)[0]
        curve = basis(knots, grid) @ ctrl
        near = np.argmin(((P[:, None, :] - curve[None]) ** 2).sum(axis=2), axis=1)
        lo, hi = grid[np.maximum(near - 1, 0)], grid[np.minimum(near + 1, len(grid) - 1)]
        for _ in range(4):  # zoom on the foot point
            s = lo[:, None] + (hi - lo)[:, None] * np.linspace(0, 1, 21)[None]
            pts = np.stack([basis(knots, s[:, k]) @ ctrl for k in range(21)], axis=1)
            k = np.argmin(((pts - P[:, None, :]) ** 2).sum(axis=2), axis=1)
            mid = s[np.arange(n), k]
            width = (hi - lo) / 10
            lo, hi = np.maximum(mid - width, 0), np.minimum(mid + width, 1)
        t = np.maximum.accumulate(mid)
        t[0], t[-1] = 0.0, 1.0
    d = np.linalg.norm(basis(knots, t) @ ctrl - P, axis=1)
    return d, basis(knots, grid) @ ctrl, knots


def fit_spline(P, limit):
    """The fewest control points (4 up to 2n/3: beyond that the unknowns, 3 per control point and one per point, outnumber the 3n numbers) whose residual is at
    most `limit`: (controls, residuals) of that, or of the best one if none is."""
    best = None
    for c in range(DEGREE + 1, max(DEGREE + 1, (2 * len(P)) // 3) + 1):
        if c >= len(P):
            break
        d, curve, _ = spline_curve(P, c)
        best = (c, d, curve)
        if d.max() <= limit:
            break
    return best


# ---- the true edge and its faces ----

def true_curve(row):
    """The CAD's edge: kind, and the numbers that go with it."""
    curve = BRepAdaptor_Curve(row["edge"])
    t = curve.GetType()
    out = {"kind": CURVES.get(t, "other"), "length": row["length"]}
    if t == GeomAbs_Circle:
        c = curve.Circle()
        out.update(radius=c.Radius(), centre=np.array(c.Location().Coord()), axis=np.array(c.Axis().Direction().Coord()))
    elif t == GeomAbs_Ellipse:
        e = curve.Ellipse()
        out.update(major=e.MajorRadius(), minor=e.MinorRadius(), centre=np.array(e.Location().Coord()), axis=np.array(e.Axis().Direction().Coord()))
    elif t in (GeomAbs_BSplineCurve, GeomAbs_BezierCurve):
        b = curve.BSpline() if t == GeomAbs_BSplineCurve else curve.Bezier()
        out.update(poles=b.NbPoles(), rational=bool(b.IsRational()), degree=b.Degree())
    return out


def conic_check(row):
    """For a B-spline edge of the CAD: is it a conic? The residual of the best circle and ellipse to 200 points along it (3D distance)."""
    curve = BRepAdaptor_Curve(row["edge"])
    a, b = curve.FirstParameter(), curve.LastParameter()
    P = np.array([curve.Value(a + (b - a) * k / 199).Coord() for k in range(200)])
    r1, _ = fit_circle(P)
    r2, ellipse = fit_ellipse(P)
    return {"circle_resid": float(r1.max()), "ellipse_resid": float(r2.max()) if r2 is not None else None,
            "ellipse_axes": [ellipse["major"], ellipse["minor"]] if ellipse else None, "planar": float(np.abs((P - frame(P)[0]) @ frame(P)[1][2]).max())}


def distance_to(edge, P):
    """Distance of each point of P (n x 3) to the curve under the edge: all of it, not the trimmed part (a chain of ours may run a hair past the end of the
    CAD's edge, where a corner of ours is, and what is asked is whether the points are on the curve)."""
    curve = BRep_Tool.Curve_s(edge, 0.0, 0.0)
    out = []
    for p in P:
        near = GeomAPI_ProjectPointOnCurve(gp_Pnt(*p), curve)
        d = [near.LowerDistance()] if near.NbPoints() else []
        if not curve.IsPeriodic():  # the projection finds only the feet inside the curve: the ends of it count too
            d += [gp_Pnt(*p).Distance(curve.Value(t)) for t in (curve.FirstParameter(), curve.LastParameter())]
        out.append(min(d) if d else float("nan"))
    return np.array(out)


def surface_info(step, i):
    """The kind of face i and, for the surfaces of revolution, their axis, radius and half angle."""
    s, kind = BRepAdaptor_Surface(step.faces[i], False), step.kind(i)
    out = {"kind": kind}
    if kind == "cylinder":
        c = s.Cylinder()
        out.update(radius=c.Radius(), axis=np.array(c.Axis().Direction().Coord()))
    elif kind == "cone":
        c = s.Cone()
        out.update(half_angle_deg=math.degrees(abs(c.SemiAngle())), axis=np.array(c.Axis().Direction().Coord()))
    return out


def families(ours, original, rows, ns, o):
    """{face j of the original at the edge: [faces of ours along the chain that lie on it]}: a face of ours is on the face of the original
    that holds a point well inside it (`Step.inside`); the facets of the curved face are the planar ones among them."""
    out = collections.defaultdict(set)
    for f in {f for n in ns for f in rows[n]["sides"]}:
        p = ours.inside(f)
        j = original.locate(p)[0] if p is not None else None
        if j in o["sides"]:
            out[j].add(f)
    return {j: sorted(fs) for j, fs in out.items()}


def edge_count(face):
    """Edges of a face: 3 for a loose triangle of the mesh (the exporter writes some cones and cylinders as zigzag strips of them)."""
    edges = fcl.ShapeMap()
    TopExp.MapShapes_s(face, TopAbs_EDGE, edges)
    return edges.Extent()


def corners(step, faces):
    """The distinct corners of the flat faces among `faces`."""
    ids = fcl.ShapeMap()
    for f in faces:
        if step.kind(f) == "plane":
            TopExp.MapShapes_s(step.faces[f], TopAbs_VERTEX, ids)
    return np.array([BRep_Tool.Pnt_s(TopoDS.Vertex(ids.FindKey(i))).Coord() for i in range(1, ids.Extent() + 1)])


def revolution_dev(P, centre, axis):
    """How far the corners P (n x 3) are from the best cone or cylinder about the axis through `centre`: the line rho = a + b h that fits the distance from the axis
    against the height along it. (max residual, half angle in degrees, 0 for a cylinder.)"""
    d = P - centre
    h = d @ axis
    rho = np.linalg.norm(d - np.outer(h, axis), axis=1)
    A = np.c_[np.ones_like(h), h]
    sol = np.linalg.lstsq(A, rho, rcond=None)[0]
    return float(np.abs(rho - A @ sol).max()), math.degrees(math.atan(sol[1]))


def extrusion_dev(P, direction):
    """How far the corners P are from an extrusion along `direction` of one ellipse: the corners taken along it to a plane, the residual of the best ellipse."""
    flat = P - np.outer((P - P.mean(axis=0)) @ direction, direction)
    r, _ = fit_ellipse(flat)
    return None if r is None else float(r.max())


def normals_test(step, faces, rows, ns):
    """For the planar faces of a family: the angle (degrees) that the normals make with the plane through the origin that fits them best (an
    EXTRUSION along d: all normals perpendicular to d, 0), the same for the best small circle on the unit sphere (a surface of REVOLUTION about
    an axis: the tips of the normals lie on a circle about it) with the axis and the sine of the half angle (0 for a cylinder), and the turn."""
    mids = {f: next(rows[n]["mid"] for n in ns if f in rows[n]["sides"]) for f in faces}
    N = np.array([step.normal(f, mids[f]) for f in faces if step.kind(f) == "plane"])
    if len(N) < 3:
        return {"facets": len(N)}
    d = np.linalg.svd(N)[2][2]
    c0, b = frame(N)
    off = (N - c0) @ b[2]
    turn = max(math.degrees(math.acos(max(-1.0, min(1.0, float(a @ c))))) for a in N for c in N)
    return {"facets": len(N), "triangles": sum(1 for f in faces if step.kind(f) == "plane" and edge_count(step.faces[f]) == 3), "extrusion_dev_deg": math.degrees(math.asin(min(1.0, np.abs(N @ d).max()))), "revolution_dev_deg": math.degrees(math.asin(min(1.0, np.abs(off).max()))),
            "revolution_axis": b[2], "revolution_sin": float(abs(c0 @ b[2])), "turn_deg": turn, "extrusion_dir": d}


def describe(ours, original, rows, orows, ch, vertices, U):
    ns, o = ch["pieces"], orows[ch["twin"]]
    order, closed, simple = path_of(rows, ns)
    ids = sorted({v for n in ns for v in rows[n]["ends"]})
    P, ordered = np.array([vertices[v] for v in ids]), np.array([vertices[v] for v in order])
    longest = max(ns, key=lambda n: rows[n]["length"])
    truth = true_curve(o)
    chords = [rows[n]["length"] for n in ns]
    # the limit of the program for the corners of an edge (`precision::boundary_limit`, without its lattice term): max(tolerance, min(3.3e-5 * size, 14 * tolerance)),
    # the tolerance being four units in the last place of an f32 at the largest coordinate (doc/design/tolerance-design.md); the file declares up to twice it
    tol = 4 * 1.1920929e-07 * max(np.abs(p).max() for p in vertices.values())
    row = {"boundary_limit": max(tol, min(3.3e-5 * ours.diagonal, 14 * tol)), "pieces": len(ns), "vertices": len(P), "closed": closed, "simple": simple, "chain_mm": sum(chords), "max_chord": max(chords), "median_chord": float(np.median(chords)),
           "mid": list(rows[longest]["mid"]), "diag": ours.diagonal, "U": U, "orig": truth, "ours_kinds": sorted(collections.Counter(rows[n]["kind"] for n in ns).items()),
           "ours_faces": sorted(ours.kind(f) for f in rows[longest]["sides"]), "orig_faces": [surface_info(original, f) for f in o["sides"]]}
    row["vertex_noise"] = distance_to(o["edge"], P)  # the vertices are on the true curve: how far are they really?
    fits = {"line": fit_line(P), "circle": fit_circle(P), "ellipse": fit_ellipse(P)}
    for name, (r, par) in fits.items():
        if r is None:
            continue
        row[name] = float(r.max())
        row[name + "_par"] = {k: v for k, v in par.items() if k != "sample"}
        if simple:  # how far the fitted curve itself is from the true edge, over the extent of the chain
            row[name + "_dev"] = float(distance_to(o["edge"], par["sample"](ordered, closed)).max())
    if simple and len(ordered) >= 5:
        Q = np.vstack([ordered, ordered[:1]]) if closed else ordered
        c, d, curve = fit_spline(Q, U)
        row["spline_controls"], row["spline"] = c, float(d.max())
        row["spline_dev"] = float(distance_to(o["edge"], curve[::20]).max())
    if truth["kind"] == "bspline":
        row["orig_conic"] = conic_check(o)
    row["verdict"] = verdict(row)
    row["families"] = []
    for j, fs in families(ours, original, rows, ns, o).items():
        test = normals_test(ours, fs, rows, ns)
        P = corners(ours, fs)
        if test["facets"] >= 3 and len(P) >= 5:
            test["extrusion_profile_dev"] = extrusion_dev(P, np.array(test["extrusion_dir"]))
            test["revolution_surface_dev"], test["revolution_half_angle_deg"] = revolution_dev(P, np.array(row["circle_par"]["centre"]), np.array(row["circle_par"]["axis"]))
        row["families"].append({"orig": surface_info(original, j), "ours": sorted(collections.Counter(ours.kind(f) for f in fs).items()), **test})
    return row


def verdict(row):
    """The simplest curve within the declared uncertainty `U` that has numbers left over (see the header): line, circle, ellipse, spline, none, unconstrained."""
    n, U = row["vertices"], row["U"]
    spare = {"circle": 2 * n - 6, "ellipse": 2 * n - 8, "spline": 2 * n - 3 * row.get("spline_controls", 0)}
    if row["line"] <= U:
        return "line"
    for name in ("circle", "ellipse", "spline"):
        if row.get(name) is not None and row[name] <= U:
            return name if spare[name] > 0 else "unconstrained"
    return "none"


def jsonable(x):
    if isinstance(x, dict):
        return {k: jsonable(v) for k, v in x.items()}
    if isinstance(x, (list, tuple)):
        return [jsonable(v) for v in x]
    if isinstance(x, np.ndarray):
        return jsonable(x.tolist())
    if isinstance(x, (np.floating, np.integer)):
        return x.item()
    return x


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("ours")
    ap.add_argument("original")
    ap.add_argument("--min-edge-mm", type=float, default=2.0)
    a = ap.parse_args(argv)
    ours, original = fcl.Step.read(a.ours), fcl.Step.read(a.original)
    rows, orows, found = chains_of(ours, original, a.min_edge_mm)
    vertices, U = vertex_points(ours), uncertainty(a.ours)
    part = os.path.basename(a.ours).replace("__ours.step", "")
    for ch in found:
        print(json.dumps(jsonable({"part": part, **describe(ours, original, rows, orows, ch, vertices, U)})), flush=True)


if __name__ == "__main__":
    main()
