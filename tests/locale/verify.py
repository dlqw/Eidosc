"""Check Unicode's sample values and localized displays with no generator imports."""
import json
import re
import subprocess
import sys
from zipfile import ZipFile

root = "cldr-json-49.0.0/cldr-json/cldr-"
archive = ZipFile(sys.argv[1])
queries = []
expected = []


def load(filename):
    return json.loads(archive.read(root + filename + ".json"))


def check(tag, kind, value, answer):
    queries.append(f"{tag}\t{kind}\t{value}\n")
    expected.append(str(answer))


def samples(text):
    for example in text.split("@")[1:]:
        for item in example.split(maxsplit=1)[1].replace(" ", "").split(","):
            if not re.fullmatch(r"\d+(\.\d+)?(~\d+(\.\d+)?)?", item):
                continue  # Ellipses and compact-format examples are not plain decimals.
            low, _, high = item.partition("~")
            yield low
            if high:
                yield high


tables = [load(f"core/supplemental/{name}")["supplemental"]["plurals-type-" + kind]
          for name, kind in [("plurals", "cardinal"), ("ordinals", "ordinal")]]
parents = load("core/supplemental/parentLocales")["supplemental"]["parentLocales"]["parentLocale"]
digits = load("core/supplemental/numberingSystems")["supplemental"]["numberingSystems"]
names = ["other", "zero", "one", "two", "few", "many"]
for path in archive.namelist():
    if not (path.startswith(root + "numbers-full/main/") and path.endswith("/numbers.json")):
        continue
    tag = path.split("/")[-2]
    check(tag, 4, "", tag)
    num = json.loads(archive.read(path))["main"][tag]["numbers"]
    system = num["defaultNumberingSystem"]
    translate = str.maketrans("0123456789", digits[system]["_digits"])
    symbols = num["symbols-numberSystem-" + system]
    pattern = num["decimalFormats-numberSystem-" + system]["standard"]
    grouped = {"#,##0.###": "1,234,567", "#,##,##0.###": "12,34,567",
               "#,#0.###": "1,23,45,67"}[pattern]
    formatted = symbols["minusSign"] + grouped.replace(",", symbols["group"]) + symbols["decimal"] + "80"
    check(tag, 2, "-1234567.80", formatted.translate(translate))
    date = load(f"dates-full/main/{tag}/ca-gregorian")["main"][tag]["dates"]["calendars"]["gregorian"]
    short = date["dateFormats"]["short"]
    if isinstance(short, dict):
        short = short["_value"].replace("M", "iii")
    formatted = short.replace("yy","26").replace("y","2026").replace("MM","03").replace("M","3")
    check(tag, 3, "20260304", formatted.replace("dd","04").replace("d","4").replace("'","").translate(translate))
    for mode, rules in enumerate(tables):
        key = tag
        while key not in rules and "-" in key:
            key = parents.get(key) or key.rsplit("-", 1)[0]
        if key not in rules:
            check(tag, mode, "1", 0)
        for category, rule in rules.get(key, {}).items():
            for value in samples(rule):
                check(tag, mode, value, names.index(category.split("-")[-1]))

actual = subprocess.check_output([sys.argv[2]], input="".join(queries).encode()).decode().splitlines()
assert len(expected) == len(actual), (len(expected), len(actual))
for query, want, got in zip(queries, expected, actual):
    assert want == got, (query, want, got)
print(len(expected), "CLDR 49 checks passed")
