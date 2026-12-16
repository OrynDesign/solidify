#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of verify_step.py: what can be tested without OpenCASCADE (the STL facts, the thresholds,
the comparison of directions with its numpy path against the plain double loop, the limits that make
a big file skip a comparison and say so), and, when OpenCASCADE is installed, one small solid judged
end to end.

    python -m unittest discover -s scripts        (from the repository root, Python 3.6 or later)
    python scripts/test_verify_step.py
"""
import contextlib
import io
import math
import os
import random
import re
import struct
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import verify_step as vs  # noqa: E402  (works without OpenCASCADE: the helpers do not need it)


def unit(v):
    length = math.sqrt(sum(x * x for x in v))
    return tuple(x / length for x in v)


def cube_triangles(x=1.0, y=1.0, z=1.0, inside_out=False, at=(0.0, 0.0, 0.0)):
    """The 12 triangles of a box with a corner at `at`, counter-clockwise seen from outside."""
    corners = [(at[0] + i * x, at[1] + j * y, at[2] + k * z) for k in (0, 1) for j in (0, 1) for i in (0, 1)]
    quads = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (1, 3, 7, 5), (3, 2, 6, 7), (2, 0, 4, 6)]
    triangles = []
    for a, b, c, d in quads:
        for t in ((a, b, c), (a, c, d)):
            p = [corners[i] for i in t]
            triangles.append(tuple(reversed(p)) if inside_out else tuple(p))
    return triangles


def write_binary_stl(path, triangles):
    with open(path, "wb") as f:
        f.write(b"test".ljust(80, b" "))
        f.write(struct.pack("<I", len(triangles)))
        for t in triangles:
            f.write(struct.pack("<3f", 0, 0, 0))
            for p in t:
                f.write(struct.pack("<3f", *p))
            f.write(struct.pack("<H", 0))


def write_ascii_stl(path, triangles):
    with open(path, "w") as f:
        f.write("solid test\n")
        for t in triangles:
            f.write("facet normal 0 0 0\n outer loop\n")
            for p in t:
                f.write("  vertex {} {} {}\n".format(*p))
            f.write(" endloop\nendfacet\n")
        f.write("endsolid test\n")


class StlFacts(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="verify-step-test-")

    def facts(self, writer, triangles):
        path = os.path.join(self.dir, "part.stl")
        writer(path, triangles)
        return vs.stl_facts(vs.read_binary_stl(path))

    def test_a_binary_box(self):
        lo, hi, volume, area = self.facts(write_binary_stl, cube_triangles(2.0, 3.0, 4.0))
        self.assertEqual((lo, hi), ([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]))
        self.assertAlmostEqual(volume, 24.0, places=12)
        self.assertAlmostEqual(area, 2 * (6 + 8 + 12), places=12)

    def test_an_ascii_box_is_the_same_box(self):
        binary = self.facts(write_binary_stl, cube_triangles(2.0, 3.0, 4.0))
        text = self.facts(write_ascii_stl, cube_triangles(2.0, 3.0, 4.0))
        self.assertEqual(binary, text)

    def test_a_box_turned_inside_out_has_a_negative_volume(self):
        _, _, volume, area = self.facts(write_binary_stl, cube_triangles(inside_out=True))
        self.assertAlmostEqual(volume, -1.0, places=12)
        self.assertAlmostEqual(area, 6.0, places=12)

    def test_far_from_the_origin_the_volume_is_still_exact(self):
        """The volume is taken about the centre of the box, so a part 1 km away loses no digits."""
        far = [tuple((x + 1e6, y - 2e6, z + 5e5) for x, y, z in t) for t in cube_triangles(10.0, 20.0, 30.0)]
        _, _, volume, _ = self.facts(write_binary_stl, far)
        self.assertAlmostEqual(volume, 6000.0, delta=1e-3)  # the f32 coordinates are 0.06 mm coarse there

    def test_a_file_that_is_no_stl_stops_the_run(self):
        path = os.path.join(self.dir, "bad.stl")
        with open(path, "w") as f:
            f.write("this is not an STL file\n")
        with self.assertRaises(SystemExit):
            vs.read_binary_stl(path)


class Thresholds(unittest.TestCase):
    """What a result must satisfy: pinned, so that a change of the script cannot loosen them unseen."""

    def test_the_spacing_of_f32_numbers(self):
        self.assertEqual(vs.f32_spacing(1.0), 2.0**-23)  # an f32's epsilon
        self.assertEqual(vs.f32_spacing(0.5), 2.0**-24)
        self.assertEqual(vs.f32_spacing(1.999), 2.0**-23)
        self.assertEqual(vs.f32_spacing(2.0), 2.0**-22)
        self.assertEqual(vs.f32_spacing(604.0), 2.0**-14)  # a part 574 to 604 mm from the origin
        self.assertEqual(vs.f32_spacing(1023.99), 2.0**-14)
        self.assertEqual(vs.f32_spacing(1024.0), 2.0**-13)
        self.assertEqual(vs.f32_spacing(-604.0), vs.f32_spacing(604.0))
        self.assertGreater(vs.f32_spacing(0.0), 0.0)

    def test_it_is_the_real_distance_to_the_next_f32(self):
        struct_pack, struct_unpack = struct.pack, struct.unpack
        for value in (0.3, 1.0, 25.4, 604.0, 1e4, 123456.7):
            bits = struct_unpack("<I", struct_pack("<f", value))[0]
            this = struct_unpack("<f", struct_pack("<I", bits))[0]
            nxt = struct_unpack("<f", struct_pack("<I", bits + 1))[0]
            self.assertEqual(vs.f32_spacing(this), nxt - this, value)

    def test_near_the_origin_the_box_tolerance_is_the_old_one(self):
        want = [0.0, 0.0, 0.0, 10.0, 20.0, 30.0]
        self.assertAlmostEqual(vs.box_tolerance(want), 1e-9 + 1.5e-7 * 30.0, places=15)  # 4.5e-6
        # the floor: 1.5e-7 of the largest coordinate is more than 2 units in the last place there
        self.assertGreater(1e-9 + 1.5e-7 * 30.0, 2 * vs.f32_spacing(30.0))

    def test_far_from_the_origin_it_follows_the_spacing_of_the_f32_numbers(self):
        far = [573.9, -248.1, 11.6, 603.9, -239.0, 23.4]  # a part far from the origin
        self.assertEqual(vs.box_tolerance(far), 2 * 2.0**-14)  # 1.2e-4 mm
        self.assertGreater(vs.box_tolerance(far), 9.24e-5)  # what it was off by: 1.5 units in the last place
        self.assertLess(9.1e-5, vs.box_tolerance(far))  # and what it was allowed: 1.5e-7 of 604
        just_over = [0.0, 0.0, 0.0, 513.0, 1.0, 1.0]  # the coarser binade starts at 512
        self.assertEqual(vs.box_tolerance(just_over), 2 * 2.0**-14)
        near_the_top = [0.0, 0.0, 0.0, 1000.0, 1.0, 1.0]  # still 2^-14, and 1.5e-7 of 1000 is more
        self.assertEqual(vs.box_tolerance(near_the_top), 1e-9 + 1.5e-7 * 1000.0)

    def test_the_box_tolerance_is_never_below_the_old_limit(self):
        for largest in (0.001, 0.5, 3.0, 30.0, 175.2, 300.0, 513.0, 604.0, 1000.0, 5000.0, 123456.0):
            want = [0.0, -largest / 2, 0.0, largest, 1.0, 1.0]
            self.assertGreaterEqual(vs.box_tolerance(want), 1e-9 + 1.5e-7 * largest, largest)

    def test_the_noise_is_that_of_the_units_of_the_file(self):
        """A part of 10 inches is 254 mm, and its numbers are f32 inches: 9.5e-7 in apart, 2.4e-5 mm."""
        want = [0.0, 0.0, 0.0, 254.0, 25.4, 25.4]
        inches = vs.box_tolerance(want, unit=25.4)
        self.assertAlmostEqual(inches, 2 * vs.f32_spacing(10.0) * 25.4, places=15)  # 4.8e-5 mm
        self.assertGreater(inches, 1e-9 + 1.5e-7 * 254.0)  # more than the floor
        self.assertEqual(vs.box_tolerance(want), 1e-9 + 1.5e-7 * 254.0)  # as millimetres the floor is more

    def test_curved_faces_add_the_sagitta_of_a_facet_of_a_tenth_of_a_radian(self):
        want = [-5.0, -5.0, 0.0, 5.0, 5.0, 10.0]
        self.assertAlmostEqual(vs.box_tolerance(want, 4.0) - vs.box_tolerance(want), 0.00125 * 4.0, places=15)
        far = [573.9, -248.1, 11.6, 603.9, -239.0, 23.4]
        self.assertAlmostEqual(vs.box_tolerance(far, 4.0) - vs.box_tolerance(far), 0.00125 * 4.0, places=15)

    def test_the_volume_and_area_limits(self):
        self.assertEqual(vs.size_limit(False), 1e-5)
        self.assertEqual(vs.size_limit(True), 1e-3)

    def test_the_help_says_what_the_limit_of_a_curved_model_means(self):
        """The 1e-3 is the chord error, and a failure of a model with many curved faces is to be looked at."""
        for text in (vs.__doc__, vs.size_limit.__doc__):
            self.assertIn("chord error", text.lower())
            self.assertIn("never ignored", text)
        self.assertIn("2 pi^2 / (3 N^2)", vs.size_limit.__doc__)

    def test_a_circle_of_eighty_segments_is_the_limit(self):
        """The formula in the help: the area of a regular N-gon against its circle."""
        for n, expected in ((80, 1e-3), (25, 1e-2)):
            polygon = n / (2 * math.pi) * math.sin(2 * math.pi / n)
            self.assertAlmostEqual(1 - polygon, expected, delta=0.06 * expected)
            self.assertAlmostEqual(2 * math.pi**2 / (3 * n * n), expected, delta=0.06 * expected)

    def test_the_relation_limit_and_the_aligned_requirements_stay_where_they_were(self):
        self.assertEqual(vs.RELATION_LIMIT, 1e-4)
        with open(os.path.join(HERE, "verify_step.py")) as f:
            source = f.read()
        self.assertIn("worst_relation < 1e-11", source)  # --aligned: the file has twelve decimals
        self.assertIn("worst_extrusion < 1e-6", source)  # free-form axes are left as fitted


class Departure(unittest.TestCase):
    def test_parallel_and_perpendicular_are_nought(self):
        self.assertEqual(vs.departure((1, 0, 0), (1, 0, 0)), 0.0)
        self.assertEqual(vs.departure((1, 0, 0), (-1, 0, 0)), 0.0)
        self.assertEqual(vs.departure((1, 0, 0), (0, 1, 0)), 0.0)

    def test_a_small_angle_is_seen_in_the_cross_product(self):
        eps = 1e-12
        b = (math.cos(eps), math.sin(eps), 0.0)
        self.assertAlmostEqual(vs.departure((1, 0, 0), b), eps, delta=1e-18)  # sqrt(1 - dot^2) would say 0 or 1e-8

    def test_forty_five_degrees_is_far_from_both(self):
        self.assertAlmostEqual(vs.departure((1, 0, 0), unit((1, 1, 0))), math.sqrt(0.5), places=12)


def brute_force(first, second=None):
    """The double loop that the checks were written with, written out again."""
    worst = 0.0
    for i, a in enumerate(first):
        for b in first[i + 1 :] if second is None else second:
            if b is a:
                continue
            dot = abs(sum(x * y for x, y in zip(a, b)))
            cross = math.sqrt(
                (a[1] * b[2] - a[2] * b[1]) ** 2 + (a[2] * b[0] - a[0] * b[2]) ** 2 + (a[0] * b[1] - a[1] * b[0]) ** 2
            )
            off = min(cross, dot)
            if off < 1e-4:
                worst = max(worst, off)
    return worst


def mixed_directions(n, seed):
    """Directions that are meant to be on the axes (with noise from 1e-12 to 1e-4), at 45 degrees about
    them, and plain random ones, with a few equal ones that are different objects."""
    rng = random.Random(seed)
    axes = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)]
    out = []
    for _ in range(n):
        kind = rng.random()
        if kind < 0.35:
            a = rng.choice(axes)
            v = [a[i] + rng.uniform(-1, 1) * 10 ** rng.uniform(-12, -4) for i in range(3)]
        elif kind < 0.5:
            v = [rng.choice((-1.0, 1.0)), rng.choice((-1.0, 1.0)), 0.0]
            v = [v[i] + rng.uniform(-1, 1) * 10 ** rng.uniform(-12, -4) for i in range(3)]
        else:
            v = [rng.gauss(0, 1) for _ in range(3)]
        out.append(unit(v))
    out += [tuple(d) for d in out[:5]]  # equal values, other objects
    return out


HAVE_NUMPY = vs.numpy_module() is not None


class WorstDeparture(unittest.TestCase):
    def setUp(self):
        self.saved = (vs.PLAIN_PAIRS, vs.MAX_PAIRS, vs.MAX_PAIRS_WITHOUT_NUMPY, vs.MAX_CLOSE_PAIRS, vs._numpy)

    def tearDown(self):
        vs.PLAIN_PAIRS, vs.MAX_PAIRS, vs.MAX_PAIRS_WITHOUT_NUMPY, vs.MAX_CLOSE_PAIRS, vs._numpy = self.saved

    def test_aligned_directions_have_no_departure(self):
        axes = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0), unit((1, 1, 0)), unit((1, -1, 0))]
        self.assertEqual(vs.worst_departure(axes), 0.0)

    def test_a_pair_that_is_a_little_off_is_found(self):
        eps = 3e-6
        pair = [(1.0, 0.0, 0.0), (math.cos(eps), math.sin(eps), 0.0)]
        self.assertAlmostEqual(vs.worst_departure(pair), eps, delta=1e-15)
        perpendicular = [(1.0, 0.0, 0.0), (-math.sin(eps), math.cos(eps), 0.0)]
        self.assertAlmostEqual(vs.worst_departure(perpendicular), eps, delta=1e-15)

    def test_pairs_that_are_not_meant_to_be_anything_are_not_counted(self):
        eps = 2e-4  # farther than 1e-4 from parallel and from perpendicular
        pair = [(1.0, 0.0, 0.0), (math.cos(eps), math.sin(eps), 0.0)]
        self.assertEqual(vs.worst_departure(pair), 0.0)

    def test_with_a_second_set_the_direction_itself_is_left_out_but_an_equal_one_is_not(self):
        a = (1.0, 0.0, 0.0)
        b = (math.cos(1e-6), math.sin(1e-6), 0.0)
        self.assertAlmostEqual(vs.worst_departure([a], [a, b]), 1e-6, delta=1e-15)
        self.assertEqual(vs.worst_departure([a], [a]), 0.0)

    @unittest.skipUnless(HAVE_NUMPY, "numpy is not installed")
    def test_the_numpy_path_gives_exactly_what_the_double_loop_gives(self):
        for seed in (1, 2, 3):
            directions = mixed_directions(260, seed)
            expected = brute_force(directions)
            self.assertGreater(expected, 0.0)  # the sets do have pairs that are nearly aligned
            vs.PLAIN_PAIRS = 10**12
            self.assertEqual(vs.worst_departure(directions), expected)
            vs.PLAIN_PAIRS = 0
            self.assertEqual(vs.worst_departure(directions), expected)
            vs.BLOCK, saved = 700, vs.BLOCK  # several blocks, a ragged last one
            try:
                self.assertEqual(vs.worst_departure(directions), expected)
            finally:
                vs.BLOCK = saved

    @unittest.skipUnless(HAVE_NUMPY, "numpy is not installed")
    def test_the_numpy_path_with_a_second_set(self):
        directions = mixed_directions(200, 7)
        axes = mixed_directions(12, 8)
        vs.PLAIN_PAIRS = 0
        self.assertEqual(vs.worst_departure(axes, directions + axes), brute_force(axes, directions + axes))

    @unittest.skipUnless(HAVE_NUMPY, "numpy is not installed")
    def test_a_pair_a_hair_inside_the_limit_is_not_lost_to_rounding(self):
        eps = 1e-4 * (1 - 1e-9)
        pair = [(1.0, 0.0, 0.0), (math.cos(eps), math.sin(eps), 0.0)]
        vs.PLAIN_PAIRS = 0
        found = vs.worst_departure(pair)
        self.assertEqual(found, vs.departure(*pair))
        self.assertGreater(found, 9.9e-5)
        self.assertLess(found, vs.RELATION_LIMIT)

    def test_too_many_pairs_raise_with_the_numbers(self):
        vs.PLAIN_PAIRS = 0
        vs.MAX_PAIRS = vs.MAX_PAIRS_WITHOUT_NUMPY = 10
        with self.assertRaises(vs.TooBig) as raised:
            vs.worst_departure(mixed_directions(10, 1))
        self.assertIn("pairs of directions", str(raised.exception))
        self.assertIn("at most 10", str(raised.exception))

    @unittest.skipUnless(HAVE_NUMPY, "numpy is not installed")
    def test_a_set_in_which_every_pair_is_close_is_skipped_rather_than_taking_hours(self):
        vs.PLAIN_PAIRS = 0
        vs.MAX_CLOSE_PAIRS = 100
        rng = random.Random(5)
        near_one_axis = [unit((1.0, rng.uniform(-1, 1) * 1e-6, rng.uniform(-1, 1) * 1e-6)) for _ in range(60)]
        with self.assertRaises(vs.TooBig) as raised:
            vs.worst_departure(near_one_axis)  # 1,770 pairs, all of them within 1e-4 of parallel
        self.assertIn("close to parallel or perpendicular", str(raised.exception))

    def test_without_numpy_a_big_comparison_is_skipped_too(self):
        vs.PLAIN_PAIRS = 0
        vs._numpy = None  # as if it were not installed
        vs.MAX_PAIRS_WITHOUT_NUMPY = 10
        with self.assertRaises(vs.TooBig) as raised:
            vs.worst_departure(mixed_directions(10, 1))
        self.assertIn("numpy is not installed", str(raised.exception))

    def test_without_numpy_a_small_comparison_is_still_made(self):
        vs.PLAIN_PAIRS = 0
        vs._numpy = None  # as if it were not installed
        directions = mixed_directions(60, 4)
        self.assertEqual(vs.worst_departure(directions), brute_force(directions))

    def test_the_limits_allow_what_the_checks_need(self):
        # 5e8 pairs: about 31,000 distinct directions; the parts of make_parts.py have a few hundred.
        self.assertGreaterEqual(vs.MAX_PAIRS, 30_000 * 29_999 // 2)
        self.assertGreater(vs.PLAIN_PAIRS, 400 * 399 // 2)


class Reporting(unittest.TestCase):
    def test_the_clock_is_silent_unless_asked(self):
        quiet, loud = io.StringIO(), io.StringIO()
        with contextlib.redirect_stderr(quiet):
            vs.Clock(False).lap("a stage")
        with contextlib.redirect_stderr(loud):
            vs.Clock(True).lap("a stage")
        self.assertEqual(quiet.getvalue(), "")
        self.assertIn("[time] a stage:", loud.getvalue())

    @unittest.skipUnless(sys.platform.startswith("linux"), "the peak memory is read from the kernel's counters")
    def test_the_peak_memory_is_a_number_of_megabytes(self):
        peak = vs.peak_memory_mb()
        self.assertTrue(10 < peak < 1e6, peak)


def box_step(x, y, z, at=(0.0, 0.0, 0.0)):
    """The text of a STEP file with one solid: a box with a corner at `at`, six planes, twelve
    straight edges shared by two faces, written like Solidify writes a part (AP214, advanced faces)."""
    corners = [(at[0] + i * x, at[1] + j * y, at[2] + k * z) for k in (0, 1) for j in (0, 1) for i in (0, 1)]  # i + 2 j + 4 k
    lines = []
    nid = [20]

    def new(text):
        nid[0] += 1
        lines.append("#{}={}".format(nid[0], text.replace("#?", "#{}".format(nid[0]))))
        return nid[0]

    def real(v):
        return repr(float(v))

    point = [new("CARTESIAN_POINT('',({},{},{}));".format(*(real(c) for c in p))) for p in corners]
    vertex = [new("VERTEX_POINT('',#{});".format(pid)) for pid in point]
    edge = {}
    for a in range(8):
        for bit in (1, 2, 4):
            b = a | bit
            if b != a and not a & bit:
                delta = [corners[b][i] - corners[a][i] for i in range(3)]
                length = math.sqrt(sum(d * d for d in delta))
                first = nid[0] + 1
                direction = nid[0] + 4
                edge[(a, b)] = new("EDGE_CURVE('',#{},#{},#{},.T.);".format(vertex[a], vertex[b], first + 1))
                new("LINE('',#{},#{});".format(point[a], first + 2))
                new("VECTOR('',#{},1.);".format(direction))
                new("DIRECTION('',({},{},{}));".format(*(real(d / length) for d in delta)))
    faces = []
    for axis in range(3):
        for side in (0, 1):
            others = [i for i in range(3) if i != axis]
            normal = [0.0, 0.0, 0.0]
            normal[axis] = 1.0 if side else -1.0
            # the four corners of the face, counter-clockwise seen from outside
            members = [v for v in range(8) if (v >> axis) & 1 == side]
            centre = [sum(corners[v][i] for v in members) / 4 for i in range(3)]
            u = [0.0, 0.0, 0.0]
            u[others[0]] = 1.0
            w = [normal[1] * u[2] - normal[2] * u[1], normal[2] * u[0] - normal[0] * u[2], normal[0] * u[1] - normal[1] * u[0]]

            def angle(v):
                d = [corners[v][i] - centre[i] for i in range(3)]
                return math.atan2(sum(d[i] * w[i] for i in range(3)), sum(d[i] * u[i] for i in range(3)))

            ring = sorted(members, key=angle)
            first = nid[0] + 1
            face_id = first
            bound, loop = first + 1, first + 2
            oriented = []
            n_edges = len(ring)
            plane = loop + n_edges + 1
            lines.append(
                "#{}=ADVANCED_FACE('',(#{}),#{},.T.);".format(face_id, bound, plane)
            )
            lines.append("#{}=FACE_OUTER_BOUND('',#{},.T.);".format(bound, loop))
            lines.append(
                "#{}=EDGE_LOOP('',({}));".format(loop, ",".join("#{}".format(loop + 1 + k) for k in range(n_edges)))
            )
            for k in range(n_edges):
                a, b = ring[k], ring[(k + 1) % n_edges]
                key = (min(a, b), max(a, b))
                oriented.append("#{}=ORIENTED_EDGE('',*,*,#{},{});".format(loop + 1 + k, edge[key], ".T." if a < b else ".F."))
            lines.extend(oriented)
            lines.append("#{}=PLANE('',#{});".format(plane, plane + 1))
            lines.append("#{}=AXIS2_PLACEMENT_3D('',#{},#{},#{});".format(plane + 1, point[ring[0]], plane + 2, plane + 3))
            lines.append("#{}=DIRECTION('',({},{},{}));".format(plane + 2, *(real(c) for c in normal)))
            lines.append("#{}=DIRECTION('',({},{},{}));".format(plane + 3, *(real(c) for c in u)))
            nid[0] = plane + 3
            faces.append(face_id)
    shell = new("CLOSED_SHELL('',({}));".format(",".join("#{}".format(f) for f in faces)))
    solid = new("MANIFOLD_SOLID_BREP('box',#{});".format(shell))
    head = (
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('test box'),'2;1');\n"
        "FILE_NAME('box.step','2026-01-01T00:00:00',('test'),(''),'test','test','');\n"
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n"
        "#1=APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);\n"
        "#2=APPLICATION_CONTEXT('core data for automotive mechanical design processes');\n"
        "#3=SHAPE_DEFINITION_REPRESENTATION(#4,#10);\n#4=PRODUCT_DEFINITION_SHAPE('','',#5);\n"
        "#5=PRODUCT_DEFINITION('design','',#6,#9);\n#6=PRODUCT_DEFINITION_FORMATION('','',#7);\n"
        "#7=PRODUCT('box','box','',(#8));\n#8=PRODUCT_CONTEXT('',#2,'mechanical');\n"
        "#9=PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');\n"
        "#10=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#@SOLID@),#16);\n"
        "#11=AXIS2_PLACEMENT_3D('',#12,#13,#14);\n#12=CARTESIAN_POINT('',(0.,0.,0.));\n"
        "#13=DIRECTION('',(0.,0.,1.));\n#14=DIRECTION('',(1.,0.,0.));\n"
        "#15=PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#7));\n"
        "#16=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#20))\n"
        "  GLOBAL_UNIT_ASSIGNED_CONTEXT((#17,#18,#19)) REPRESENTATION_CONTEXT('Context #1','3D Context'));\n"
        "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));\n"
        "#18=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));\n"
        "#19=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());\n"
        "#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-7),#17,'distance_accuracy_value','confusion accuracy');\n"
    ).replace("@SOLID@", str(solid))
    return head + "\n".join(lines) + "\nENDSEC;\nEND-ISO-10303-21;\n"


def box_with_a_flat_spline_top(x, y, z):
    """The STEP file of the box with the plane of its top face (the last face) replaced by a flat bicubic
    patch over it: the same solid, the top a face on a B-spline surface."""
    text = box_step(x, y, z)
    last = max(int(n) for n in re.findall(r"^#(\d+)=", text, flags=re.M))
    plane = list(re.finditer(r"^#(\d+)=PLANE\('',#\d+\);$", text, flags=re.M))[-1]
    points, rows = [], []
    for i in range(4):
        row = []
        for j in range(4):
            last += 1
            points.append("#%d=CARTESIAN_POINT('',(%r,%r,%r));" % (last, x * i / 3.0, y * j / 3.0, z))
            row.append("#%d" % last)
        rows.append("(" + ",".join(row) + ")")
    spline = (
        "#%s=B_SPLINE_SURFACE_WITH_KNOTS('',3,3,(%s),.UNSPECIFIED.,.F.,.F.,.F.,(4,4),(4,4),(0.,1.),(0.,1.),"
        ".UNSPECIFIED.);" % (plane.group(1), ",".join(rows))
    )
    text = text[: plane.start()] + spline + text[plane.end():]
    return text.replace("ENDSEC;\nEND-ISO-10303-21;", "\n".join(points) + "\nENDSEC;\nEND-ISO-10303-21;")


@unittest.skipUnless(vs.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp)")
class OneSolidEndToEnd(unittest.TestCase):
    """A box, judged by the script itself: the counts, the verdicts, the lines the callers read."""

    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.mkdtemp(prefix="verify-step-test-")
        cls.stl = os.path.join(cls.dir, "box.stl")
        cls.step = os.path.join(cls.dir, "box.step")
        write_binary_stl(cls.stl, cube_triangles(10.0, 20.0, 30.0))
        with open(cls.step, "w") as f:
            f.write(box_step(10.0, 20.0, 30.0))

    def run_script(self, *flags, step=None, stl=None):
        process = subprocess.run(
            [sys.executable, os.path.join(HERE, "verify_step.py"), stl or self.stl, step or self.step] + list(flags),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            universal_newlines=True,
        )
        return process.returncode, process.stdout, process.stderr

    def test_a_good_box_passes_with_the_lines_the_callers_read(self):
        status, out, _ = self.run_script("--faces", "6", "--aligned", "--voids", "0")
        self.assertEqual(status, 0, out)
        lines = out.splitlines()
        self.assertTrue(lines[0].endswith(": 1 solid(s), 6 faces, 12 edges, 8 vertices"), lines[0])
        self.assertEqual(lines[-1], "PASS")
        for label in ("solids", "faces", "voids", "valid shape", "surfaces", "aligned", "bounding box", "volume", "area"):
            self.assertTrue(any(l.startswith("  [ok] " + label + ":") for l in lines), (label, out))
        self.assertIn("  [ok] surfaces: 6 planes, no curved faces, 0 other", lines)
        self.assertIn("  edges: 12 lines, 0 polylines, 0 circles, 0 B-splines, 0 other", lines)
        self.assertIn("  faces with a hole: 0; with a hole or more than four edges: 0", lines)
        self.assertIn("  directions: 6; worst departure from parallel or perpendicular 0.00e+00", lines)
        self.assertFalse(any("[FAIL]" in l or "skipped" in l for l in lines))

    def test_a_face_on_a_bspline_surface_is_a_kind_of_its_own(self):
        step = os.path.join(self.dir, "box-spline-top.step")
        with open(step, "w") as f:
            f.write(box_with_a_flat_spline_top(10.0, 20.0, 30.0))
        status, out, _ = self.run_script("--faces", "6", "--bsplines", "1", step=step)
        self.assertEqual(status, 0, out)
        lines = out.splitlines()
        self.assertIn("  [ok] surfaces: 5 planes, 1 bsplines, 0 other", lines)
        self.assertIn("  [ok] bsplines: 1 (expected 1)", lines)
        self.assertIn("    B-spline surface of 4 by 4 control points, degrees 3 and 3", lines)
        self.assertEqual(lines[-1], "PASS")
        status, out, _ = self.run_script("--bsplines", "2", step=step)
        self.assertEqual(status, 1)
        self.assertIn("  [FAIL] bsplines: 1 (expected 2)", out)

    def test_a_wrong_count_fails_and_says_so(self):
        status, out, _ = self.run_script("--faces", "7", "--solids", "2")
        self.assertEqual(status, 1)
        self.assertIn("  [FAIL] faces: 6 (expected 7)", out)
        self.assertIn("  [FAIL] solids: 1 (expected 2)", out)
        self.assertEqual(out.splitlines()[-1], "FAILED: solids, faces")

    def test_a_stl_of_another_size_fails_the_box_the_volume_and_the_area(self):
        other = os.path.join(self.dir, "other.stl")
        write_binary_stl(other, cube_triangles(10.0, 20.0, 31.0))
        status, out, _ = self.run_script(stl=other)
        self.assertEqual(status, 1)
        for label in ("bounding box", "volume", "area"):
            self.assertIn("  [FAIL] " + label + ":", out)

    def test_the_units_scale_the_stl(self):
        status, out, _ = self.run_script("--unit", "cm", stl=self.stl)
        self.assertEqual(status, 1)  # the STL is 10 mm here, 100 mm read as centimetres: a different size
        status, out, _ = self.run_script("--unit", "mm")
        self.assertEqual(status, 0, out)

    def test_a_file_that_is_no_step_stops_the_run(self):
        bad = os.path.join(self.dir, "bad.step")
        with open(bad, "w") as f:
            f.write("not a step file\n")
        status, out, err = self.run_script(step=bad)
        self.assertNotEqual(status, 0)
        self.assertIn("FAIL", out + err)

    def test_a_part_far_from_the_origin_is_judged_by_the_f32_spacing_there(self):
        """A part far from the origin in miniature: 700 mm from the origin the numbers of the STL are 6.1e-5 apart, so a
        face that the file puts 1.8 of those (1.1e-4 mm) from where the STL has it is within the noise
        (the limit was 1.5e-7 of 700 mm, 1.05e-4) and one that is 2.3 of them (1.4e-4 mm) away is not."""
        stl = os.path.join(self.dir, "far.stl")
        write_binary_stl(stl, cube_triangles(100.0, 20.0, 30.0, at=(600.0, 0.0, 0.0)))
        for delta, status_wanted, verdict in ((1.1e-4, 0, "[ok]"), (1.4e-4, 1, "[FAIL]")):
            step = os.path.join(self.dir, "far-{:g}.step".format(delta))
            with open(step, "w") as f:
                f.write(box_step(100.0 + delta, 20.0, 30.0, at=(600.0, 0.0, 0.0)))
            status, out, _ = self.run_script(step=step, stl=stl)
            self.assertEqual(status, status_wanted, out)
            line = [l for l in out.splitlines() if "bounding box" in l][0]
            self.assertTrue(line.startswith("  " + verdict + " bounding box:"), line)
            self.assertIn("(allowed 1.2e-04)", line)
            self.assertIn("worst difference {:.2e} mm".format(delta), line)

    def test_a_comparison_that_is_too_big_is_skipped_and_says_so(self):
        """In this process, with the limits lowered, as a big file would meet them."""
        saved = (vs.PLAIN_PAIRS, vs.MAX_PAIRS, vs.MAX_PAIRS_WITHOUT_NUMPY)
        vs.PLAIN_PAIRS, vs.MAX_PAIRS, vs.MAX_PAIRS_WITHOUT_NUMPY = 0, 3, 3  # the box has 6 directions: 15 pairs
        argv, out = sys.argv, io.StringIO()
        sys.argv = ["verify_step.py", self.stl, self.step, "--aligned"]
        try:
            with contextlib.redirect_stdout(out), self.assertRaises(SystemExit) as raised:
                vs.main()
        finally:
            sys.argv = argv
            vs.PLAIN_PAIRS, vs.MAX_PAIRS, vs.MAX_PAIRS_WITHOUT_NUMPY = saved
        lines = out.getvalue().splitlines()
        self.assertEqual(raised.exception.code, 0)  # skipped is not failed...
        self.assertIn(
            "  directions: 6; worst departure from parallel or perpendicular: skipped (too big: 15 pairs of directions; at most 3)",
            lines,
        )
        self.assertIn("  [skipped] aligned: skipped (too big: 15 pairs of directions; at most 3)", lines)
        self.assertFalse(any(l.startswith("  [ok] aligned") for l in lines))  # ...and is not passed either
        self.assertIn("  skipped (too big): aligned", lines)
        self.assertEqual(lines[-1], "PASS")

    def test_timing_goes_to_stderr_only(self):
        status, out, err = self.run_script("--timing")
        self.assertEqual(status, 0)
        self.assertIn("[time] BRepCheck_Analyzer:", err)
        self.assertNotIn("[time]", out)


@unittest.skipUnless(vs.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp)")
class BoxOfBSplineFaces(unittest.TestCase):
    """`shape_box`: the faces on B-spline surfaces are measured from a tessellation, not from the UV rectangle of
    their surface (OpenCASCADE's exact box of such a face, in `solidify convert --nurbs` files, sticks out of the face)."""

    @staticmethod
    def narrow_oblique_face():
        """A face on a bicubic surface with a bump (z up to 4 mm), bounded in UV by a narrow parallelogram that runs
        along the diagonal, and the box of 40,000 points of that parallelogram (the truth, to the noise of sampling)."""
        from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
        from OCP.BRepLib import BRepLib
        from OCP.Geom2d import Geom2d_Line, Geom2d_TrimmedCurve
        from OCP.GeomAPI import GeomAPI_PointsToBSplineSurface
        from OCP.gp import gp_Dir2d, gp_Pnt, gp_Pnt2d

        try:
            from OCP.collections import Array2_gp_Pnt as Grid
        except ImportError:  # OpenCASCADE 7
            from OCP.TColgp import TColgp_Array2OfPnt as Grid
        grid = Grid(1, 9, 1, 9)
        for i in range(9):
            for j in range(9):
                x, y = 10.0 * i / 8, 10.0 * j / 8
                grid.SetValue(i + 1, j + 1, gp_Pnt(x, y, 4.0 * math.sin(x / 2.0) * math.cos(y / 2.5)))
        surface = GeomAPI_PointsToBSplineSurface(grid, 3, 3).Surface()
        corners = [(0.15, 0.1), (0.25, 0.1), (0.95, 0.85), (0.85, 0.85)]
        wire = BRepBuilderAPI_MakeWire()
        for k in range(4):
            (ua, va), (ub, vb) = corners[k], corners[(k + 1) % 4]
            line = Geom2d_Line(gp_Pnt2d(ua, va), gp_Dir2d(ub - ua, vb - va))
            wire.Add(BRepBuilderAPI_MakeEdge(Geom2d_TrimmedCurve(line, 0.0, math.hypot(ub - ua, vb - va)), surface).Edge())
        face = BRepBuilderAPI_MakeFace(surface, wire.Wire(), True).Face()
        BRepLib.BuildCurves3d_s(face)
        points = []
        for s in range(201):
            ua, va = (corners[0][0] + (corners[3][0] - corners[0][0]) * s / 200.0, corners[0][1] + (corners[3][1] - corners[0][1]) * s / 200.0)
            ub, vb = (corners[1][0] + (corners[2][0] - corners[1][0]) * s / 200.0, corners[1][1] + (corners[2][1] - corners[1][1]) * s / 200.0)
            for t in range(200):
                p = surface.Value(ua + (ub - ua) * t / 199.0, va + (vb - va) * t / 199.0)
                points.append((p.X(), p.Y(), p.Z()))
        return face, [min(p[i] for p in points) for i in range(3)] + [max(p[i] for p in points) for i in range(3)]

    def test_a_narrow_oblique_face_is_boxed_to_its_tessellation_and_leaves_none_behind(self):
        from OCP.BRep import BRep_Tool
        from OCP.TopLoc import TopLoc_Location

        face, truth = self.narrow_oblique_face()
        box = vs.shape_box(face, [face], [face])
        for got, want in zip(box, truth):
            self.assertLessEqual(abs(got - want), vs.BSPLINE_BOX_DEFLECTION, (box, truth))
        self.assertIsNone(BRep_Tool.Triangulation_s(face, TopLoc_Location()))  # the volume must not meet it

    def test_a_face_that_cannot_be_tessellated_keeps_the_exact_box(self):
        from OCP.BRep import BRep_Builder
        from OCP.BRepBuilderAPI import BRepBuilderAPI_MakePolygon
        from OCP.gp import gp_Pnt
        from OCP.TopoDS import TopoDS_Face

        face, _ = self.narrow_oblique_face()
        surface = vs.BRep_Tool.Surface_s(face)
        polygon = BRepBuilderAPI_MakePolygon()  # edges with no PCURVE: nothing to tessellate from
        for u, v in ((0.15, 0.1), (0.25, 0.1), (0.95, 0.85), (0.85, 0.85)):
            p = surface.Value(u, v)
            polygon.Add(gp_Pnt(p.X(), p.Y(), p.Z()))
        polygon.Close()
        bare = TopoDS_Face()
        builder = BRep_Builder()
        builder.MakeFace(bare, surface, 1e-3)
        builder.Add(bare, polygon.Wire())
        box = vs.Bnd_Box()
        vs.BRepBndLib.AddOptimal_s(bare, box, False, False)
        low, high = box.CornerMin(), box.CornerMax()
        self.assertEqual(vs.shape_box(bare, [bare], [bare]), [low.X(), low.Y(), low.Z(), high.X(), high.Y(), high.Z()])

    def test_a_box_with_a_bspline_top_keeps_its_box(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "top.step")
            with open(path, "w") as f:
                f.write(box_with_a_flat_spline_top(10.0, 20.0, 30.0))
            reader = vs.STEPControl_Reader()
            reader.ReadFile(path)
            reader.TransferRoots()
            shape = reader.OneShape()
        faces = vs.unique(shape, vs.TopAbs_FACE)
        splines = [f for f in faces if vs.BRepAdaptor_Surface(vs.TopoDS.Face(f), False).GetType() == vs.GeomAbs_BSplineSurface]
        self.assertEqual(len(splines), 1)
        for got, want in zip(vs.shape_box(shape, faces, splines), (0.0, 0.0, 0.0, 10.0, 20.0, 30.0)):
            self.assertAlmostEqual(got, want, delta=1e-6)


if __name__ == "__main__":
    unittest.main()
