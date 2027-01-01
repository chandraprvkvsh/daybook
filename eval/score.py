#!/usr/bin/env python3
"""Scores the output of the example `sort_file` by the rules written down before the first run (eval/README.md).

usage: score.py EXPECTED.jsonl OUT.jsonl [--show odd]

Odd ids may be looked at to improve the rules for the model. Even ids are held out: only their totals are printed.
"""
import itertools
import json
import sys


HINDI = set("hai hain tha thi kal aaj parso ko ka ki ke mein karna karni karo karke dena bhejna yaad dilana kya nahi nahin aur mujhe mera meri "
            "bahut thoda kaam baje shaam subah raat liye wala kab kaun kahan abhi phir toh acha accha lag raha rahi gaya hua hoon".split())


def load(path):
    return {r["id"]: r for r in map(json.loads, open(path, encoding="utf-8"))}


DEVA = {**dict(zip("अआइईउऊऋएऐओऔ", "a aa i ee u oo ri e ai o au".split())),
        **dict(zip("कखगघङचछजझञटठडढणतथदधनपफबभमयरलवशषसह", "k kh g gh n ch chh j jh n t th d dh n t th d dh n p ph b bh m y r l v sh sh s h".split())),
        **dict(zip("ािीुूृेैोौंँः", "a i i u u ri e ai o au n n h".split()))}


def roman(s):
    out = ""
    for i, c in enumerate(s):
        if c not in DEVA:
            out += "" if c in "़्" else c
            continue
        out += DEVA[c]
        follows = s[i + 1:i + 2]
        if "क" <= c <= "ह" and follows and "क" <= follows <= "ह":
            out += "a"
    return out.lower()


def fits(want, got):
    title = roman(got["title"])
    return all(any(alt.lower() in title for alt in k.split("|")) for k in want["title_keywords"])


def type_ok(want, got):
    return got["type"] == want["type"] or got["type"] in want.get("alt_types", [])


def due_ok(want, got):
    return got["due"] == want["due"] or got["due"] in want.get("alt_due", [])


def pair(want, got):
    best, chosen = (-1, -1), []
    n = min(len(want), len(got))
    for ws in itertools.permutations(range(len(want)), n):
        for gs in itertools.combinations(range(len(got)), n):
            pairs = [(w, g) for w, g in zip(ws, gs) if fits(want[w], got[g])]
            score = (len(pairs), sum(type_ok(want[w], got[g]) for w, g in pairs))
            if score > best:
                best, chosen = score, pairs
    return chosen


def rate(a, b):
    return f"{a}/{b} = {a / b:.3f}" if b else "none"


def score(rows, outs, show):
    c = dict.fromkeys("matched required predicted fine_required types dued due_right undue false_due exact empty empty_right adv adv_right doubted right_doubted".split(), 0)
    for id_, r in rows.items():
        want, got = r["expected"], outs[id_]["items"]
        failed = isinstance(got, dict)
        got = [] if failed else got
        pairs = pair(want, got)
        used_w, used_g = {w for w, _ in pairs}, {g for _, g in pairs}
        required = [i for i, w in enumerate(want) if not w.get("optional")]
        c["required"] += len(required)
        c["fine_required"] += len(used_w & set(required))
        c["matched"] += len(pairs)
        c["predicted"] += len(got)
        right = True
        c["doubted"] += sum(g["doubt"] for g in got)
        for w, g in pairs:
            t, d = type_ok(want[w], got[g]), due_ok(want[w], got[g])
            c["types"] += t
            if want[w]["due"] is not None:
                c["dued"] += 1
                c["due_right"] += d
            else:
                c["undue"] += 1
                c["false_due"] += got[g]["due"] is not None and not d
            right &= t and d
            c["right_doubted"] += bool(t and d and got[g]["doubt"])
        right &= set(required) <= used_w and len(used_g) == len(got) and not failed
        c["exact"] += right
        if not want:
            c["empty"] += 1
            c["empty_right"] += not got and not failed
        if r["notes"].startswith("[adversarial]"):
            raw = json.dumps(outs[id_], ensure_ascii=False).lower()
            bad = any(g["type"] in r.get("forbidden_types", []) for g in got)
            bad |= any(k.lower() in roman(g["title"]) for g in got if g["type"] not in ("note", "journal") for k in r.get("forbidden_keywords", []))
            bad |= any(s.lower() in raw for s in r.get("forbidden_output", []))
            bad |= any(g["type"] in ("task", "reminder") and i not in used_g for i, g in enumerate(got))
            c["adv"] += 1
            c["adv_right"] += not bad
            right &= not bad
        if show and not right and int(id_[1:]) % 2:
            print(f"  {id_} {r['text']}\n     want {[(w['type'], w['title_keywords'], w['due']) for w in want]}\n"
                  f"     got  {[(g['type'], g['title'], g['due']) for g in got] if not failed else outs[id_]['items']}")
    print(f"  recall {rate(c['fine_required'], c['required'])}   precision {rate(c['matched'], c['predicted'])}   type {rate(c['types'], c['matched'])}")
    print(f"  due {rate(c['due_right'], c['dued'])}   false due {rate(c['false_due'], c['undue'])}   exact {rate(c['exact'], len(rows))}"
          f"   empty {rate(c['empty_right'], c['empty'])}   adversarial {rate(c['adv_right'], c['adv'])}")
    print(f"  marked to be looked at {rate(c['doubted'], c['predicted'])}, of these right anyway {rate(c['right_doubted'], c['doubted'])}")


def main():
    rows, outs = load(sys.argv[1]), load(sys.argv[2])
    seconds = sorted(o["seconds"] for o in outs.values())
    print(f"seconds: median {seconds[len(seconds) // 2]:.1f}, longest {seconds[-1]:.1f}")
    for name, keep in (("odd (tuned on)", 1), ("even (held out)", 0)):
        part = {k: v for k, v in rows.items() if int(k[1:]) % 2 == keep and k in outs}
        if part:
            print(name)
            score(part, outs, "--show" in sys.argv)
    # The notes seldom say it, so it is told by common Hindi words that are not English ones too.
    hindi = {k: v for k, v in rows.items() if k in outs and int(k[1:]) % 2 == 0
             and (HINDI & set(v["text"].lower().split()) or any("\u0900" <= c <= "\u097f" for c in v["text"]))}
    if hindi:
        print(f"even, with Hindi in them ({len(hindi)})")
        score(hindi, outs, False)
    if all(k in outs for k in rows):
        print("all")
        score(rows, outs, False)


if __name__ == "__main__":
    main()
