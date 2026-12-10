#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Second half of the kit 9 builder: the config.json (the profile `full` of kit_targets.py, the battery on the chosen parts), the checks (the probe validates the config,
`check-edges` finds 0 bad targets, the kit is at most 150 MB), the estimate and the three texts: INFO.txt, KIT.md and msg.txt. usage: finish_kit9.py OUTDIR [--max-mb 150] [--number 11] [--date 1/12/2026]"""
import argparse
import collections
import glob
import json
import os
import subprocess
import sys

R = os.environ.get("KIT9_ROOT", "/tmp/solidify-work")
HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
PY, VALIDATE = sys.executable, R + "/bin/validate"
sys.path.insert(0, os.path.join(SCRIPTS, "fusion", "SolidifyProbe"))
sys.path.insert(0, HERE)
import probe_logic as pl  # noqa: E402
import build_kit9 as bk  # noqa: E402  (the lists of parts)

BASE = {"input_dir": "", "output_dir": "", "show_progress": True, "time_limit_s": 1800, "chamfer_mm": [0.2], "fillet_mm": [1], "min_edge_mm": 2.0, "min_angle_deg": 20.0, "slow_s": 10,
        "op_budget_s": 240, "resume": None, "fillet_skip_after_chamfer_fail": True, "battery_v2": True, "chains_limit_s": 300}  # the probe 1.5: seconds per file and operation, the rule of the fillet, the new calls
GROUPS = {"a": "i difetti noti (giri 7 e 8) e un pezzo con un tubo", "e": "il resto delle parti del censimento dei giri 7 e 8", "f": "la maglia fine di un pezzo dove i tubi tolgono il 63% delle facce", "y": "i pezzi dove Fusion si è bloccato sui raccordi di catene di corde"}


def counts(kit):
    """{file: (face targets, edge targets, bytes, faces of the STEP file)}"""
    out = {}
    for path in sorted(glob.glob(kit + "/*.step")):
        name = os.path.basename(path)
        with open("%s/targets/%s.json" % (kit, name[:-5]), encoding="utf-8") as f:
            d = json.load(f)
        with open(path, "rb") as f:
            n = f.read().count(b"ADVANCED_FACE(")
        out[name] = (len(d["faces"]), len(d["edges"]), os.path.getsize(path), n)
    return out


def estimate(files, config):
    """Seconds: the numbers of the probe 1.4 and of the rounds 7 and 8 (a Press/Pull test with its undo 0.76 s, three edge tests 1.2 s, a survey 40 s and the fidelity 60 s more, the battery
    240 s a file, the import and the scan 10 s and 5 s per 1000 faces); a big file (more than 3000 faces) three times the survey and the battery."""
    total = 0.0
    for name, (nf, ne, size, nfaces) in files.items():
        cfg = pl.config_for_file(config, name)
        big = 3 if nfaces > 3000 else 1
        total += 10 + 5.0 * nfaces / 1000 + nf * len(cfg["pull_mm"]) * 0.76 + ne * 1.2 + big * (40 + (60 if cfg["pair"] else 0)) + big * (240 if cfg["battery"] else 0)
    return total


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--max-mb", type=float, default=150)
    ap.add_argument("--number", type=int, default=11, help="the number of the kit: its texts and the name of the report folder")
    ap.add_argument("--date", default="1/12/2026", help="the day of the kit, as written in KIT.md")
    a = ap.parse_args()
    out, kit = os.path.abspath(a.outdir), os.path.abspath(a.outdir) + "/kit"
    with open(out + "/info.json", encoding="utf-8") as f:
        info = json.load(f)
    dropped = []
    files = counts(kit)
    while sum(v[2] for v in files.values()) > a.max_mb * 1e6:  # the variants of the biggest files go first
        name = max((n for n in files if n.split("__")[-1][:-5] in (bk.SIDE2, bk.SIDE3)), key=lambda n: files[n][2])
        os.rename(kit + "/" + name, out + "/dropped-" + name)
        os.rename(kit + "/targets/" + name[:-5] + ".json", out + "/dropped-" + name[:-5] + ".json")
        dropped.append(name)
        files = counts(kit)
    with open(kit + "/config.json", "w", encoding="utf-8") as f:
        json.dump(BASE, f, indent=4)
    parts = ",".join(sorted(bk.BATTERY_PARTS))
    subprocess.run([PY, SCRIPTS + "/kit_targets.py", "config", kit, "--profile", "full", "--battery-parts", parts], check=True)
    with open(kit + "/config.json", encoding="utf-8") as f:
        cj = json.load(f)
    cj.pop("slow_max", None)
    cj.update({k: v for k, v in BASE.items() if k in ("op_budget_s", "fillet_skip_after_chamfer_fail", "battery_v2", "chains_limit_s")})
    for c in [cj] + list((cj.get("files") or {}).values()):
        if "battery" in c:
            c["battery"] = [b for b in c["battery"] if b != "move_face"]
    with open(kit + "/config.json", "w", encoding="utf-8") as f:
        json.dump(cj, f, indent=4)
    config, warnings = pl.load_config(kit + "/config.json")
    assert not warnings, warnings
    if subprocess.run([VALIDATE, PY, SCRIPTS + "/kit_targets.py", "check-edges", kit], stdout=open(out + "/check-edges.out", "w")).returncode:
        sys.exit("check-edges: a bad target (see %s/check-edges.out)" % out)
    check = open(out + "/check-edges.out").read().strip().splitlines()[-1]
    paired = sum(1 for n in files if pl.config_for_file(config, n)["pair"])
    seconds = estimate(files, config)
    sizes = sum(v[2] for v in files.values()) / 1e6
    by_group = collections.defaultdict(lambda: collections.Counter())
    by_variant = collections.Counter()
    for n, v in files.items():
        by_group[n[0]]["files"] += 1
        by_group[n[0]]["parts"] += n.endswith("__original.step")
        by_group[n[0]]["faces"] += v[0]
        by_group[n[0]]["edges"] += v[1]
        by_variant[n.split("__")[-1][:-5]] += 1
    tests = sum(v[0] * len(pl.config_for_file(config, n)["pull_mm"]) + v[1] * 3 for n, v in files.items())
    battery = sorted({n.split("__")[0][2:] for n in files if pl.config_for_file(config, n)["battery"]})
    nfiles, nparts, nf, ne = len(files), by_variant["original"], sum(v[0] for v in files.values()), sum(v[1] for v in files.values())
    h = seconds / 3600
    with open(out + "/INFO.txt", "w", encoding="utf-8") as f:
        f.write("kit %d: %d STEP files (%s), %d parts, %.1f MB\n" % (a.number, nfiles, ", ".join("%s %d" % kv for kv in sorted(by_variant.items())), nparts, sizes))
        f.write("targets: %d faces (x%d Press/Pull) and %d edges (x3 tests); %d tests of targets; %d files paired with their original; battery on %d parts\n" % (nf, len(config["pull_mm"]), ne, tests, paired, len(battery)))
        for g in sorted(by_group):
            c = by_group[g]
            f.write("group %s-: %d files, %d parts, %d face targets, %d edge targets\n" % (g, c["files"], c["parts"], c["faces"], c["edges"]))
        f.write("estimate: %.1f h (range %.1f-%.1f h with the blocks); %s\n" % (h, 0.7 * h, 1.6 * h + 1.5, check))
        f.write("battery parts: %s\nleft out of the kit (more than %d faces): %s\ndropped for the size: %s\n" % (", ".join(battery), bk.MAX_FACES_OURS, ", ".join(info["left_out"]) or "-", ", ".join(dropped) or "-"))
        f.write(NOTES.format(left=", ".join(info["left_out"]) or "none", maxf=bk.MAX_FACES_OURS, edges=bk.MAX_EDGES))
        f.write("variants kept per part: " + "; ".join("%s: %s" % (n, "+".join(v["sides"])) for n, v in sorted(info["parts"].items())) + "\n")
    lo, hi = max(1, round(0.7 * h)), round(1.6 * h + 1.5)
    nur, ble = by_variant[bk.SIDE2], by_variant[bk.SIDE3]
    with open(out + "/KIT.md", "w", encoding="utf-8") as f:
        f.write(KIT_MD.format(number=a.number, date=a.date, maxf=bk.MAX_FACES_OURS, left=", ".join(info["left_out"]) or "nessuno", nfiles=nfiles, nparts=nparts, nf=nf, ne=ne, tests=tests, lo=lo, hi=hi, h="%.1f" % h, mb="%.0f" % sizes, nur=nur, ble=ble, paired=paired, nbat=len(battery), battery=", ".join(battery),
                              ga=by_group["a"]["parts"], ge=by_group["e"]["parts"], gf=by_group["f"]["parts"], gy=by_group["y"]["parts"]))
    with open(out + "/msg.txt", "w", encoding="utf-8") as f:
        f.write(MSG.format(number=a.number, nfiles=nfiles, nparts=nparts, nf=nf, ne=ne, nbat=len(battery)))
    print(open(out + "/INFO.txt").read())


NOTES = """notes: (1) the class S/Xs/Xb/F of a face is that of OUR normal file; a variant gets the face at the same point. The B-spline faces of a variant (area 0.5 mm2 or more, at most 20 per part) are strata of their own, bs-nurbs and bs-blends.
(2) a part whose normal file has more than {edges} faces has no edge census (its edges are 4 at random, the probe's own sample) and its faces are the B-spline places only.
(3) left out of the kit: the parts of more than {maxf} faces ({left}) and the beds (`BED`); a part has the variants `--nurbs` and `--blends` only if it is in `VARIANT_PARTS`.
(4) the draws are per part (the seed is a hash of the part), and the c-chain stratum is not drawn at all: EVERY c-chain place of a part is a target (the question of the week); the other strata are drawn (6 a-line, 6 b-arc, 12 d-spline, 10 e-blend, 8 f-other; three times more in the parts of the group a-).
(5) the fillet of 1 mm on two edges of part-22 (blocked Fusion at every round, 110 to 160 s and a restart by hand each) is left out.
(6) time_limit_s and survey_limit_s are 1800 s per file; the probe 1.5 spends at most 240 s per file and operation (op_budget_s) and skips the fillet where both chamfers failed on a short sharp edge (fillet_skip_after_chamfer_fail).
"""

MSG = ("chore: add the kit {number}, the big kit for the Fusion probe 1.6, to this temporary review branch: {nparts} parts with the CAD original, our file made by the program of the end of the day "
       "of the 1st of December (the recognition of the fans of facets, the ring of the cone as a circle, the fit budget) and, where they differ, the same part with `--nurbs` and `--blends`, "
       "{nfiles} STEP files in all, every one with the survey (the types that Fusion gives our faces, the tangent chains as Fusion sees them, volume, area and inertia, the fidelity measured "
       "by Fusion against the original, the round trip, sections and projection), {nf} faces tried with Press/Pull of 0.1 and 1 mm in both directions and {ne} edges with the chamfer of "
       "0.2 mm, the fillet of 1 mm and the chamfer on the edge alone (every place of a chain of every part is a target), each target at the same place in every file of its part, and the "
       "battery of operations (shell, draft, split, hole, scale, mirror, combine) on {nbat} parts; the instructions are in `KIT.md`, the reports are not kept in this branch")

KIT_MD = """# Kit {number} per Fusion ({date}): il kit grosso, con tutte le correzioni di oggi

Il tuo tempo: circa 5 minuti di preparazione; poi l'attesa è senza intervento, stimata in **{lo}-{hi} ore** (centrale {h}; {nfiles} file, {nparts} parti; il tempo vero dipende soprattutto da quanti blocchi ci sono). Questo ramo (`last-rev`) è temporaneo: è l'ultimo `sw-dev` più un solo commit con il kit; i rapporti vecchi non ci sono più (li hai nel tuo clone). **Il ramo è stato riscritto: ripeti il punto 1 anche se lo avevi già scaricato.**

## Cosa fare
1. Nel tuo clone: `git fetch origin` e `git switch -C last-rev origin/last-rev`.
2. **Prima di lanciare**: svuota la cartella `C:\\Users\\<tu>\\SolidifyProbe\\`. Se all'avvio lo script ti chiede «Riprendere la prova interrotta?» e non ti aspettavi un blocco, rispondi **No**.
3. In Fusion: Utilità > Script e componenti aggiuntivi > Script, cartella `scripts\\fusion\\SolidifyProbe` del clone > Esegui. Quando chiede la cartella, scegli `kit`. Le impostazioni sono in `kit\\config.json` e gli elenchi di facce e spigoli da provare, uno per file, in `kit\\targets\\`. La versione dello script è la **1.6** (se la finestra dice 1.5 o meno, la copia che gira non è quella del clone aggiornato).
4. Disattiva la sospensione e il blocco dello schermo del PC; non usare Fusion finché non compare la finestra col riassunto. I file vanno in ordine alfabetico: prima il gruppo `a-`, poi `e-` e `f-`, per ultimo `y-`. Se devi fermarti prima, Annulla salva comunque il rapporto di quello che è stato fatto.
5. **Quando sembra fermo, guarda il testo della finestra di avanzamento**: cambia ogni pochi secondi anche nelle fasi lunghe («rilievo: catene…», «batteria: guscio…», «fedeltà: distanza…», «cerco il bersaglio 3 di 8»). Se il testo cambia, anche piano, **Fusion non è bloccato: aspetta**.
6. **Se Fusion è davvero bloccato** (il testo non cambia da 10 minuti e Fusion non risponde): chiudi Fusion (Gestione attività), riaprilo, rilancia lo script scegliendo le STESSE cartelle (kit e uscita) e rispondi **Sì** a «Riprendere la prova interrotta?». Riparte da dove era, segna come blocco la prova che non è tornata (solo per quel file e quel controllo) e non rifà quelle già fatte. Non tenere aperti `fusion_report.json` e `.md` mentre gira.
7. Per il giro lungo puoi lasciare acceso `SolidifyWatch.ps1 -StallSeconds 600` (in una finestra PowerShell a parte: chiude Fusion da solo se una prova resta ferma 10 minuti, e tu poi riprendi come al punto 6). **Non è mai stato provato su Windows**: se non parte, vai avanti senza.

## Cosa mi devi rimandare
Da `C:\\Users\\<tu>\\SolidifyProbe\\`: `fusion_report.md`, `fusion_report.json` e `fusion_progress.jsonl`. Copiali in una cartella `report{number}/` del clone e: `git add report{number}`, `git commit -m "report: fusion {number}"`, `git push origin last-rev` (push normale, senza forza).

## Cosa contiene il kit
**{nfiles} file STEP, {nparts} parti, {mb} MB.** Per ogni parte: `__original` (il file CAD), `__ours` (il nostro file col programma di fine giornata) e, solo dove il file è diverso dal nostro, `__nurbs` ({nur} parti: `--nurbs`) e `__blends` ({ble} parti: `--blends`), solo sulle quattro parti dove differiscono di più dal nostro (le varianti non migliorano le catene: restano opzionali, un controllo di regressione). Su ogni file: il rilievo senza operazioni (tipi di faccia e di spigolo come li vede Fusion, **le catene tangenti come le vede Fusion su TUTTI i file**: con la sonda 1.5 costa secondi, volume, area, momenti, andata e ritorno STEP, sezioni, proiezione) e, sui {paired} file che hanno il proprio originale accanto, la **fedeltà misurata da Fusion**.
- **Le prove**: {nf} facce con Premi/Tira ±0,1 e ±1 mm e {ne} spigoli con smusso 0,2 mm sulla catena tangente, smusso 0,2 mm sul solo spigolo e raccordo 1 mm (saltato dove i due smussi sono falliti su uno spigolo corto e vivo: compare come «saltata»); **ogni faccia e ogni spigolo è provato nello STESSO punto in tutti i file della parte** (il numero del punto è nella riga `why` del rapporto). **Di ogni parte sono bersagli TUTTI i posti `c-chain`** (gli spigoli di catena: la domanda della settimana, non un campione) e un campione degli altri strati. In tutto circa {tests} prove con bersaglio.
- **La batteria** (guscio, sformo, divisione di faccia, foro, scala, specchio, divisione di corpo, combina taglio/unione/intersezione) sulle parti che rappresentano le altre: {battery}; con le chiamate nuove della sonda 1.5 (guscio, sformo e foro riescono come sull'originale: verificato nel giro 10a); sposta-faccia non c'è più (non esiste in un modello parametrico).
- **Gruppi**: `a-` ({ga} parti: i difetti noti e un pezzo con un tubo), `e-` ({ge}: il resto), `f-` ({gf}: la maglia fine di un pezzo con tubi), `y-` ({gy}: `part-45` e `part-22`, dove Fusion si bloccava sui raccordi: i due raccordi che si bloccano sempre sono stati tolti). Niente piatti di stampa (ordine del manutentore: pesanti e senza interesse) e niente file grosso per ultimo.
- **Da sapere**: le facce B-spline delle varianti sono un gruppo di prove a parte (`bs-nurbs`, `bs-blends`); le classi S/Xs/Xb/F sono quelle del nostro file normale. Un pezzo troppo grosso per scegliere gli spigoli ha solo le facce B-spline delle varianti e 4 spigoli a caso (qui nessuno); i pezzi di più di {maxf} facce (nessuno: {left}) sono fuori dal kit.
- Limiti larghi (30 minuti per file, 30 per il rilievo): la durata non conta. Con la sonda 1.5 una stessa operazione usa al massimo 240 secondi per file (poi le altre uguali sono «saltate»).

## Cosa decide questo giro
- **Le catene (la domanda della settimana).** L'indicatore «posti di catena dove l'originale riesce lo smusso e il nostro file riesce» su TUTTI i posti, per parte e per tipo di spigolo: giro 9 51 su 190 (27%), giro 10 con la prima correzione 46 su 175 (26%, +10 posti sugli stessi 192, nessuno peggiorato). Qui con il programma completo di oggi (riconoscimento dei ventagli di faccette, anello del cono come cerchio, budget del fit).
- **Gli errori nuovi `ASM_INCONS_FACE`/`ASM_BODY_VERTEX_CRUMBLE`** dei 13 posti di `part-33`: dopo l'unione della catena in una curva il tappo non è più il problema ma subentra un errore di consistenza; qui si vede se col programma nuovo restano.
- **`chain_short` contro le catene di Fusion su tutti i 32 pezzi** (il rilievo costa secondi) e la fedeltà misurata da Fusion (`part-45` e `part-39` hanno la maglia aperta: sono noti).
- **Le varianti `--nurbs` e `--blends`** col programma nuovo (controllo di regressione).
- **La robustezza oltre le operazioni di base** (batteria) e i blocchi residui.
"""

if __name__ == "__main__":
    main()
