#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the kit 12 for the Fusion probe 1.5: the SHORT kit of the afternoon (30 minutes of Fusion at most), OUR file only, on the parts where the chains and the shell are worked on and three
controls. The original CAD file is not in the kit: its outcome is Fusion's, deterministic (180 of 180 chamfers gave the same at the rounds 9 and 11), and is read from the round 11 by POSITION.

    build_kit12.py OUTDIR BIN_DEFAULT [--parts PART,PART] [--baseline KIT11] [--earlier KIT9,...] [--shell-faces N] [--with-originals] [--control REPORT11]

THE PLACES (the edges that the chamfer 0.2 on the chain, the chamfer on the edge alone and the fillet 1 are tried on) are fixed by the ORIGINAL, by the middle point of its edge: (1) the places of the
baseline (the kit 11: they keep their id `@E12`, so that `an10.py --originals REPORT11` pairs them and the 227 places of the round 11 are found again in the new file), (2) the edges of the original
that are on a tangent chain of two or more edges with a curved face (`kit_targets.chain_edges`), (3) the places of the earlier kits (the kit 9), whatever ours has made of them; each is the edge of the
new file at that place (`classify_edges`: the twin of the original's edge, the longest piece of a chain), labelled `c-chain`, with `ours_stratum` what ours is today and `orig_mid_mm` (the position
for `join_rounds.py`). A new place is numbered after the highest id of the baseline. Without `--with-originals` a place is kept only if the CAD's outcome there is in the report `--control` (the
round 11, by position: a place of another stratum of the round counts): a place without the original's outcome tells nothing about a defect of ours. With it the kit has the CAD file of each part
too, at the same places and the same faces (the control of the new places and of the shell, about 8 more minutes). THE SHELL: the planar faces among the first `--shell-faces` (the first 8 ran the shell at the round 11, with the
original: the same faces, the same `@F` ids) of the baseline's faces of the part, found again in the new file at their point. The survey `chains` (Fusion's tangent chains) on every file.
Writes OUTDIR/{kit/, KIT.md, INFO.txt, info.json, check-edges.out}; nothing is deleted and nothing is published. Needs OpenCASCADE (the venv python) and the build server's layout (see build_chains.py)."""
import argparse
import json
import math
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "kit10"))
import build_chains as bc  # noqa: E402
import build_kit9 as bk  # noqa: E402
import join_rounds as jr  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402
import probe_logic as pl  # noqa: E402

R = bc.R
BASELINE = R + "/scratch/kit9/final-big1/kit"  # the kit 11: the ids of the places and the faces of the shell
EARLIER = (bc.BASELINE,)  # the kit 9: its places are places whatever ours has made of them
# where the chains and the shell are worked on (the three parts with most places where ours fails and the CAD works), and three controls: where ours already works (a place must stay), the part whose
# ring is the case of the failures of consistency, and the one where only the shell works
PARTS = ("part-01", "part-27", "part-17", "part-35", "part-33", "part-28")
MIN_EDGE = 2.0  # mm: the shortest edge that has a twin in `classify_edges` (build_kit9.rows_job), the probe's `min_edge_mm`
SHELL_RANK = 8  # the probe gives the battery to the first `battery_targets` faces of the plan: those of the round 11 (`config.json` of the kit 11)
CONTROL = R + "/scratch/kit11-run/fusion_report.json"  # the round 11: the original's outcome of every place that it drew, by position
SHELL_S = 11.0  # seconds of a `shell0.5` in Fusion (round 11, 50 of ours: mean 10.8, median 7.1)


def shell_faces(step, baseline, name, most):
    """The face targets of the shell: the planar faces among the first `SHELL_RANK` of `baseline/targets/NAME__ours.json` (without the B-spline faces of the variants, `bs-`), at most `most`, each found
    again in `step` at its point (the same place with the same `@F` id in the `why`); a face that is no longer a plane there is left out."""
    with open("%s/targets/%s__ours.json" % (baseline, name), encoding="utf-8") as f:
        faces = json.load(f)["faces"][:SHELL_RANK]
    out = []
    for t in faces:
        hit = None if t["why"].startswith("bs-") or t["kind"] != "plane" else bk.find(step, t["point_mm"])
        if hit and step.kind(hit[0]) == "plane" and len(out) < most:
            out.append(dict(t, point_mm=[float(x) for x in hit[1]], area_mm2=step.area(hit[0])))
    return out


def controlled(places, part, control):
    """The places that the report `control` (loaded by `join_rounds.load`) has with the original's outcome at the same middle point of the original's edge."""
    return [(i, e) for i, e in places if any(k[0] == part and "original" in v and math.dist(k[1], e["original"]["mid"]) < jr.SAME for k, v in control.items())]


def make_config(stems):
    """The `config.json`: the kit 10's (the three tests on each place, the survey `census`, `physical`, `roundtrip` and `chains` on every file) and the shell on the faces of the plan (the probe 1.5's
    calls), no Press/Pull and no other test of the battery."""
    config = bc.make_config(stems, set(stems))
    config.update(_note="Kit 12: le catene e il guscio. Solo il nostro file. Bersagli: i posti di catena (fissati dall'originale) con smusso 0,2 mm sulla catena, sul solo spigolo e raccordo 1 mm; il guscio "
                        "(0,5 mm) su poche facce piane. Rilievo census, physical, roundtrip e chains su ogni file.", battery=["shell"], battery_targets=SHELL_RANK, battery_v2=True)
    return config


def build(a):
    out, kit = os.path.abspath(a.outdir), os.path.abspath(a.outdir) + "/kit"
    if os.path.exists(out):
        sys.exit("%s exists: a new folder every time" % out)
    parts = a.parts.split(",") if a.parts else list(PARTS)
    binary = os.path.realpath(a.bin_default)
    conv = bc.convert(binary, parts)
    control = {} if a.with_originals else jr.load(jr.read(a.control), [a.baseline + "/targets"])
    os.makedirs(kit + "/targets")
    info, files = {"binary": bk.bin_sha(binary), "baseline": a.baseline, "parts": {}}, {}
    for part in parts:
        ours, original, name = "%s/ours/%s.step" % (conv, part), "%s/%s.step" % (bk.TRUTH, part), bk.name_of(part)
        rows = bk.cached_rows("ours", ours, original, "0")
        if rows["edges"] is None:
            sys.exit("%s has more than %d faces: no edge places" % (part, bk.MAX_EDGES))
        prior, top = bc.prior_places(a.baseline, name)
        known = kt.chain_edges(original, MIN_EDGE) + [m for kit9 in a.earlier.split(",") if kit9 for m in bc.prior_places(kit9, name)[0].values()]
        places, gone = bc.pick_places(rows["edges"], prior, top, known)
        found = len(places)
        twins = [e["original"]["mid"] for e in rows["edges"]]
        orphans = [m for n, m in enumerate(known) if not any(math.dist(m, x) <= bc.CLOSE for x in twins) and not any(math.dist(m, y) <= bc.CLOSE for y in known[:n])]  # places of the original that ours has no edge for
        places = places if a.with_originals else controlled(places, part, control)
        for side, path in (("ours", ours), ("original", original)) if a.with_originals else (("ours", ours),):
            edges = bc.targets_of(places, side)
            for t, (_, e) in zip(edges, places):
                t["orig_mid_mm"] = list(e["original"]["mid"])  # the position of the place, for the join of the rounds
            faces = shell_faces(fcl.Step.read(path), a.baseline, name, a.shell_faces)
            stem = "%s__%s" % (name, side)
            shutil.copyfile(path, "%s/%s.step" % (kit, stem))
            kt.write("%s/targets/%s.json" % (kit, stem), stem + ".step", faces, edges)
            files[stem] = (len(places), rows["n_faces"] if side == "ours" else 0, len(faces))
        info["parts"][name] = {"places": len(places), "without_original": found - len(places), "without_twin": len(orphans), "of_the_baseline": len(prior) - len(gone), "new": sum(1 for i, _ in places if i not in prior), "lost_baseline_places": gone, "shell_faces": len(faces),
                               "ours_now": {s: sum(1 for _, e in places if e["ours_stratum"] == s) for s in sorted({e["ours_stratum"] for _, e in places})}}
        print("%-44s places %3d (of the kit 11 %d of %d, new %d; %d left out: no original's outcome), shell faces %d" % (name, len(places), len(prior) - len(gone), len(prior), info["parts"][name]["new"], found - len(places), len(faces)), flush=True)
    with open(kit + "/config.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(make_config(sorted(files)), f, indent=4, ensure_ascii=False)
        f.write("\n")
    loaded, warnings = pl.load_config(kit + "/config.json")
    if warnings:
        sys.exit("config.json: " + "; ".join(warnings))
    check = subprocess.run([R + "/bin/validate", sys.executable, bc.SCRIPTS + "/kit_targets.py", "check-edges", kit], capture_output=True, text=True)
    with open(out + "/check-edges.out", "w", encoding="utf-8") as f:
        f.write(check.stdout)
    if check.returncode:
        sys.exit("check-edges: a bad target (see %s/check-edges.out)" % out)
    base, total = bc.estimate({s: (p, n) for s, (p, n, _) in files.items()}, set(files))
    shell = SHELL_S * sum(v[2] for v in files.values())
    info.update(files=len(files), places=sum(v["places"] for v in info["parts"].values()), shell_faces=sum(v[2] for v in files.values()), estimate_s=[round(base + shell), round(total + shell)], check=check.stdout.strip().splitlines()[-1])
    with open(out + "/info.json", "w", encoding="utf-8") as f:
        json.dump(info, f, indent=1)
    with open(out + "/INFO.txt", "w", encoding="utf-8") as f:
        f.write("kit 12: %d STEP files (%s), %d places (edge targets, x3 tests), %d faces of the shell, %.1f MB\n" % (len(files), "ours and original" if a.with_originals else "ours only", info["places"], info["shell_faces"], sum(os.path.getsize("%s/%s.step" % (kit, n)) for n in files) / 1e6))
        f.write("estimate: %.0f min (%.0f with the blocks expected); %s\n" % ((base + shell) / 60, (total + shell) / 60, info["check"]))
        f.write("places of the kit 11 found again: %d of %d; lost: %s\n" % (sum(v["of_the_baseline"] for v in info["parts"].values()), sum(v["of_the_baseline"] + len(v["lost_baseline_places"]) for v in info["parts"].values()),
                                                                          "; ".join("%s: %s" % (n, ",".join(v["lost_baseline_places"])) for n, v in info["parts"].items() if v["lost_baseline_places"]) or "none"))
        f.write("by part: " + "; ".join("%s %d (new %d)" % (n, v["places"], v["new"]) for n, v in info["parts"].items()) + "\n")
        f.write("places of the original that this file has no edge for (not in the kit): %s\n" % "; ".join("%s %d" % (n, v["without_twin"]) for n, v in info["parts"].items()))
    with open(out + "/KIT.md", "w", encoding="utf-8") as f:
        f.write(KIT_MD.format(nfiles=len(files), places=info["places"], shell=info["shell_faces"], lo=round((base + shell) / 60), hi=round((total + shell) / 60), parts=", ".join(sorted(info["parts"])), who="il nostro e l'originale CAD" if a.with_originals else "solo il nostro",
                              originals="L'originale CAD è nei posti e nelle facce del nostro file." if a.with_originals else "Non c'è l'originale CAD: il suo esito è quello del giro 11, riconosciuto per posizione (Fusion è deterministico)."))
    print(open(out + "/INFO.txt").read())


KIT_MD = """# Kit 12 per Fusion: le catene e il guscio (kit corto, circa mezz'ora)

**{nfiles} file STEP ({who}), {places} posti di catena e {shell} facce per il guscio, stima {lo}-{hi} minuti.** Le parti: {parts}. {originals}

## Cosa fare
1. Nel tuo clone: `git fetch origin` e `git switch -C last-rev origin/last-rev` (i tuoi rapporti sono dentro).
2. **Prima di lanciare**: svuota la cartella `C:\\Users\\<tu>\\SolidifyProbe\\`. Se all'avvio lo script ti chiede «Riprendere la prova interrotta?» e non ti aspettavi un blocco, rispondi **No**.
3. In Fusion: Utilità > Script e componenti aggiuntivi > Script, cartella `scripts\\fusion\\SolidifyProbe` del clone > Esegui. Quando chiede la cartella, scegli `kit`. La versione dello script è la **1.5**.
4. Disattiva la sospensione e il blocco dello schermo; non usare Fusion finché non compare la finestra col riassunto. Se il testo della finestra di avanzamento cambia, anche piano, Fusion non è bloccato.
   Se è davvero bloccato (il testo non cambia da 5 minuti), chiudi Fusion, riaprilo, rilancia con le stesse cartelle e rispondi **Sì** a «Riprendere la prova interrotta?».

## Cosa mi devi rimandare
Da `C:\\Users\\<tu>\\SolidifyProbe\\`: `fusion_report.md`, `fusion_report.json` e `fusion_progress.jsonl`, in una cartella `report12/` del clone: `git add report12`, `git commit -m "report: fusion 12"`, `git push origin last-rev` (push normale, senza forza).

## Cosa contiene il kit
- **Posti**: gli spigoli dell'originale che stanno su una catena tangente di due o più spigoli con una faccia curva, più i posti dei giri 9 e 11 (anche dove il nostro file li ha cambiati in un altro tipo di spigolo):
  per ognuno, smusso 0,2 mm sulla catena, smusso 0,2 mm sul solo spigolo e raccordo 1 mm (saltato dove i due smussi sono falliti su uno spigolo corto e vivo). Il numero `@E12` è quello del giro 11 dove il posto c'era.
- **Guscio** (0,5 mm) su poche facce piane per parte, le stesse facce del giro 11 (stesso `@F`), e il rilievo `census`, `physical`, `roundtrip` e `chains` su ogni file.
- Il rapporto si legge con `scripts/kit10/an10.py fusion_report.json --targets kit/targets --originals REPORT11 --round r11=REPORT11:TARGETS11 --control r11`.
"""


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("outdir")
    ap.add_argument("bin_default")
    ap.add_argument("--parts", help="PART,PART (default: the six of the kit 12)")
    ap.add_argument("--baseline", default=BASELINE, help="the kit whose place ids and faces of the shell are kept (default: the kit 11)")
    ap.add_argument("--earlier", default=",".join(EARLIER), help="the kits whose places are places too (default: the kit 9)")
    ap.add_argument("--shell-faces", type=int, default=6, help="the most faces of the shell for a part (default 6)")
    ap.add_argument("--with-originals", action="store_true", help="also the CAD file of each part at the same places and faces (the new places have no original's outcome in the control report)")
    ap.add_argument("--control", default=CONTROL, help="the report of the round whose original's outcome is the control (default: the round 11)")
    build(ap.parse_args())


if __name__ == "__main__":
    main()
