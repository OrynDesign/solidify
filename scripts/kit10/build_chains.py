#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the kit 10 for the Fusion probe 1.5: the SHORT kit of the tangent chains (about half an hour of Fusion), to measure whether a change of the program moves them.

    build_chains.py build OUTDIR BIN_DEFAULT [--parts PART,PART] [--baseline KIT9_KIT] [--chains-parts PART,PART] [--with-originals]
    build_chains.py intermediate OUTDIR [--baseline KIT9_KIT]

For each part (`PARTS`: the 14 with most `c-chain` places where the CAD original works at the round 9, 179 of its 190) `NAME__ours.step` (the medium mesh converted by BIN_DEFAULT) and, with
`--with-originals`, `NAME__original.step` (the CAD, the control: Fusion answers the same on the same file, so by default the originals of the round 9 are read, `an10.py --originals`), and the targets: EVERY `c-chain` place of the file (an edge of the original that ours has as a chain of several edges: our
target is the longest of them, the original's its whole edge), not a draw. The id of a place (`@E12` in the `why`, which the report keeps) is that of the baseline (the kit 9) for the
same edge of the original, so that before and after are measured on the same places; a place of the baseline stays in the kit even if ours has changed it into another stratum (a chain
that the program now writes as one edge is the success to see, not a place to lose); a place that is new gets the next number. Tests: the chamfer 0.2 mm on the tangent chain, the chamfer
on the edge alone and the fillet 1 mm; no Press/Pull, no battery; survey `census`, `physical`, `roundtrip` and, on `CHAINS_PARTS`, `chains`. Writes OUTDIR/{kit/, KIT.md, INFO.txt,
info.json, check-edges.out}; nothing is deleted and nothing is published. Needs OpenCASCADE (the venv python) and the build server's layout (KIT10_ROOT, KIT10_WORK move it)."""
import argparse
import json
import math
import os
import shutil
import subprocess
import sys

R = os.environ.get("KIT10_ROOT", "/tmp/solidify-work")
K10 = os.environ.get("KIT10_WORK", R + "/scratch/chaindiag/kit10-work")  # the conversions and the rows of the files (cached by their bytes)
HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
os.environ.setdefault("KIT9_ROOT", R)
os.environ["KIT9_WORK"] = K10  # build_kit9 reads them when it is imported: its cache of the rows is ours
sys.path[:0] = [SCRIPTS, os.path.join(SCRIPTS, "kit9"), os.path.join(SCRIPTS, "fusion", "SolidifyProbe")]
import build_kit9 as bk  # noqa: E402
import ladder  # noqa: E402
import kit_targets as kt  # noqa: E402
import probe_logic as pl  # noqa: E402

BASELINE = R + "/scratch/kit9/final-final/kit"
CONV9 = R + "/scratch/kit9/cache/conv"  # the conversions of the kit 9, read if the binary is the same
# the 14 parts with most `c-chain` places where the original works (round 9; part-27 33, part-33 35, part-45 14, part-46 13, part-01 12, part-17 12, part-35 11, part-34 9,
# part-20 8, part-21 8, part-22 8, part-29 7, part-04 5, revo 4): four of them (part-21, part-20, part-29, part-34) are where ours works today, to see a regression
PARTS = ("part-27", "part-33", "part-35", "part-01", "part-46", "part-17",
         "part-20", "part-34", "part-04", "part-21", "part-29", "part-05",
         "part-45", "part-22")
# the survey `chains` (Fusion's tangent chain of every face, ~1 min a file at the round 9) on the three parts that the round 9 measured, a part where ours works and one where every arc fails
CHAINS_PARTS = ("part-33", "part-27", "part-35", "part-20", "part-17")
SURVEY = ("census", "physical", "roundtrip")
SIDES = ("ours", "original")
LADDER = "k-ladder"  # the prefix of the synthetic files of the kit 10a (ladder.py)
CLOSE = 1e-6  # mm: two middle points of an edge of the same file of the original are the same place (they are computed the same way)


def prior_places(kit, name):
    """({id: middle point of the edge of the original} of the `c-chain` places of the baseline kit for the file `name` (`NAME` without the side), the highest id of ANY place of the file: the
    new places are numbered after it, so that an id never means two places in the two kits), ({}, 0) if the baseline has no such file."""
    path = os.path.join(kit, "targets", name + "__original.json")
    if not os.path.exists(path):
        return {}, 0
    with open(path, encoding="utf-8") as f:
        edges = json.load(f).get("edges", [])
    return {t["places"][0]: t["mid_mm"] for t in edges if t.get("stratum") == "c-chain" and t.get("places")}, max((int(t["places"][0][1:]) for t in edges if t.get("places")), default=0)


def pick_places(entries, prior, top=0):
    """([(id, entry)] in the order of the ids, [ids of the baseline that the file lost]): the entries of the file (`slim` rows of kit_targets.classify_edges) that are a place: those of the
    baseline (the same edge of the original) keep their id and the label `c-chain` whatever ours has become, the other `c-chain` ones are new places numbered after `top`, the highest id of the baseline."""
    free = 1 + max([top] + [int(i[1:]) for i in prior])
    found, taken = [], set()
    for e in sorted(entries, key=lambda e: e["orig"]):
        mid = e["original"]["mid"]
        same = [i for i, m in prior.items() if math.dist(m, mid) <= CLOSE]
        if same:
            found.append((same[0], dict(e, stratum="c-chain", ours_stratum=e["stratum"])))
            taken.add(same[0])
        elif e["stratum"] == "c-chain":
            found.append(("E%d" % free, dict(e, ours_stratum="c-chain")))
            free += 1
    return sorted(found, key=lambda x: int(x[0][1:])), sorted(set(prior) - taken, key=lambda i: int(i[1:]))


def targets_of(places, side):
    """The edge targets of a file of a part: for each place its target in the `why` format of the kit 9 (`c-chain @E3: nostro line (catena di 11), originale arc`)."""
    out = []
    for i, e in places:
        t = kt.edge_targets_of([e], side)[0]
        t["why"] = bk.clip(t["why"].replace(": ", " @%s: " % i, 1))
        t["places"], t["ours_stratum"] = [i], e["ours_stratum"]
        out.append(t)
    return out


def make_config(stems, chains_stems):
    """The `config.json` of the kit: only the targets, three tests on each (chamfer 0.2 on the chain, the chamfer on the edge alone, fillet 1; the fillet is skipped, as the probe 1.5
    does with `fillet_skip_after_chamfer_fail`, where every chamfer failed on a short sharp edge: at the round 9 it was 14 of the 16 blocks and cost 25 fillets of 1,196), the survey
    `census`, `physical` and `roundtrip` on every file and `chains` also on `chains_stems`. `stems`: the names of the files without `.step`."""
    return {
        "_note": "Kit 10: le catene tangenti. Solo i bersagli (tutti i posti c-chain): smusso 0,2 mm sulla catena, smusso sul solo spigolo e raccordo 1 mm; niente Premi/Tira ne' batteria. "
                 "Rilievo census, physical e roundtrip su ogni file, chains sui file elencati in files.",
        "input_dir": "", "output_dir": "", "show_progress": True, "time_limit_s": 900,
        "chamfer_mm": [0.2], "fillet_mm": [1], "pull_mm": [], "min_edge_mm": 2.0, "min_angle_deg": 20.0,
        "slow_s": 10, "op_budget_s": 240, "resume": None,
        "survey": list(SURVEY), "survey_limit_s": 600, "chains_limit_s": 300,
        "edges_per_class": 0, "faces_per_class": 0, "targets_only": True, "battery": [],
        "fillet_skip_after_chamfer_fail": True,
        "files": {s: {"survey": [c for c in pl.SURVEY_CHECKS if c in SURVEY or c == "chains"]} for s in stems if s in chains_stems},
    }


def estimate(files, chains_files):
    """Seconds of Fusion, from the progress file of the round 9 (85 files, 3 h 53 min) and the probe 1.5 on the same files (`scratch/probecheck`): import 0.7 s, scan 2.2 s per 1,000 faces, `census` 1.0 s
    and `chains` 1.7 s per 1,000 faces (part-33 ours, 2,036 faces: 2.1 s and 3.5 s; the probe 1.4 took 61 s a file), `roundtrip` 3.4 s, `physical` 0.02 s, 0.76 s for the three tests of an edge target
    (the mean of 1,517 of the round 9 without the blocks); plus the blocks: at the round 9 a fillet
    blocked Fusion in about 1% of the edge targets (16 of 1,641) and each took the 240 s of its budget and a restart of about 5 minutes, 14 of 16 gone with the skip of the fillet.
    `files`: {name: (edge targets, faces)}; `chains_files`: the names with the survey `chains`. Returns (seconds without blocks, seconds with the expected blocks)."""
    base = 0.0
    for name, (targets, faces) in files.items():
        base += 0.7 + 2.2 * faces / 1000 + 1.0 * faces / 1000 + 3.4 + 0.02 + 0.76 * targets + (1.7 * faces / 1000 if name in chains_files else 0)
    blocks = 0.01 * (2 / 16) * sum(t for t, _ in files.values()) * (240 + 300)
    return base, base + blocks


def convert(binary, parts):
    """The folder with `ours/PART.step`: the conversion of the medium mesh by `binary`, cached by the bytes of the binary (the folder of the kit 9 is used if it has the binary)."""
    sha = bk.bin_sha(binary)
    for root in (K10 + "/cache/conv", CONV9):
        d = "%s/%s" % (root, sha)
        if all(os.path.exists("%s/ours/%s.step" % (d, p)) for p in parts):
            return d
    d = "%s/cache/conv/%s" % (K10, sha)
    os.makedirs(d + "/ours", exist_ok=True)
    for p in parts:
        out = "%s/ours/%s.step" % (d, p)
        if not os.path.exists(out):
            subprocess.run([R + "/bin/light", binary, "convert", "%s/%s/medium.stl" % (bk.WORK, p), "-o", out + ".tmp.step", "--overwrite"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            os.replace(out + ".tmp.step", out)
    return d


def build(a):
    out, kit = os.path.abspath(a.outdir), os.path.abspath(a.outdir) + "/kit"
    if os.path.exists(out):
        sys.exit("%s exists: a new folder every time" % out)
    parts = a.parts.split(",") if a.parts else list(PARTS)
    chains = set(a.chains_parts.split(",")) if a.chains_parts else set(CHAINS_PARTS)
    binary = os.path.realpath(a.bin_default)
    conv = convert(binary, parts)
    os.makedirs(kit + "/targets")
    info, files, lost = {"binary": bk.bin_sha(binary), "baseline": a.baseline, "parts": {}}, {}, {}
    for part in parts:
        ours, original, name = "%s/ours/%s.step" % (conv, part), "%s/%s.step" % (bk.TRUTH, part), bk.name_of(part)
        rows = bk.cached_rows("ours", ours, original, "0")
        if rows["edges"] is None:
            sys.exit("%s has more than %d faces: no edge places" % (part, bk.MAX_EDGES))
        prior, top = prior_places(a.baseline, name)
        places, gone = pick_places(rows["edges"], prior, top)
        for side, path in (("ours", ours), ("original", original)) if a.with_originals else (("ours", ours),):
            shutil.copyfile(path, "%s/%s__%s.step" % (kit, name, side))
            kt.write("%s/targets/%s__%s.json" % (kit, name, side), "%s__%s.step" % (name, side), [], targets_of(places, side))
            files["%s__%s" % (name, side)] = (len(places), rows["n_faces"] if side == "ours" else 0)
        lost[name] = gone
        info["parts"][name] = {"places": len(places), "new": sum(1 for i, _ in places if i not in prior), "lost_baseline_places": gone,
                               "ours_now": {s: sum(1 for _, e in places if e["ours_stratum"] == s) for s in sorted({e["ours_stratum"] for _, e in places})}}
        print("%-44s places %3d (new %d, lost %d)" % (name, len(places), info["parts"][name]["new"], len(gone)), flush=True)
    chains_files = {"%s__%s" % (bk.name_of(p), s) for p in chains for s in (SIDES if a.with_originals else SIDES[:1])}
    config = make_config(sorted(files), chains_files)
    with open(kit + "/config.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(config, f, indent=4, ensure_ascii=False)
        f.write("\n")
    loaded, warnings = pl.load_config(kit + "/config.json")
    if warnings:
        sys.exit("config.json: " + "; ".join(warnings))
    check = subprocess.run([R + "/bin/validate", sys.executable, SCRIPTS + "/kit_targets.py", "check-edges", kit], capture_output=True, text=True)
    with open(out + "/check-edges.out", "w", encoding="utf-8") as f:
        f.write(check.stdout)
    if check.returncode:
        sys.exit("check-edges: a bad target (see %s/check-edges.out)" % out)
    mb = sum(os.path.getsize("%s/%s.step" % (kit, n)) for n in files) / 1e6
    if mb > 40:
        sys.exit("the kit is %.1f MB: at most 40" % mb)
    base, total = estimate(files, chains_files)
    info.update(files=len(files), places=sum(v["places"] for v in info["parts"].values()), mb=round(mb, 1), estimate_s=[round(base), round(total)], check=check.stdout.strip().splitlines()[-1])
    with open(out + "/info.json", "w", encoding="utf-8") as f:
        json.dump(info, f, indent=1)
    with open(out + "/INFO.txt", "w", encoding="utf-8") as f:
        f.write("kit 10: %d STEP files (%d parts%s), %d places (edge targets per file, x3 tests), %.1f MB\n" % (len(files), len(parts), ", ours and original" if a.with_originals else ", ours only", info["places"], mb))
        f.write("estimate: %.0f min (%.0f with the blocks expected); %s\n" % (base / 60, total / 60, info["check"]))
        f.write("  from the round 9 and the probe 1.5: per file import 0.7 s + scan 2.2 s, census 1.0 s and chains 1.7 s (on %d files) per 1,000 faces + roundtrip 3.4 s, 0.76 s per place (the three tests), blocks 1%% x 2/16 of the places x 9 min\n" % len(chains_files))
        f.write("survey chains on: %s\n" % ", ".join(sorted(chains_files)))
        f.write("places of the baseline that the file lost: %s\n" % ("; ".join("%s: %s" % (n, ",".join(g)) for n, g in lost.items() if g) or "none"))
    with open(out + "/KIT.md", "w", encoding="utf-8") as f:
        f.write(KIT_MD.format(nfiles=len(files), nparts=len(parts), places=info["places"], mb="%.0f" % mb, lo=round(base / 60), hi=round(total / 60), nchains=len(chains_files),
                              chains_parts=", ".join(sorted(chains)), originals=", e `__original` (il CAD, il controllo)." if a.with_originals else ". Fusion è deterministico: l'originale resta quello del giro 9 (`an10.py --originals`)."))
    print(open(out + "/INFO.txt").read())


BATTERY_10A = ("shell", "draft", "split_face", "hole")  # the operations of the battery v2 that the probe 1.5 has changed (move_face is not run any more)
BATTERY_PARTS_10A = ("e-part-42", "e-part-44")  # two small parts, ours and original, with their faces from the kit 9


def make_config_10a(battery_stems):
    """The `config.json` of the intermediate kit 10a: the survey `census`, `chains` and `physical` on every file, no test on any edge or face of the files of the kit 9 (no target file: none is
    sampled), the three tests on the one edge of each file of the ladder (`chains` too), and the battery v2 (`BATTERY_10A`, the first 8 faces of the targets file) on `battery_stems`."""
    return {
        "_note": "Kit 10a: rilievo census, chains e physical su tutti i file del kit 9, la scala sintetica di pieghe e la batteria v2 su due parti piccole. Nessuna prova sui posti c-chain.",
        "input_dir": "", "output_dir": "", "show_progress": True, "time_limit_s": 900,
        "chamfer_mm": [0.2], "fillet_mm": [1], "pull_mm": [], "min_edge_mm": 2.0, "min_angle_deg": 20.0,
        "slow_s": 10, "op_budget_s": 240, "resume": None,
        "survey": ["census", "chains", "physical"], "survey_limit_s": 900, "chains_limit_s": 300,
        "edges_per_class": 0, "faces_per_class": 0, "battery": [], "battery_targets": 8, "battery_v2": True,
        "files": dict({LADDER: {"survey": ["chains"]}}, **{s: {"battery": list(BATTERY_10A)} for s in battery_stems}),
    }


def estimate_10a(faces, ladder_files, battery_faces):
    """(seconds, seconds with a block) of the kit 10a, from the probe 1.5 on the round 9 files (`scratch/probecheck`, 22 files in 6 min 44 s): per file import 0.7 s, scan 2.2 s per 1,000 faces,
    `census` 1 s and `chains` 1.7 s per 1,000 faces (part-33 ours, 2,036 faces: 2.1 s and 3.5 s), `physical` 0.02 s; a file of the ladder 0.7 s, the three tests 0.76 s and `chains` 0.2 s; the
    battery 3.6 s per face (round 9: shell 2.4 s, hole 0.7, draft 0.4, split 0.1). `faces`: {file: faces of the STEP file}. The block: one, of the 240 s of the budget and a restart of about 5
    minutes (the calls of `shell` and `draft` of the battery v2 have never run in Fusion)."""
    base = sum(0.7 + 2.2 * n / 1000 + 1.0 * n / 1000 + 1.7 * n / 1000 + 0.02 for n in faces.values()) + ladder_files * (0.7 + 0.76 + 0.2) + 3.6 * battery_faces
    return base, base + 240 + 300


def intermediate(a):
    """The kit 10a: every STEP file of the kit 9 for the survey, the ladder, and the battery v2 on two parts (the faces of their targets files, no edge)."""
    out, kit = os.path.abspath(a.outdir), os.path.abspath(a.outdir) + "/kit"
    if os.path.exists(out):
        sys.exit("%s exists: a new folder every time" % out)
    os.makedirs(kit + "/targets")
    faces, battery_faces, stems = {}, 0, []
    for name in sorted(n for n in os.listdir(a.baseline) if n.endswith(".step")):
        shutil.copyfile(os.path.join(a.baseline, name), os.path.join(kit, name))
        with open(os.path.join(kit, name), "rb") as f:
            faces[name] = f.read().count(b"ADVANCED_FACE(")
        stem = name[:-5]
        if any(stem.startswith(p) for p in BATTERY_PARTS_10A):  # the targets file of the kit 9 without its edges: the battery takes its faces from it and nothing is tried on an edge
            with open(os.path.join(a.baseline, "targets", stem + ".json"), encoding="utf-8") as f:
                targets = json.load(f)
            battery_faces += min(8, len(targets["faces"]))
            kt.write(os.path.join(kit, "targets", stem + ".json"), name, targets["faces"], [])
            stems.append(stem)
    if not stems:
        sys.exit("no file of %s is of a battery part" % ", ".join(BATTERY_PARTS_10A))
    for spec in ladder.specs():
        ladder.write(kit, *spec)
    config = make_config_10a(stems)
    with open(kit + "/config.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(config, f, indent=4, ensure_ascii=False)
        f.write("\n")
    loaded, warnings = pl.load_config(kit + "/config.json")
    if warnings:
        sys.exit("config.json: " + "; ".join(warnings))
    check = subprocess.run([R + "/bin/validate", sys.executable, SCRIPTS + "/kit_targets.py", "check-edges", kit], capture_output=True, text=True)
    with open(out + "/check-edges.out", "w", encoding="utf-8") as f:
        f.write(check.stdout)
    if check.returncode:
        sys.exit("check-edges: a bad target (see %s/check-edges.out)" % out)
    nfiles = len([n for n in os.listdir(kit) if n.endswith(".step")])
    mb = sum(os.path.getsize(os.path.join(kit, n)) for n in os.listdir(kit) if n.endswith(".step")) / 1e6
    base, total = estimate_10a(faces, len(ladder.specs()), battery_faces)
    with open(out + "/INFO.txt", "w", encoding="utf-8") as f:
        f.write("kit 10a: %d STEP files (%d of the kit 9, %d of the ladder), %.1f MB, battery v2 on %d files (%d faces)\n" % (nfiles, len(faces), len(ladder.specs()), mb, len(stems), battery_faces))
        f.write("estimate: %.0f min (%.0f with a block); %s\n" % (base / 60, total / 60, check.stdout.strip().splitlines()[-1]))
    with open(out + "/KIT.md", "w", encoding="utf-8") as f:
        f.write(KIT_MD_10A.format(nfiles=nfiles, nkit9=len(faces), nladder=len(ladder.specs()), mb="%.0f" % mb, lo=max(1, round(base / 60)), hi=round(total / 60), nbat=len(stems), bparts=", ".join(BATTERY_PARTS_10A)))
    print(open(out + "/INFO.txt").read())


KIT_MD_10A = """# Kit 10a per Fusion: la scala delle pieghe, il rilievo di tutti i file e la batteria v2 (intermedio, pochi minuti)

**{nfiles} file STEP, {mb} MB, stima {lo}-{hi} minuti.** Non prova niente sui posti `c-chain` (le prove sono deterministiche: bastano quelle del giro 9). Tre cose:

## Cosa fare
1. Nel tuo clone: `git fetch origin` e `git switch -C last-rev origin/last-rev` (i tuoi rapporti sono dentro).
2. **Prima di lanciare**: svuota la cartella `C:\\Users\\<tu>\\SolidifyProbe\\`. Se all'avvio lo script ti chiede «Riprendere la prova interrotta?» e non ti aspettavi un blocco, rispondi **No**.
3. In Fusion: Utilità > Script e componenti aggiuntivi > Script, cartella `scripts\\fusion\\SolidifyProbe` del clone > Esegui. Quando chiede la cartella, scegli `kit`. La versione dello script è la **1.5**.
4. Disattiva la sospensione e il blocco dello schermo; non usare Fusion finché non compare la finestra col riassunto. Se il testo della finestra di avanzamento cambia, anche piano, Fusion non è bloccato. Se è davvero bloccato (il testo non cambia da 5 minuti), chiudi Fusion, riaprilo, rilancia con le stesse cartelle e rispondi **Sì** a «Riprendere la prova interrotta?»; per il giro `SolidifyWatch.ps1 -StallSeconds 120` in una finestra PowerShell a parte.

## Cosa mi devi rimandare
Da `C:\\Users\\<tu>\\SolidifyProbe\\`: `fusion_report.md`, `fusion_report.json` e `fusion_progress.jsonl`, in una cartella `report10a/` del clone: `git add report10a`, `git commit -m "report: fusion 10a"`, `git push origin last-rev` (push normale, senza forza).

## Cosa contiene il kit
- **La scala** ({nladder} file `k-ladder-*`, piccoli e sintetici): un prisma con un solo spigolo da provare (smusso 0,2 mm sulla catena, smusso sul solo spigolo, raccordo 1 mm) e il rilievo `chains`. Un quarto di cerchio di raggio 5 mm sul bordo alto, convesso o concavo, scritto come un arco solo (`exact`), come N corde (`chords`: piega tra le corde da 22,5 a 0,35 gradi), come tre archi con giunti che piegano da 0 a 4 gradi (`arcs`); e un lato dritto scritto come tre pezzi (`lines`: piega da 0 a 0,5 gradi, `straight` è la catena collineare esatta). Dice a quale piega Fusion smette di concatenare i pezzi (campo `chain` del rapporto) e se smusso e raccordo riescono, e se conta da che parte piega la catena.
- **Il rilievo** `census`, `chains` e `physical` su tutti gli {nkit9} file del kit 9 (le stesse parti e varianti, senza prove su facce e spigoli): le catene tangenti di Fusion su tutte le 32 parti, per confrontarle con la nostra `chain_short`.
- **La batteria v2** (guscio, sformo, divisione di faccia, foro, con le chiamate nuove della sonda 1.5, mai provate in Fusion) su {nbat} file ({bparts}, nostro e originale), sulle facce dei loro bersagli. I nomi di API che mancano o danno errore sono proprio l'informazione che cerco: un errore non ferma gli altri controlli.
- Il rapporto si legge con `scripts/kit10/an10.py fusion_report.json` (la tabella D è la scala) e `scripts/fusion_survey.py`.
"""


KIT_MD = """# Kit 10 per Fusion: le catene tangenti (kit corto, circa mezz'ora)

**{nfiles} file STEP ({nparts} parti, {mb} MB), {places} posti, stima {lo}-{hi} minuti.** Serve a una domanda sola: questo `__ours` fa riuscire smusso e raccordo dove il giro 9 li faceva fallire sulle catene
(gli spigoli che l'originale CAD ha come uno e noi come catena di spigoli)? Per ogni parte `__ours`, il nostro file col programma di questo kit{originals}

## Cosa fare
1. Nel tuo clone: `git fetch origin` e `git switch -C last-rev origin/last-rev` (i tuoi rapporti sono dentro).
2. **Prima di lanciare**: svuota la cartella `C:\\Users\\<tu>\\SolidifyProbe\\` (i rapporti precedenti sono nel clone). Se all'avvio lo script ti chiede «Riprendere la prova interrotta?» e non ti aspettavi un blocco, rispondi **No**.
3. In Fusion: Utilità > Script e componenti aggiuntivi > Script, cartella `scripts\\fusion\\SolidifyProbe` del clone > Esegui. Quando chiede la cartella, scegli `kit`. La versione dello script è la **1.5**.
4. Disattiva la sospensione e il blocco dello schermo; non usare Fusion finché non compare la finestra col riassunto. I file vanno in ordine alfabetico; se devi fermarti prima, Annulla salva comunque il rapporto.
5. Se il testo della finestra di avanzamento cambia, anche piano, Fusion non è bloccato: aspetta. Se è davvero bloccato (il testo non cambia da 5 minuti e Fusion non risponde), chiudi Fusion, riaprilo, rilancia lo script con le stesse cartelle e rispondi **Sì** a «Riprendere la prova interrotta?». Per il giro ti consiglio `SolidifyWatch.ps1 -StallSeconds 120` in una finestra PowerShell a parte (la prova più lenta del giro 9 durava 47 s).

## Cosa mi devi rimandare
Da `C:\\Users\\<tu>\\SolidifyProbe\\`: `fusion_report.md`, `fusion_report.json` e `fusion_progress.jsonl`, in una cartella `report10/` del clone: `git add report10`, `git commit -m "report: fusion 10"`, `git push origin last-rev` (push normale, senza forza).

## Cosa contiene il kit
- **Posti**: tutti i posti `c-chain` di `__ours` (non un campione). Ogni posto ha il suo numero (`@E12` nella riga `why` del rapporto): è lo stesso del giro 9 per lo stesso spigolo dell'originale, così il prima e il dopo sono sugli stessi posti; un posto del giro 9 resta nel kit anche se ora il nostro file lo scrive in un altro modo (una catena che il programma scrive come uno spigolo solo è il successo da vedere).
- **Prove**: smusso 0,2 mm sulla catena tangente, smusso 0,2 mm sul solo spigolo e raccordo 1 mm, nello stesso posto del giro 9. Niente Premi/Tira, niente batteria. Il raccordo è saltato (`skipped`) dove i due smussi sono falliti, lo spigolo è più corto del raggio e l'angolo è vivo: nel giro 9 erano 14 dei 16 blocchi del raccordo, a costo di 25 raccordi riusciti su 1.196.
- **Rilievo**: `census`, `physical` e `roundtrip` su ogni file; `chains` (le catene tangenti come le vede Fusion) su {nchains} file ({chains_parts}).
- Il rapporto si legge con `scripts/kit10/an10.py fusion_report.json` (e `--before` per il confronto col giro 9 o con un altro giro di questo kit).
"""


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    i = sub.add_parser("intermediate", help="the kit 10a: the survey of every file of the kit 9, the ladder and the battery v2")
    i.add_argument("outdir")
    i.add_argument("--baseline", default=BASELINE, help="the kit 9 (default: the kit of the round 9)")
    b = sub.add_parser("build")
    b.add_argument("outdir")
    b.add_argument("bin_default")
    b.add_argument("--parts")
    b.add_argument("--chains-parts")
    b.add_argument("--with-originals", action="store_true", help="also the CAD original of each part, as a control (default: ours only)")
    b.add_argument("--baseline", default=BASELINE, help="the kit whose place ids are kept (default: the kit 9)")
    a = ap.parse_args()
    (intermediate if a.cmd == "intermediate" else build)(a)


if __name__ == "__main__":
    main()
