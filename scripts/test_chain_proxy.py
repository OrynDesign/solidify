#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of chain_proxy.py: the features of a chain of chords (a prism of 100 sides) and of one arc (the cylinder it stands for) at three sizes and turned (they need OpenCASCADE and
skip without it), and the tree, its classes and the leave-one-part-out validation on data that say one thing or nothing.

    python3 -m unittest discover -s scripts -p test_chain_proxy.py     (from the repository root)
"""
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import chain_proxy as cp  # noqa: E402
import fusion_classes as fcl  # noqa: E402

if fcl.HAVE_OCC:
    import test_fusion_classes as tfc
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder


def row(part, y, **more):
    """An observation of `part`: the chords of the chain decide it unless `more` says otherwise, the other features are fixed."""
    base = dict.fromkeys(cp.FEATURES, 0.0)
    base.update(more)
    return {"round": 9, "part": part, "place": "E1", "ours": {"chamfer0.2": "ok" if y else "fail"}, "orig": {"chamfer0.2": "ok"}, **base}


class Features(unittest.TestCase):
    @unittest.skipUnless(fcl.HAVE_OCC, "needs OpenCASCADE")
    def test_a_chain_of_chords_against_its_circle_and_one_circle_against_itself_at_three_sizes_and_turned(self):
        prism, cylinder = tfc.Shapes.prism(100, 5.0, 10.0), BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()
        made = {}
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                ours, orig = (fcl.Step(tfc.Shapes.moved(s, scale, turn)) for s in (prism, cylinder))
                chains = cp.groups(ours, orig)
                self.assertEqual([len(p[1]) for p in chains], [100, 100], (scale, turn))  # the two circles, each in 100 chords
                f = cp.features(ours, orig, chains[0])
                same = cp.groups(orig, orig)
                self.assertEqual([len(p[1]) for p in same], [1, 1], (scale, turn))
                g = cp.features(orig, orig, same[0])
                for key in ("pieces", "chords", "closed", "loose_sides", "target_line", "target_arc", "orig_free_edge", "orig_free_face"):
                    made.setdefault(("chords", key), set()).add(f[key])
                    made.setdefault(("arc", key), set()).add(g[key])
                made.setdefault(("chords", "kink"), set()).add(round(f["kink_max"], 3))
                made.setdefault(("chords", "dihedral"), set()).add(round(f["dihedral"], 2))
                made.setdefault(("chords", "w_target / size"), set()).add(round(f["w_target"] / scale, 4))
        for (case, key), values in made.items():  # every one is the same at every size and turn: the features are angles, counts and (this one) a width over the size
            self.assertEqual(len(values), 1, (case, key, values))
        self.assertEqual(made["chords", "pieces"], {100})
        self.assertEqual(made["chords", "chords"], {1.0})
        self.assertEqual(made["chords", "closed"], {1})
        self.assertEqual(made["chords", "kink"], {3.6})  # 360 / 100
        self.assertEqual(made["chords", "dihedral"], {90.0})
        self.assertEqual((made["arc", "pieces"], made["arc", "target_arc"], made["arc", "loose_sides"]), ({1}, {1}, {0}))
        self.assertEqual(made["chords", "loose_sides"], {1})  # the side is a fan of facets of one cylinder, the cap is one plane


class Tree(unittest.TestCase):
    def parts(self, noise=False):
        """Four parts of 40 places, each with its own bend: with `noise` the chords and the outcome are unrelated (every place of a part shares its fate, the parts are alternately all and none)."""
        rows = []
        for p in range(4):
            for k in range(40):
                chords = float(k % 2)
                y = (p + k // 2) % 2 if noise else int(chords == 0 or k % 10 == 1)  # without noise a chain of arcs works, one of chords fails but one in ten
                rows.append(row("part%d" % p, y, chords=chords, kink_max=float(k)))  # a place of its own by its bend: no repeats for `distinct` to drop
        return rows

    def test_the_question_is_the_feature_that_tells_and_the_classes_count_the_places(self):
        pairs = cp.usable(self.parts(), "chamfer0.2")
        tree = cp.grow([r for r, _ in pairs], [y for _, y in pairs], depth=1)
        self.assertEqual((tree["f"], tree["n"]), ("chords", 160))
        self.assertEqual(sorted((n, k) for _, n, k in cp.classes(tree)), [(80, 16), (80, 80)])
        chain = cp.leaf_of(tree, self.parts()[1])[0]
        arc = cp.leaf_of(tree, self.parts()[0])[0]
        self.assertAlmostEqual(cp.rate(chain), 17 / 82)
        self.assertAlmostEqual(cp.rate(arc), 81 / 82)

    def test_a_leaf_is_never_smaller_than_the_least_and_nothing_is_asked_where_nothing_tells(self):
        pairs = cp.usable(self.parts(noise=True), "chamfer0.2")
        tree = cp.grow([r for r, _ in pairs], [y for _, y in pairs])
        self.assertTrue(all(n >= cp.LEAF for _, n, _ in cp.classes(tree)))
        one = cp.grow([r for r, _ in pairs][:10], [y for _, y in pairs][:10])
        self.assertEqual(set(one), {"n", "k"})  # ten places: no question leaves 12 on each side

    def test_leave_one_part_out_beats_the_base_rate_where_the_data_tell_and_does_not_where_they_do_not(self):
        text, got = cp.validation(self.parts(), "chamfer0.2")
        ys = [y for _, y, _, _ in got]
        brier = lambda pick: sum((g[pick] - g[1]) ** 2 for g in got) / len(got)  # noqa: E731
        self.assertLess(brier(2), 0.5 * brier(3))
        self.assertGreater(cp.auc([g[2] for g in got], ys), 0.9)
        self.assertIn("leave-one-part-out", text)
        text, got = cp.validation(self.parts(noise=True), "chamfer0.2")
        self.assertLess(cp.auc([g[2] for g in got], [g[1] for g in got]) or 0.5, 0.65)

    def test_only_the_places_where_the_original_works_and_ours_was_tried_count(self):
        rows = [row("a", 1), row("b", 0)]
        rows += [{**row("c", 0), "ours": {"chamfer0.2": s}} for s in ("hang", "skipped", "unfit", "notfound")]
        rows += [{**row("d", 1), "orig": {"chamfer0.2": "fail"}}]
        self.assertEqual([y for _, y in cp.usable(rows, "chamfer0.2")], [1, 0, 0])  # the hang is a failure, the others and the place where the CAD fails are left out

    def test_the_fitted_models_are_trees_of_the_features_whose_leaves_add_up(self):
        folder = os.path.join(HERE, "fixtures", "chain_proxy")
        for name in sorted(os.listdir(folder)):
            model = json.load(open(os.path.join(folder, name), encoding="utf-8"))
            self.assertEqual(model["op"] + ".json", name)
            leaves = cp.classes(model["tree"])
            self.assertEqual(sum(n for _, n, _ in leaves), model["tree"]["n"], name)
            self.assertEqual(sum(k for _, _, k in leaves), model["tree"]["k"], name)
            self.assertTrue(all(0 < cp.rate(cp.leaf_of(model["tree"], dict.fromkeys(cp.FEATURES, v))[0]) < 1 for v in (0.0, 1e9)), name)

    def test_the_area_under_the_curve(self):
        self.assertEqual(cp.auc([0.9, 0.8, 0.2, 0.1], [1, 1, 0, 0]), 1.0)
        self.assertEqual(cp.auc([0.5, 0.5, 0.5, 0.5], [1, 0, 1, 0]), 0.5)
        self.assertIsNone(cp.auc([0.5, 0.4], [1, 1]))


if __name__ == "__main__":
    unittest.main()
