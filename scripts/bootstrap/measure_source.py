"""Measure handwritten compiler sources without compiling or expanding them."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess
import tomllib


GENERATED = {"locale_names.eidos", "zone_names.eidos"}
LEXICAL = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*')
READER = re.compile(
    r"^(?:pub )?\w+ :: [^{}\n]+ \{\s*\(([\w.]+)\(([\w\s,]+)\)\)\s*=>\s*(\w+),?\s*\}",
    re.MULTILINE,
)
PATTERNS = {
    "discarded_try_map": r"\b_\s*:=\s*Array\.tryMap\(",
    "try_for_each": r"\bArray\.tryForEach\(",
    "try_fold2": r"\bArray\.tryFold2\(",
    "zip": r"\bArray\.zip\(",
    "to_result": r"\bOption\.toResult\(",
    "lazy_errors": r"\bOption\.toResultElse\(",
    "derive": r"@derive\(",
    "eval": r"@eval\(",
    "macro_definitions": r"::\s*macro\b",
    "form_filters": r"\bfilter\(\s*(\w+) => Tree\.form\(\1\) == Tree\.\w+,\s*Tree\.parts\(",
}


def measure(paths):
    counts = Counter()
    for path in sorted(set(paths)):
        source = path.read_text(encoding="utf-8-sig")
        lines = source.splitlines()
        counts.update(files=1, lines=len(lines))
        if path.name in GENERATED:
            counts.update(generated_lines=len(lines))
            continue
        code = [s for s in lines if s.strip() and not s.lstrip().startswith("//")]
        counts.update(code_lines=len(code), nonwhite=sum(len("".join(s.split())) for s in code))
        # This is a spelling inventory, not a count of resolved calls.
        text = LEXICAL.sub(lambda m: '""' if m[0].startswith('"') else "", source)
        for name, pattern in PATTERNS.items():
            counts[name] += len(re.findall(pattern, text))
        for match in READER.finditer(text):
            fields = [s.strip() for s in match[2].split(",")]
            if [s for s in fields if s != "_"] == [match[3]]:
                counts["readers"] += 1
                counts["reader_lines"] += len(match[0].splitlines())
                counts["wide_readers"] += len(fields) >= 5
    return dict(counts)


def compiler_sources(root):
    compiler = root / "compiler"
    manifest = tomllib.loads((compiler / "Eidos.toml").read_text(encoding="utf8"))
    entries = [manifest["package"]["entry"], *manifest["modules"].values()]
    return sorted({compiler / entry for entry in entries})


def call_counts(paths, compiler):
    """Count direct named calls in the surface tree, before name resolution."""
    counts = Counter(named_calls=0, qualified_calls=0, prefix_chars=0, method_calls=0,
                     imports=0, import_chars=0)
    for path in sorted(set(paths)):
        if path.name in GENERATED:
            continue
        tree = subprocess.check_output([compiler, "parse", path], timeout=60).decode()
        # A printed string literal may itself contain the text of a syntax tree.
        nodes = re.compile(r'"(?:\\.|[^"\\])*"|\(Call \d+ \d+ "" \(Variable \d+ \d+ "([^"]+)"'
                           r'|\(MethodCall |\(Import (\d+) (\d+) ')
        source = path.read_bytes()
        for item in nodes.finditer(tree):
            if item[1]:
                prefix, _, leaf = item[1].rpartition(".")
                if leaf[0].islower():
                    counts["named_calls"] += 1
                    if prefix:
                        counts["qualified_calls"] += 1
                        counts["prefix_chars"] += len(prefix) + 1
            elif item[2]:
                counts["imports"] += 1
                text = source[int(item[2]):int(item[3])].decode()
                counts["import_chars"] += len("".join(text.split()))
            elif item[0].startswith("(MethodCall"):
                counts["method_calls"] += 1
    return dict(counts)


def report(root, compiler=None):
    rust = measure((root / "src").rglob("*.rs"))
    result = {
        "compiler": measure(compiler_sources(root)),
        "stdlib": measure((root / "stdlib").rglob("*.eidos")),
    }
    if rust:
        result["rust_seed"] = {key: rust[key] for key in ("files", "lines", "code_lines", "nonwhite")}
    if compiler:
        result["compiler"].update(call_counts(compiler_sources(root), compiler))
    return result


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path, nargs="?", default=Path(__file__).resolve().parents[2])
    cli.add_argument("--compiler", type=Path, help="also count call prefixes in the parsed source")
    args = cli.parse_args()
    print(json.dumps(report(args.root, args.compiler), indent=2, sort_keys=True))
