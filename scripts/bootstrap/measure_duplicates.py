"""Rank repeated Eidos function bodies and count common array operations.

This is a lexical review aid. A match alone does not establish compatible
types, effects or invariants. The token counts exclude function signatures.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re

from measure_source import GENERATED, LEXICAL, compiler_sources


IDIOMS = {
    "concat": r"\bfold\(\s*Array\.append\s*,",
    "membership": (r'\bArray\.any\(\s*(\w+)\s*=>\s*'
                   r'(?:\1\s*==\s*(?:\w+(?:\.\w+\(\w+\))?|"")|\w+\s*==\s*\1)\s*,'),
    "indexed": r"\bArray\.mapIndexed\(\s*fn\((\w+),\s*(\w+)\)\s*\{\s*\(\1,\s*\2\)\s*\}\s*,",
    "indices": r"\bArray\.mapIndexed\(\s*fn\((\w+),\s*\w+\)\s*\{\s*\1\s*\}\s*,",
    "set": r"\bfold\(\s*Set\.insert\s*,\s*Set\.empty\(\)\s*,",
}
DECL = re.compile(r"^(?:(?:pub )?(\w+)\s*::|impl\b|@)", re.M)
TOKEN = re.compile(r'"(?:\\.|[^"\\])*"|\w+|::|:=|=>|->|==|!=|<=|>=|<-|&&|\|\||\S')


def normalized(name, body):
    # Each top-level match arm has its own bindings. Only rename simple
    # parameters. Preserve patterns, literal values, and qualified names.
    depth = 0
    names = {}
    for i, token in enumerate(body):
        if depth == 0 and token == "(" and (i == 0 or body[i - 1] == ","):
            names = {name: "$self"}
            for j in range(i + 1, len(body), 2):
                arg = body[j]
                if arg == ")":
                    break
                if arg not in {"true", "false"} and re.fullmatch(r"[a-z]\w*", arg):
                    names[arg] = "$" + str(j - i)
                elif arg not in {"_", "true", "false"}:
                    break
                if j + 1 == len(body) or body[j + 1] != ",":
                    break
        yield token if i and body[i - 1] == "." else names.get(token, token)
        depth += (token in {"(", "[", "{"}) - (token in {")", "]", "}"})


def bodies(source):
    # Compare complete, braced functions. Keep literal values and calls
    # intact, allowing a recursive function and its simple parameters to vary.
    source = LEXICAL.sub(lambda m: "" if m[0].startswith("//") else m[0], source)
    declarations = list(DECL.finditer(source))
    for index, decl in enumerate(declarations):
        if not decl[1]:
            continue
        end = declarations[index + 1].start() if index + 1 < len(declarations) else len(source)
        tokens = TOKEN.findall(source, decl.end(), end)
        if not tokens or tokens[0] in {"union", "protocol", "module"} or tokens[-1] != "}":
            continue
        # Skip effect rows in signatures such as a ->{IO} b.
        start = next((i for i, t in enumerate(tokens) if t == "{" and tokens[i-1] != "->"), None)
        if start is None:
            continue
        key = tuple(normalized(decl[1], tokens[start + 1:-1]))
        yield decl[1], source.count("\n", 0, decl.start()) + 1, key


def report(root, minimum=24):
    groups = defaultdict(list)
    idioms = {name: defaultdict(list) for name in IDIOMS}
    for path in compiler_sources(root):
        if path.name in GENERATED:
            continue
        file = path.relative_to(root).as_posix()
        source = path.read_text(encoding="utf-8-sig")
        for name, line, key in bodies(source):
            if len(key) >= minimum:
                groups[key].append({"file": file, "line": line, "name": name})
        text = LEXICAL.sub(lambda m: '""' if m[0].startswith('"') else "", source)
        for name, pattern in IDIOMS.items():
            for match in re.finditer(pattern, text):
                idioms[name][file].append(text.count("\n", 0, match.start()) + 1)
    matches = [
        {"tokens": len(key), "repeated_tokens": len(key) * (len(sites) - 1), "sites": sites}
        for key, sites in groups.items() if len({site["file"] for site in sites}) > 1
    ]
    return {
        "bodies": sorted(matches, key=lambda g: -g["repeated_tokens"]),
        "idioms": {name: {"count": sum(map(len, sites.values())), "files": len(sites), "locations": sites}
                   for name, sites in idioms.items()},
    }


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path, nargs="?", default=Path(__file__).resolve().parents[2])
    cli.add_argument("--min-tokens", type=int, default=24)
    args = cli.parse_args()
    print(json.dumps(report(args.root, args.min_tokens), indent=2))
