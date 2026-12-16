"""Differential decimal division and long-input benchmarks. Python 3.11+."""
import argparse
import csv
import decimal
import json
import random
import statistics
import subprocess
from pathlib import Path

RULES = {
    "zero": decimal.ROUND_DOWN, "away": decimal.ROUND_UP,
    "floor": decimal.ROUND_FLOOR, "ceil": decimal.ROUND_CEILING,
    "up": decimal.ROUND_HALF_UP, "down": decimal.ROUND_HALF_DOWN,
    "even": decimal.ROUND_HALF_EVEN, "exact": decimal.ROUND_DOWN,
}


def reference(a, b, places, rule):
    x, y = decimal.Decimal(a), decimal.Decimal(b)
    if not y:
        return "zero"
    with decimal.localcontext() as ctx:
        # At this precision the error of division is smaller than the
        # distance of any non-tie from a rounding midpoint.
        ctx.prec = 2 * (len(a) + len(b) + places) + 32
        ctx.rounding = RULES[rule]
        ctx.traps[decimal.Inexact] = rule == "exact"
        try:
            q = (x / y).quantize(decimal.Decimal(1).scaleb(-places))
        except decimal.Inexact:
            return "inexact"
        return format(q if q else abs(q), "f")


def checks(rng):
    for rule in RULES:
        for a in ["0", "1", "-1", "3", "-3", "9999999999999999999999999999999999"]:
            for b in ["0", "2", "-2", "0.000000002", "-1000000000000000000"]:
                yield a, b, 0, rule
    # Leading-limb estimates near boundaries, including maximal correction.
    base = 10**9
    for head in [1, 2, 9, 10, base//2-1, base//2, base-2, base-1]:
        for tail in [0, 1, base-2, base-1]:
            b = head*base + tail
            for digit in [1, 2, base//2, base-2, base-1]:
                for carry in [-1, 0, 1]:
                    yield str(b*digit+carry), str(b), 0, "zero"
                    yield str(-b*digit-carry), str(b), 0, "exact"
    for _ in range(1000):
        def number():
            n = rng.getrandbits(rng.randrange(1, 650))
            s = str(n).zfill(26)
            places = rng.randrange(1, 25)
            return rng.choice(["", "-"]) + s[:-places] + "." + s[-places:]
        yield number(), number(), rng.randrange(40), rng.choice(list(RULES))


def verify(program, rows, path, interpret=False):
    path.write_text("\n".join("|".join(map(str, row)) for row in rows), encoding="ascii")
    command = [program, path]
    if interpret:
        source = Path(__file__).with_name("decimal.eidos")
        command = [program, "interpret", source, "--", path.resolve()]
    result = subprocess.check_output(command, timeout=240).decode().splitlines()
    answers = json.loads(result[0]).split("|")
    assert len(answers) == len(rows), (len(rows), len(answers))
    for row, answer in zip(rows, answers):
        expected = reference(*row)
        if expected != answer:
            raise AssertionError((row, answer, expected))
    return int(result[1])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--before", type=Path)
    parser.add_argument("--interpreter", type=Path)
    parser.add_argument("--current", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=11)
    parser.add_argument("--check-only", action="store_true")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    args.out.mkdir(exist_ok=False, parents=True)
    rng = random.Random(1000000000)
    batch = list(checks(rng))
    verify(args.current.resolve(), batch, args.out / "cases.txt")
    print(len(batch), "decimal comparisons passed", flush=True)
    if args.interpreter:
        # Charge each invocation to its ordinary evaluation budget.
        for start in range(0, len(batch), 40):
            verify(args.interpreter.resolve(), batch[start:start+40],
                   args.out / "interpreter.txt", interpret=True)
        print(len(batch), "interpreter comparisons passed", flush=True)
    if args.check_only:
        return
    programs = [args.current.resolve()]
    if args.before:
        programs.append(args.before.resolve())
    with (args.out / "measurements.csv").open("w", newline="", encoding="ascii") as output:
        log = csv.writer(output)
        log.writerow(["digits", "program", "trial", "ns"])
        for length in [256, 2048, 8192, 20000]:
            a = "8" + "".join(rng.choices("0123456789", k=length-1))
            b = "1" + "".join(rng.choices("0123456789", k=length//2-1))
            rows = [(a, b, 36, "even")]
            times = {program: [] for program in programs}
            for trial in range(-2, args.runs):
                for program in (programs if trial % 2 else reversed(programs)):
                    ns = verify(program, rows, args.out / f"{length}.txt")
                    log.writerow([length, program.name, trial, ns])
                    if trial >= 0:
                        times[program].append(ns)
            for program, samples in times.items():
                print(length, program.name, "median ms", statistics.median(samples)/1e6,
                      "p95 ms", sorted(samples)[(95*len(samples)-1)//100]/1e6, flush=True)


if __name__ == "__main__":
    main()
