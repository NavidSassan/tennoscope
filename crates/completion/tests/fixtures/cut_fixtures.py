"""Cut F4's parity fixtures from a TennoScope DB copy and the WFCD catalog.

    python3 -I cut_fixtures.py NAVID_SCRIPTS DB CATALOG NAVID_OUT OUT_DIR

NAVID_SCRIPTS holds Navid's tennoscope.py (read-only reference); NAVID_OUT holds sets.txt and
sets-all.txt, his outputs on the same DB and catalog. Writes to OUT_DIR:

- fixture-catalog.json: every catalog item with any part held, under sets.py's rule or F4's
  (which also counts Dojo blueprints outside /Lotus/Types/Recipes/ and ingredient weapons),
  plus the equipment those use as ingredients. Only the fields F4 reads; no descriptions, drops or wiki-derived fields.
- fixture-inventory.json: the inventory rows those items reference (item_id, category, quantity,
  mastered). No names: the catalog names everything.
- expected-sets.json: sets.txt and sets-all.txt parsed into rows.

Before writing, it reruns sets.py's analyze_sets on the cut and checks that it prints exactly
sets.txt and sets-all.txt, so the cut can't drop anything the golden output depends on.
"""
import contextlib
import io
import json
import os
import re
import sqlite3
import sys
import tempfile

scripts, db, catalog_path, navid_out, out_dir = sys.argv[1:6]
sys.path.insert(0, scripts)
import tennoscope as ts  # noqa: E402

ITEM_FIELDS = ("uniqueName", "name", "category", "type", "isPrime", "masterable", "vaulted",
               "buildPrice", "buildTime")
COMPONENT_FIELDS = ("uniqueName", "name", "itemCount")

catalog = ts.load_catalog(catalog_path)
con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
rows = con.execute("select item_id, category, quantity, mastered from inventory").fetchall()
con.close()
held = {}
for item_id, _, qty, _ in rows:
    held[item_id] = held.get(item_id, 0) + qty

all_cats = set().union(*ts.TYPES.values())
equipment = {i["uniqueName"] for i in catalog
             if i.get("category") in ts.DEFAULT_CATEGORIES and "uniqueName" in i}


def is_part(uid):
    return uid.startswith(ts.RECIPE_PREFIX) or uid.endswith("Blueprint") or uid in equipment


def started(item):
    """Any part held under either rule: a recipe or blueprint part (built, as a blueprint, or
    at 0), or an ingredient weapon (F4's part progress)."""
    for c in item.get("components") or []:
        uid = c.get("uniqueName", "")
        if uid in equipment and held.get(uid, 0) > 0:
            return True
        if not (uid.startswith(ts.RECIPE_PREFIX) or uid.endswith("Blueprint")):
            continue
        if uid in held or ts.part_key(uid) in held:
            return True
    return False


cut = [i for i in catalog
       if i.get("category") in all_cats and i.get("components") and "uniqueName" in i
       and (started(i) or i["uniqueName"] in held)]
keep = {i["uniqueName"] for i in cut}
for i in list(cut):
    for c in i["components"]:
        if c.get("uniqueName") in equipment and c["uniqueName"] not in keep:
            keep.add(c["uniqueName"])
            cut.append(next(x for x in catalog if x.get("uniqueName") == c["uniqueName"]))
order = {i["uniqueName"]: n for n, i in enumerate(catalog) if "uniqueName" in i}
cut.sort(key=lambda i: order[i["uniqueName"]])


def slim(item):
    out = {k: item[k] for k in ITEM_FIELDS if k in item}
    if item.get("components"):
        out["components"] = [{k: c[k] for k in COMPONENT_FIELDS if k in c}
                             for c in item["components"]]
    return out


slim_catalog = [slim(i) for i in cut]
referenced = set(keep)
for i in slim_catalog:
    for c in i.get("components", []):
        referenced.add(c["uniqueName"])
        referenced.add(ts.part_key(c["uniqueName"]))
inv_rows = sorted(r for r in rows if r[0] in referenced)

# Self-check: sets.py on the cut prints exactly the golden text.
with tempfile.TemporaryDirectory() as tmp:
    cut_db = os.path.join(tmp, "cut.sqlite3")
    c2 = sqlite3.connect(cut_db)
    c2.execute("create table inventory (item_id text, name text, category text, quantity int, "
               "mastered int)")
    c2.executemany("insert into inventory values (?, '', ?, ?, ?)", inv_rows)
    c2.commit()
    c2.close()
    cut_cat = os.path.join(tmp, "cat.json")
    with open(cut_cat, "w") as f:
        json.dump({"catalog": slim_catalog}, f)
    for flags, golden in ((["--foundry", "/nonexistent"], "sets.txt"),
                          (["--foundry", "/nonexistent", "--all"], "sets-all.txt")):
        buf = io.StringIO()
        argv = sys.argv
        sys.argv = ["sets.py", "--db", cut_db, "--catalog", cut_cat, *flags]
        try:
            with contextlib.redirect_stdout(buf):
                src = open(os.path.join(scripts, "sets.py")).read()
                exec(compile(src, "sets.py", "exec"), {"__name__": "__main__"})
        finally:
            sys.argv = argv
        want = open(os.path.join(navid_out, golden)).read()
        if buf.getvalue() != want:
            sys.exit(f"cut does not reproduce {golden}")


def parse(text):
    lines = text.splitlines()
    cols = [m.start() for m in re.finditer(r"\S+(?: \S+)*", lines[0])]
    out = []
    for line in lines[1:]:
        cells = [line[a:b].strip() if b else line[a:].strip()
                 for a, b in zip(cols, cols[1:] + [None])]
        parts, name, category, vaulted, status, missing, lacking = cells
        out.append({"parts": parts, "name": name, "type": category, "vaulted": vaulted == "vaulted",
                    "status": status, "missing_parts": [] if missing == "-" else missing.split(", "),
                    "missing_ingredients": [] if lacking == "-" else lacking.split(", ")})
    return out


expected = {name: parse(open(os.path.join(navid_out, name)).read())
            for name in ("sets.txt", "sets-all.txt")}
os.makedirs(out_dir, exist_ok=True)
for name, doc in (("fixture-catalog.json", {"catalog": slim_catalog}),
                  ("fixture-inventory.json", [list(r) for r in inv_rows]),
                  ("expected-sets.json", expected)):
    with open(os.path.join(out_dir, name), "w") as f:
        json.dump(doc, f, separators=(",", ":") if name.startswith("fixture") else None,
                  indent=None if name.startswith("fixture") else 1)
        f.write("\n")
print(f"{len(slim_catalog)} items, {len(inv_rows)} inventory rows")
