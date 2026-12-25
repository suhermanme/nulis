#!/usr/bin/env python3
"""Writes binary property lists and the rows Python's plistlib reads from them.

The output is a JSON array with one case per line, each an object: "name",
"file" (the file's bytes in Base64) and "rows", every row in order as [depth, kind, key, value], with the
value written as Nulis shows it. `tests/bplist_plistlib.rs` opens each file
in Nulis and compares its tree with these rows.

    python3 -I plistlib_cases.py [--count N] [--seed S] [--no-plutil] > cases.json

The files come from plistlib's own writer, and on macOS also from Apple's
(`plutil -convert binary1`), which shares objects and sizes numbers its own
way. The checked-in `plistlib_cases.json` was written with the defaults.
No network is used; plistlib is part of Python.
"""

import argparse
import base64
import datetime
import json
import math
import plistlib
import random
import shutil
import subprocess
import sys
import tempfile

EPOCH = datetime.datetime(2001, 1, 1)
WORDS = ["a", "key", "Name", "caf\u00e9", "\u65e5\u672c", "\U0001f600 emoji", "", "x" * 40,
         "tab\there", "line\nbreak", "quote\"'", "<&>", "\u00a0nbsp", "\U0001f468\u200d\U0001f469\u200d\U0001f467"]


def random_string(rng):
    if rng.random() < 0.5:
        return rng.choice(WORDS)
    length = rng.randrange(0, 30)
    pool = "abcXYZ019 _-" if rng.random() < 0.5 else "abc\u00e9\u00fc\u03a9\u4e2d\U0001f600\U00010348"
    return "".join(rng.choice(pool) for _ in range(length))


def random_int(rng):
    return rng.choice([
        0, 1, -1, 255, 256, 65535, 65536, 2**31, 2**32 - 1, 2**32, 2**63 - 1, -2**63,
        2**63, 2**64 - 1, rng.randrange(-2**63, 2**63), rng.randrange(0, 2**64),
        rng.randrange(-1000, 1000),
    ])


def random_real(rng):
    return rng.choice([
        0.0, -0.0, 1.5, -2.25, 1e16, 1e-5, 1e300, -1e-300, 5e-324, math.pi,
        float("inf"), float("-inf"), float("nan"), rng.uniform(-1e9, 1e9),
    ])


def random_date(rng):
    year = rng.choice([1, 100, 1066, 1900, 1969, 1970, 2001, 2024, 9999, rng.randrange(1, 10000)])
    return datetime.datetime(year, rng.randrange(1, 13), rng.randrange(1, 29),
                             rng.randrange(24), rng.randrange(60), rng.randrange(60),
                             rng.choice([0, 0, 500000, 1, 999999, rng.randrange(1000000)]))


def random_value(rng, depth, archived):
    roll = rng.random()
    if depth < 5 and roll < 0.25:
        if rng.random() < 0.5:
            return [random_value(rng, depth + 1, archived) for _ in range(rng.randrange(0, 18))]
        return {random_string(rng): random_value(rng, depth + 1, archived) for _ in range(rng.randrange(0, 18))}
    kinds = [random_string, random_int, random_real, random_date,
             lambda r: bytes(r.randrange(256) for _ in range(r.randrange(0, 40))),
             lambda r: r.random() < 0.5]
    if archived:
        kinds.append(lambda r: plistlib.UID(r.randrange(0, 2**32)))
    return rng.choice(kinds)(rng)


def archive(rng):
    """The shape NSKeyedArchiver writes: objects referring to each other by UID."""
    objects = ["$null"]
    for _ in range(rng.randrange(1, 12)):
        objects.append({"$class": plistlib.UID(len(objects) + 1), "name": random_string(rng),
                        "count": random_int(rng)})
        objects.append({"$classname": "Item", "$classes": ["Item", "NSObject"]})
    return {"$archiver": "NSKeyedArchiver", "$version": 100000,
            "$top": {"root": plistlib.UID(1)}, "$objects": objects}


def shown(value):
    """(kind, value as Nulis shows it) for a value plistlib read."""
    if isinstance(value, bool):
        return "boolean", "true" if value else "false"
    if isinstance(value, int):
        return "integer", str(value)
    if isinstance(value, float):
        return "real", "nan" if math.isnan(value) else repr(value)
    if isinstance(value, str):
        return "string", value
    if isinstance(value, bytes):
        return "data", base64.b64encode(value).decode()
    if isinstance(value, plistlib.UID):
        return "uid", str(value.data)
    if isinstance(value, datetime.datetime):
        text = f"{value.year:04d}-{value.month:02d}-{value.day:02d}T{value.hour:02d}:{value.minute:02d}:{value.second:02d}"
        if value.microsecond:
            text += ("." + f"{value.microsecond:06d}").rstrip("0")
        return "date", text + "Z"
    if isinstance(value, dict):
        return "dictionary", None
    if isinstance(value, list):
        return "array", None
    raise TypeError(type(value))


def rows(value):
    out = []
    stack = [(value, 0, None)]
    while stack:
        item, depth, key = stack.pop()
        kind, text = shown(item)
        out.append([depth, kind, key, text])
        if isinstance(item, dict):
            stack.extend((child, depth + 1, name) for name, child in reversed(list(item.items())))
        elif isinstance(item, list):
            stack.extend((child, depth + 1, None) for child in reversed(item))
    return out


def plutil_binary(data):
    """The same plist written by Apple's own writer, if plutil is here."""
    with tempfile.NamedTemporaryFile(suffix=".plist") as handle:
        handle.write(data)
        handle.flush()
        done = subprocess.run(["plutil", "-convert", "binary1", handle.name], capture_output=True)
        if done.returncode != 0:
            return None
        handle.seek(0)
        return open(handle.name, "rb").read()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--count", type=int, default=60)
    parser.add_argument("--seed", type=int, default=20261225)
    parser.add_argument("--no-plutil", action="store_true")
    options = parser.parse_args()
    rng = random.Random(options.seed)
    apple = not options.no_plutil and shutil.which("plutil") is not None
    cases = []
    for number in range(options.count):
        archived = number % 5 == 0
        value = archive(rng) if archived else random_value(rng, 0, False)
        files = [("plistlib", plistlib.dumps(value, fmt=plistlib.FMT_BINARY, sort_keys=rng.random() < 0.5))]
        if apple and number % 3 == 0:
            converted = plutil_binary(plistlib.dumps(value, fmt=plistlib.FMT_BINARY))
            if converted is not None:
                files.append(("plutil", converted))
        for writer, data in files:
            read = plistlib.loads(data)
            cases.append(json.dumps({"name": f"{number}-{writer}", "file": base64.b64encode(data).decode(),
                                     "rows": rows(read)}, ensure_ascii=False))
    print("[\n" + ",\n".join(cases) + "\n]")


if __name__ == "__main__":
    sys.exit(main())
