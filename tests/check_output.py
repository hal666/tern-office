#!/usr/bin/env python3
"""Renders documents with the native binary and checks what Tern would receive.

For every part of every rendered file:
  - nodes are well-formed (`k` string, `p` object, `c` list of nodes);
  - `el` tags are ones Tern draws, `attrs` keys are on Tern's allowlist;
  - every class an `el` carries is defined by office.css / chrome.css (no silent no-op class);
  - every image node's `src` is listed in the part's `images` and exists on disk;
  - parts stay below the node budget.

The bundled BIFF8 fixture must also render its sheet tabs, addressed values and merged cell.
Usage: python tests/check_output.py [FILE...]   (default: tests/fixtures/*.docx|*.xlsx|*.xls)
Uses bin/windows/office-preview.exe from this repository.
"""

import json
import pathlib
import re
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
RENDERER = ROOT / "bin" / "windows" / "office-preview.exe"
XLS_SAMPLE = ROOT / "tests" / "fixtures" / "sample.xls"
TAGS = set(
    "div span p section header footer nav aside main article figure blockquote ul ol li dl dt dd "
    "h1 h2 h3 h4 pre code kbd strong b em i del mark hr table thead tbody tr th td label button form".split()
)
ATTR = re.compile(r"^(colspan|rowspan|role|aria-labelledby|(data|aria)-[a-z0-9_-]+)$")
KINDS = {"el", "image", "math", "text", "col", "row"}
MAX_NODES = 8000


def defined_classes() -> set[str]:
    css = (ROOT / "office.css").read_text(encoding="utf-8") + (ROOT / "chrome.css").read_text(encoding="utf-8")
    return set(re.findall(r"\.([A-Za-z_][\w-]*)", css))


def check_node(node, where: str, classes: set[str], images: set[str], errors: list[str], count: list[int], cells=None):
    count[0] += 1
    if not isinstance(node, dict) or not isinstance(node.get("k"), str):
        errors.append(f"{where}: not a node: {str(node)[:80]}")
        return
    k = node["k"]
    p = node.get("p", {})
    if not isinstance(p, dict):
        errors.append(f"{where}: props not an object")
        return
    if k not in KINDS:
        errors.append(f"{where}: unexpected kind {k}")
    if k == "el":
        tag = p.get("tag")
        if cells is not None and re.fullmatch(r"\d+:\d+", str(p.get("key", ""))):
            cells[p["key"]] = node
        if tag not in TAGS:
            errors.append(f"{where}: el tag {tag!r} is not drawn by Tern")
        for a in (p.get("attrs") or {}):
            if not ATTR.match(a):
                errors.append(f"{where}: attr {a!r} is not allowed")
        for c in str(p.get("class", "")).split():
            if c not in classes:
                errors.append(f"{where}: class {c!r} is not defined in office.css")
        if "text" in p and not isinstance(p["text"], str):
            errors.append(f"{where}: text is not a string")
    if k == "image":
        src = p.get("src")
        if src not in images:
            errors.append(f"{where}: image src {src!r} not listed in part images")
    if k == "math" and not isinstance(p.get("text"), str):
        errors.append(f"{where}: math without text")
    children = node.get("c", [])
    if not isinstance(children, list):
        errors.append(f"{where}: children not a list")
        return
    for i, c in enumerate(children):
        check_node(c, f"{where}.{i}", classes, images, errors, count, cells)


def visible_text(node):
    return node.get("p", {}).get("text", "") + "".join(visible_text(c) for c in node.get("c", []))


def check_sample_xls(sheets, cells_by_sheet) -> list[str]:
    errors = []
    names = [s["name"] for s in sheets]
    if names != ["潮汐记录", "航标 Notes", "空白页"]:
        return [f"sample.xls: incorrect worksheet tabs: {names!r}"]
    for s in sheets:
        if s["state"] != "visible" or not s["parts"]:
            errors.append(f"sample.xls: sheet {s['name']!r} cannot be opened as a visible tab")

    def cell(sheet, address):
        return cells_by_sheet.get(sheet, {}).get(address, {})

    # Keys are the one-based row:column addresses used by Tern for cell selection.
    for sheet, address, want in (
        ("潮汐记录", "3:2", "海岬观测站"), ("潮汐记录", "4:3", "17.25"),
        ("潮汐记录", "4:4", "FALSE"), ("潮汐记录", "6:2", "潮位"),
        ("潮汐记录", "8:5", "-3.5"), ("航标 Notes", "4:3", "North pier · 北堤"),
    ):
        actual = visible_text(cell(sheet, address))
        if actual != want:
            errors.append(f"sample.xls/{sheet} [{address}]: expected {want!r}, got {actual!r}")
    date = visible_text(cell("潮汐记录", "4:5"))
    if not re.fullmatch(r"2024[-/]0?2[-/]29", date):
        errors.append(f"sample.xls/潮汐记录 [4:5]: expected leap day 2024, got {date!r}")
    span = cell("潮汐记录", "6:2").get("p", {}).get("class", "").split()
    if not {"gs2", "gr2"}.issubset(span):
        errors.append("sample.xls/潮汐记录: B6 must span B6:C7")
    if any(visible_text(n) for n in cells_by_sheet.get("空白页", {}).values()):
        errors.append("sample.xls/空白页: the empty worksheet contains data from another sheet")
    return errors


def check(path: pathlib.Path, cache: str, classes: set[str]) -> list[str]:
    t0 = time.monotonic()
    r = subprocess.run([RENDERER, "render", path, "--cache", cache], capture_output=True, encoding="utf-8")
    took = time.monotonic() - t0
    try:
        out = json.loads(r.stdout)
    except json.JSONDecodeError:
        return [f"{path.name}: no JSON on stdout (status {r.returncode}): {r.stderr[-400:]}"]
    if not out.get("ok"):
        return [f"{path.name}: render failed: {out.get('error')}"]
    if r.returncode:
        return [f"{path.name}: renderer exited with status {r.returncode}"]
    meta = out["meta"]
    ext = path.suffix.lower().lstrip(".")
    expected_kind = {"docx": "docx", "xlsx": "xlsx", "xls": "xlsx"}.get(ext)
    if expected_kind and meta["kind"] != expected_kind:
        return [f"{path.name}: expected {expected_kind}, got {meta['kind']}"]
    d = pathlib.Path(out["dir"])
    if meta["kind"] == "docx":
        parts = [(None, p["file"]) for p in meta["parts"]]
    else:
        parts = [(s["name"], p["file"]) for s in meta["sheets"] for p in s["parts"]]
    errors: list[str] = []
    if not parts:
        errors.append(f"{path.name}: no parts")
    total = 0
    sample_cells = {} if path.resolve() == XLS_SAMPLE else None
    for sheet, f in parts:
        doc = json.loads((d / f"{f}.json").read_text(encoding="utf-8"))
        images = {i["file"] for i in doc.get("images", [])}
        for i in images:
            if not (d / i).is_file():
                errors.append(f"{path.name}/{f}: missing image file {i}")
        count = [0]
        cells = sample_cells.setdefault(sheet, {}) if sample_cells is not None else None
        check_node(doc["node"], f"{path.name}/{f}", classes, images, errors, count, cells)
        total += count[0]
        if count[0] > MAX_NODES:
            errors.append(f"{path.name}/{f}: {count[0]} nodes (budget {MAX_NODES})")
    if sample_cells is not None and not errors:
        errors.extend(check_sample_xls(meta["sheets"], sample_cells))
    print(f"{'ok' if not errors else 'FAIL':4} {path.name}: {meta['kind']}, {len(parts)} parts, {total} nodes, {took:.2f}s")
    return errors


def main() -> int:
    files = [pathlib.Path(a) for a in sys.argv[1:]] or sorted(
        p for p in (ROOT / "tests" / "fixtures").glob("*") if p.suffix in (".docx", ".xlsx", ".xls")
    )
    if not files:
        print("no input files")
        return 1
    if not RENDERER.is_file():
        print(f"missing renderer: {RENDERER}", file=sys.stderr)
        return 1
    classes = defined_classes()
    errors: list[str] = []
    with tempfile.TemporaryDirectory() as cache:
        for f in files:
            errors += check(f, cache, classes)
    for e in errors[:60]:
        print("  " + e)
    if len(errors) > 60:
        print(f"  … {len(errors) - 60} more")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
