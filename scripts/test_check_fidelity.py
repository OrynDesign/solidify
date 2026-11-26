#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of check_fidelity.py: with numpy, the nearest-triangle search against brute force, the sag of a mesh and the
helpers; with OpenCASCADE as well, the verdict on small solids made here (never a model of the corpus): a block with a
hole and a boss against its own tessellation passes, whatever its size, turn, place and the fineness of the mesh; a
face moved by a few tolerances, a surface that bulges between corners that lie on the mesh, a sphere in the place of a
torus and a torus whose tube is wider than its ring fail, each with the face to blame.

    venv/bin/python -m unittest discover -s scripts -p test_check_fidelity.py     (from the repository root)
"""
import math
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_fidelity as cf  # noqa: E402  (importable without numpy and OpenCASCADE)
from test_verify_step import cube_triangles, write_ascii_stl, write_binary_stl  # noqa: E402

if cf.np is not None:
    np = cf.np


@unittest.skipUnless(cf.np is not None, "needs numpy")
class Search(unittest.TestCase):
    def random_triangles(self, n, seed, big=0):
        rng = np.random.default_rng(seed)
        a = rng.uniform(0, 10, (n, 3))
        b = a + rng.uniform(-1, 1, (n, 3))
        c = a + rng.uniform(-1, 1, (n, 3))
        b[:big] = a[:big] + rng.uniform(-30, 30, (big, 3))  # a few huge triangles among the small ones
        return a, b, c

    def test_the_nearest_triangle_is_the_exact_one(self):
        for n, big in ((1, 0), (5, 0), (200, 0), (300, 8)):
            a, b, c = self.random_triangles(n, 7 + n, big)
            points = np.random.default_rng(n).uniform(-8, 22, (300, 3))
            distance, index = cf.Tree(a, b, c).nearest(points)
            for k in range(0, 300, 17):
                every = np.sqrt(cf.point_triangle_d2(np.repeat(points[k][None], n, 0), a, b, c))
                self.assertAlmostEqual(distance[k], every.min(), places=9)
                self.assertAlmostEqual(every[index[k]], every.min(), places=9)

    def test_with_a_limit_the_near_points_are_exact_and_the_far_ones_are_an_upper_bound_beyond_it(self):
        a, b, c = self.random_triangles(400, 5)
        points = np.random.default_rng(5).uniform(-30, 40, (600, 3))
        tree = cf.Tree(a, b, c)
        exact, _ = tree.nearest(points)
        for limit in (0.5, 2.0, 8.0):
            distance, index = tree.nearest(points, limit=limit)
            near = exact <= limit
            self.assertTrue(np.allclose(distance[near], exact[near], atol=1e-12))
            self.assertTrue((distance[~near] >= exact[~near] - 1e-12).all() and (distance[~near] > limit * (1 - 1e-9)).all())
            for k in range(0, 600, 60):  # the triangle it names is at the distance it gives, or nearer where that is only a bound
                one = np.sqrt(cf.point_triangle_d2(points[k][None], a[index[k]][None], b[index[k]][None], c[index[k]][None]))[0]
                if near[k]:
                    self.assertAlmostEqual(one, distance[k], places=9)
                else:
                    self.assertLessEqual(one, distance[k] + 1e-9)

    def sheets(self):
        """Two lattices of flat quads cut along one diagonal, one of them tilted: a vertex has six triangles round it and an edge two,
        so the triangles that a point on one is equally near to are many. Returns the corners of the triangles and the points."""
        n = 9
        grid = np.array([[i, j, 0.0] for i in range(n) for j in range(n)])
        tri = np.array([t for i in range(n - 1) for j in range(n - 1) for t in ((i * n + j, i * n + j + n, i * n + j + 1),
                                                                                  (i * n + j + 1, i * n + j + n, i * n + j + n + 1))])
        tilt = np.array([[1, 0, 0], [0, 0.8, -0.6], [0, 0.6, 0.8]])
        verts = np.concatenate([grid, grid @ tilt.T + np.array([0.3, 0.2, 1.5])])
        tris = np.concatenate([tri, tri + len(grid)])
        a, b, c = (verts[tris[:, k]] for k in range(3))
        edges = np.concatenate([(verts[tris[:, k]] + verts[tris[:, (k + 1) % 3]]) / 2 for k in range(3)])
        scatter = np.random.default_rng(11).uniform(-1, 9, (400, 3))
        return a, b, c, np.concatenate([verts, edges, (a + b + c) / 3, verts + [0, 0, 0.25], scatter, verts, edges])  # some twice

    def test_the_same_triangle_is_named_for_a_point_that_is_equally_near_to_several(self):
        import hashlib

        a, b, c, points = self.sheets()
        for limit, named, distances in ((None, "48e2d1f3c79fc35e1336f53cbcc280d2278bdb69", "e04204b30012db0899e468773e08709b14f160c0"),
                                        (0.4, "19de3bc1b934a895ba520790742b13add3d5abd5", "854c6756501a07dfc8708f834610f3b4fd0b9091")):
            distance, index = cf.Tree(a, b, c).nearest(points, limit=limit)
            # the hashes are those of the search as it was before it was made faster: the very triangle and the very bits of the distance
            self.assertEqual((hashlib.sha1(index.tobytes()).hexdigest(), hashlib.sha1(distance.tobytes()).hexdigest()), (named, distances))

    def test_a_point_that_is_asked_twice_is_searched_once(self):
        a, b, c, points = self.sheets()
        tree, asked = cf.Tree(a, b, c), []
        search = tree._nearest
        tree._nearest = lambda p, limit2: asked.append(len(p)) or search(p, limit2)
        distance, index = tree.nearest(points)
        self.assertEqual(sum(asked), len(np.unique(points, axis=0)))
        self.assertLess(sum(asked), len(points))
        again, same = tree.nearest(points[::-1])  # the order of the points makes no difference to what each is given
        self.assertTrue((again[::-1] == distance).all() and (same[::-1] == index).all())

    def test_the_pieces_that_cannot_be_as_near_as_the_bound_are_not_measured(self):
        a, b, c = self.random_triangles(300, 9)
        points = np.random.default_rng(2).uniform(0, 10, (40, 3))
        tree = cf.Tree(a, b, c)
        leaves = len(tree.starts)
        pi, leaf = np.repeat(np.arange(len(points)), leaves), np.tile(np.arange(leaves), len(points))
        at, tri, d2 = tree._leaves(points, pi, leaf)  # every piece for every point
        bound = np.full(len(points), np.inf)
        np.minimum.at(bound, at, d2)  # the squared distance of each point to the nearest of them
        kept_at, kept_tri, kept_d2 = tree._leaves(points, pi, leaf, bound)
        every = {(int(x), int(y)): d for x, y, d in zip(at, tri, d2)}
        self.assertLess(len(kept_at), len(at) // 2)  # most of the pieces are far from the point
        self.assertTrue(all(every[(int(x), int(y))] == d for x, y, d in zip(kept_at, kept_tri, kept_d2)))  # the same distances
        self.assertTrue(all((int(x), int(y)) in set(zip(kept_at.tolist(), kept_tri.tolist())) for (x, y), d in every.items() if d <= bound[x]))  # the nearest are kept

    def test_a_point_on_a_triangle_is_at_distance_nought_and_a_flat_triangle_is_its_edges(self):
        a = np.array([[0.0, 0, 0], [0, 0, 0]])
        b = np.array([[1.0, 0, 0], [1, 0, 0]])
        c = np.array([[0.0, 1, 0], [2, 0, 0]])  # the second is a line
        p = np.array([[0.25, 0.25, 0.0], [1.5, 1.0, 0.0]])
        d = np.sqrt(cf.point_triangle_d2(p, a, b, c))
        self.assertAlmostEqual(d[0], 0.0)
        self.assertAlmostEqual(d[1], 1.0)

    def test_cutting_the_big_triangles_loses_no_area_and_keeps_a_uniform_mesh_whole(self):
        a, b, c = self.random_triangles(60, 3, big=3)
        pa, pb, pc, parent = cf.subdivide(a, b, c)
        area = lambda x, y, z: np.linalg.norm(np.cross(y - x, z - x), axis=1) / 2
        self.assertTrue(np.allclose(np.bincount(parent, weights=area(pa, pb, pc), minlength=60), area(a, b, c)))
        self.assertLessEqual(len(pa), cf.PIECES * 60 + 60)
        self.assertGreater(len(pa), 60)
        x, y, z = np.array([[0.0, 0, 0]] * 4), np.array([[1.0, 0, 0]] * 4), np.array([[0.0, 1, 0]] * 4)
        self.assertEqual(len(cf.subdivide(x, y, z)[0]), 4)

    def test_a_triangle_of_no_size_does_not_break_the_cutting_or_the_search(self):
        import warnings

        a = np.array([[0.0, 0, 0], [0, 0, 0], [0, 0, 0], [10, 10, 10]])
        b = np.array([[0.0, 0, 0], [1, 0, 0], [5, 0, 0], [20, 10, 10]])  # the first has no size, the last is big
        c = np.array([[0.0, 0, 0], [0, 1, 0], [0, 5, 0], [10, 30, 10]])
        with warnings.catch_warnings():
            warnings.simplefilter("error")  # an overflow in the arithmetic would be a warning
            pieces = cf.subdivide(a, b, c)
            distance, _ = cf.Tree(a, b, c).nearest(np.array([[0.2, 0.2, 0.0], [10.0, 20.0, 10.0]]))
        self.assertTrue(np.isfinite(pieces[0]).all() and len(pieces[0]) < 10_000)
        self.assertAlmostEqual(distance[0], 0.0)
        self.assertAlmostEqual(distance[1], 0.0)

    def test_the_mesh_is_read_and_measured_as_verify_step_does(self):
        triangles = [tuple(tuple(float(x) for x in p) for p in t) for t in cube_triangles(2.0, 3.0, 4.0, at=(100.0, -50.0, 7.5))]
        with tempfile.TemporaryDirectory() as folder:
            for name, write in (("binary.stl", write_binary_stl), ("ascii.stl", write_ascii_stl)):
                path = os.path.join(folder, name)
                write(path, triangles)
                corners = cf.read_triangles(path)
                self.assertTrue(np.allclose(corners, np.array(triangles)), name)
                low, high, volume, area = cf.mesh_size(corners)
                want = cf.vs.stl_facts(cf.vs.read_binary_stl(path))
                self.assertTrue(np.allclose(low, want[0]) and np.allclose(high, want[1]), name)
                self.assertAlmostEqual(volume, want[2], places=9)
                self.assertAlmostEqual(area, want[3], places=9)
                self.assertAlmostEqual(volume, 24.0, places=9)

    def test_per_face_helpers(self):
        face = np.array([0, 0, 2, 2, 2])
        values = np.array([1.0, 3.0, 5.0, 4.0, 6.0])
        self.assertEqual(list(cf.per_face(face, values, 4, np.maximum)), [3.0, 0.0, 6.0, 0.0])
        self.assertEqual(list(cf.quantile_per_face(face, values, 4, 1.0)), [3.0, 0.0, 6.0, 0.0])
        self.assertEqual(list(cf.quantile_per_face(face, values, 4, 0.0)), [1.0, 0.0, 4.0, 0.0])

    def test_the_uncertainty_is_read_from_the_file(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "u.step")
            with open(path, "w") as f:
                f.write("DATA;\n#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.002544004279507295),#17,\n  'distance_accuracy_value','x');\n")
            self.assertEqual(cf.declared_uncertainty(path), 0.002544004279507295)
            with open(path, "w") as f:
                f.write("DATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\n")
            self.assertIsNone(cf.declared_uncertainty(path))


def prism(sides, radius=1.0, height=1.0):
    """The triangles of a prism of `sides` sides with a fan on each end: a circle chorded by a mesh."""
    ring = [(radius * math.cos(2 * math.pi * i / sides), radius * math.sin(2 * math.pi * i / sides)) for i in range(sides)]
    triangles = []
    for i in range(sides):
        p, q = ring[i], ring[(i + 1) % sides]
        triangles += [((p[0], p[1], 0), (q[0], q[1], 0), (q[0], q[1], height)), ((p[0], p[1], 0), (q[0], q[1], height), (p[0], p[1], height)),
                      ((0, 0, height), (p[0], p[1], height), (q[0], q[1], height)), ((0, 0, 0), (q[0], q[1], 0), (p[0], p[1], 0))]
    return np.array(triangles, dtype=float)


@unittest.skipUnless(cf.np is not None, "needs numpy")
class Sag(unittest.TestCase):
    def test_the_sag_of_a_chorded_circle_is_its_sagitta_up_to_a_margin_of_two(self):
        for sides in (12, 24, 60):
            t = prism(sides)
            facts = cf.mesh_facts(t[:, 0], t[:, 1], t[:, 2])
            sagitta = 1 - math.cos(math.pi / sides)
            index = np.arange(len(t))
            for part in (0, 1, 2, 3):  # the two halves of a wall facet and the two fans: the rim chains
                found = facts["sag"][index % 4 == part]
                self.assertGreaterEqual(found.min(), 0.95 * sagitta, (sides, part))
                self.assertLessEqual(found.max(), 2.3 * sagitta, (sides, part))

    def test_a_flat_box_has_no_sag_and_a_crease_adds_nothing(self):
        from test_verify_step import cube_triangles

        t = np.array(cube_triangles(2.0, 3.0, 4.0), dtype=float)
        facts = cf.mesh_facts(t[:, 0], t[:, 1], t[:, 2])
        self.assertEqual(float(facts["sag"].max()), 0.0)
        self.assertEqual(len(facts["corner"]), 8)
        self.assertEqual(len(facts["edge_a"]), 18)


# ---------------------------------------------------------------------------------------------------------------
# Solids made with OpenCASCADE, their mesh and their STEP file.
# ---------------------------------------------------------------------------------------------------------------
if cf.HAVE_OCC:
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakeSphere, BRepPrimAPI_MakeTorus
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.TopAbs import TopAbs_FACE, TopAbs_REVERSED
    from OCP.TopExp import TopExp_Explorer
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec

    def part():
        """A block 40 x 30 x 20 with a hole through it and a boss on top, and its top at z = 20."""
        block = BRepPrimAPI_MakeBox(gp_Pnt(-20, -15, 0), 40, 30, 20).Shape()
        hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(-8, 0, -1), gp_Dir(0, 0, 1)), 5, 30).Shape()
        boss = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(9, 0, 19), gp_Dir(0, 0, 1)), 6, 10).Shape()
        return BRepAlgoAPI_Fuse(BRepAlgoAPI_Cut(block, hole).Shape(), boss).Shape()

    def moved(shape, scale=1.0, turn=0.0, shift=(0.0, 0.0, 0.0)):
        """The shape scaled, turned by `turn` radians about an axis that is none of the axes, and moved."""
        t = gp_Trsf()
        t.SetScale(gp_Pnt(0, 0, 0), scale)
        if turn:
            r = gp_Trsf()
            r.SetRotation(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(1, 2, 3)).Axis(), turn)
            t = r.Multiplied(t)
        s = gp_Trsf()
        s.SetTranslation(gp_Vec(*shift))
        return BRepBuilderAPI_Transform(shape, s.Multiplied(t), True).Shape()

    def write_stl(shape, path, deflection=0.01, angle=0.1):
        """The mesh of a solid as an STL, the way an exporter makes it (a linear deflection and an angular one)."""
        BRepMesh_IncrementalMesh(shape, deflection, False, angle, False)
        triangles = []
        explorer = TopExp_Explorer(shape, TopAbs_FACE)
        while explorer.More():
            face = TopoDS.Face(explorer.Current())
            found = cf.triangulation_of(face)
            if found:
                node, _, tri = found
                for a, b, c in tri:  # a reversed face is written the other way round, so that every triangle looks outwards
                    triangles.append((node[a], node[c], node[b]) if face.Orientation() == TopAbs_REVERSED else (node[a], node[b], node[c]))
            explorer.Next()
        write_binary_stl(path, [tuple(tuple(float(x) for x in p) for p in t) for t in triangles])

    def write_step(shape, path):
        writer = STEPControl_Writer()
        writer.Transfer(shape, STEPControl_AsIs)
        writer.Write(path)


@unittest.skipUnless(cf.HAVE_OCC, "needs OpenCASCADE and numpy")
class Verdict(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(prefix="check-fidelity-test-")

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def judge(self, name, mesh_of, result_of=None, mesh=(0.01, 0.1), **options):
        """The verdict on `result_of` (the same solid when None) against the STL that an exporter would make of `mesh_of`
        (`mesh`: its linear deflection and its angular one); `options` go to `fidelity`."""
        stl, step = (os.path.join(self.folder.name, f"{name}.{e}") for e in ("stl", "step"))
        write_stl(mesh_of, stl, *mesh)
        write_step(mesh_of if result_of is None else result_of, step)
        return cf.fidelity(stl, step, **options)

    def test_a_part_against_its_own_mesh_passes_with_room_to_spare(self):
        res = self.judge("part", part())
        self.assertEqual(res["verdict"], "PASS", res["failed"])
        worst = max(max(f["ratio"], f["cover_ratio"]) for f in res["faces"])
        self.assertLess(worst, 0.6)  # the margin, in the units of what is allowed
        self.assertTrue(res["numbers"]["mesh_area_covered"] > 0.999)

    def test_the_same_part_scaled_turned_moved_and_meshed_finer_or_coarser_gives_the_same_verdict(self):
        base = max(max(f["ratio"], f["cover_ratio"]) for f in self.judge("base", part())["faces"])
        for name, kwargs, mesh in (
            ("tenth", dict(scale=0.1), (0.001, 0.1)),
            ("ten", dict(scale=10.0), (0.1, 0.1)),
            ("turned", dict(turn=0.7), (0.01, 0.1)),
            ("moved", dict(shift=(130.0, -250.0, 70.0)), (0.01, 0.1)),
            ("fine", {}, (0.002, 0.05)),
            ("coarse", {}, (0.05, 0.3)),
        ):
            res = self.judge(name, moved(part(), **kwargs), mesh=mesh)
            self.assertEqual(res["verdict"], "PASS", (name, res["failed"]))
            worst = max(max(f["ratio"], f["cover_ratio"]) for f in res["faces"])
            self.assertLess(worst, 0.8, name)
            self.assertLess(worst, 4 * base + 0.2, name)

    def test_a_face_moved_by_a_few_tolerances_is_found_and_named(self):
        shape = part()
        slab = BRepPrimAPI_MakeBox(gp_Pnt(-20, -15, 20), 40, 30, 0.03).Shape()  # the top of the block moves up by 0.03 mm
        res = self.judge("raised", shape, BRepAlgoAPI_Fuse(shape, slab).Shape())
        self.assertEqual(res["verdict"], "FAIL")
        self.assertIn("surface", res["failed"])
        self.assertIn("volume", res["failed"])
        blamed = [res["faces"][i - 1] for i in res["checks"]["surface"]["faces"]]
        self.assertTrue(blamed and all(f["kind"] == "plane" for f in blamed))
        self.assertGreater(max(f["ratio"] for f in blamed), 3.0)
        self.assertGreater(max(f["distance"]["max"] for f in blamed), 0.025)

    def test_a_surface_that_bulges_between_corners_on_the_mesh_is_found(self):
        flat = BRepPrimAPI_MakeBox(gp_Pnt(-20, -15, 0), 40, 30, 20).Shape()
        radius, height = 100.0, 0.2  # a cap 0.2 mm high on a chord of 12.6 mm: its edges lie in the top plane of the mesh
        drum = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(-20, 0, 20 + height - radius), gp_Dir(1, 0, 0)), radius, 40).Shape()
        cap = BRepAlgoAPI_Common(drum, BRepPrimAPI_MakeBox(gp_Pnt(-20, -15, 20), 40, 30, 1).Shape()).Shape()
        res = self.judge("bulge", flat, BRepAlgoAPI_Fuse(flat, cap).Shape())
        self.assertEqual(res["verdict"], "FAIL")
        self.assertIn("surface", res["failed"])
        blamed = [res["faces"][i - 1] for i in res["checks"]["surface"]["faces"]]
        self.assertIn("cylinder", [f["kind"] for f in blamed])
        self.assertGreater(max(f["ratio"] for f in blamed if f["kind"] == "cylinder"), 5.0)

    def test_a_sphere_in_the_place_of_a_torus_is_found(self):
        torus = BRepPrimAPI_MakeTorus(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), 12.0, 3.0).Shape()
        sphere = BRepPrimAPI_MakeSphere(gp_Pnt(0, 0, 0), 15.0).Shape()
        res = self.judge("sphere", torus, sphere, mesh=(0.05, 0.3), deflection=0.05)
        self.assertEqual(res["verdict"], "FAIL")
        for name in ("corners", "surface", "cover", "volume"):
            self.assertIn(name, res["failed"])
        self.assertEqual(res["checks"]["surface"]["faces"], [1])

    def test_a_torus_face_that_crosses_its_own_axis_or_has_no_area_is_found_and_a_thin_spindle_is_not(self):
        ring = BRepPrimAPI_MakeTorus(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), 12.0, 3.0).Shape()
        stl, step = (os.path.join(self.folder.name, f"ring.{e}") for e in ("stl", "step"))
        write_stl(ring, stl, 0.05, 0.3)
        write_step(ring, step)
        m = cf.measure(stl, step, deflection=0.05)
        self.assertEqual(m["kinds"], ["torus"])
        self.assertAlmostEqual(m["torus"][0][2], 9.0, places=2)  # the smallest radius at which a ring of 12 and a tube of 3 passes the axis: 12 - 3
        self.assertFalse(cf.judge(m)["flags"]["family"].any())
        m["torus"][0] = (2.0, 3.0, 2.0 - 3.0)  # a ring of 2 with a tube of 3 whose face goes through the axis...
        self.assertTrue(cf.judge(m)["flags"]["family"].all())
        m["torus"][0] = (1.4, 2.6, 1.35)  # ...but a face on the outer side of such a torus, which the corpus has, never touches it
        self.assertFalse(cf.judge(m)["flags"]["family"].any())
        m["face_area"][0] = -0.28  # the kernel's area of a face that is turned inside out or folded
        self.assertTrue(cf.judge(m)["flags"]["family"].all())

    def test_a_result_of_many_small_faces_is_not_coarsened_for_ever(self):
        # 360 faces of two triangles each, and a limit of 10: no deflection can take a face below its triangles
        import signal

        compound = cf.vs.compound_of([BRepPrimAPI_MakeBox(gp_Pnt(3 * i, 0, 0), 1, 1, 1).Shape() for i in range(60)])
        faces = [cf.TopoDS.Face(f) for f in (cf.vs.sub_shapes(compound, cf.TopAbs_FACE).FindKey(i) for i in range(1, 361))]
        if hasattr(signal, "SIGALRM"):
            signal.signal(signal.SIGALRM, lambda *_: self.fail("the tessellation goes on coarsening"))
            signal.alarm(60)
        try:
            t = cf.tessellate(compound, faces, 1e-3, 10)
        finally:
            if hasattr(signal, "SIGALRM"):
                signal.alarm(0)
        self.assertEqual(len(t["tri"]), 720)
        self.assertEqual(t["missing"], [])

    def test_the_command_line_says_what_it_found_and_exits_accordingly(self):
        import subprocess

        stl, step, out = (os.path.join(self.folder.name, n) for n in ("cli.stl", "cli.step", "cli.json"))
        write_stl(part(), stl)
        write_step(part(), step)
        run = lambda *extra: subprocess.run([sys.executable, os.path.join(HERE, "check_fidelity.py"), stl, step, *extra], stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True)
        done = run("--json", out)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertTrue(done.stdout.rstrip().endswith("PASS"))
        import json

        with open(out) as f:
            data = json.load(f)
        self.assertEqual((data["format"], data["verdict"]), ("solidify-fidelity", "PASS"))
        write_step(BRepPrimAPI_MakeBox(gp_Pnt(-20, -15, 0), 40, 30, 20.05).Shape(), step)
        failed = run()
        self.assertEqual(failed.returncode, 1)
        self.assertIn("FAILED", failed.stdout)


if __name__ == "__main__":
    unittest.main()
