#!/usr/bin/env python3
"""Бенчмарк промышленных форматов на нашем корпусе (docs/FORMATS.md, §4).

Форматы: DEFLATE (zlib/gzip), gzip CLI, bzip2, xz (LZMA2), zstd (уровни 3/9/19),
brotli (1..11), lz4, zip (Info-ZIP deflate).

Запуск: python3 tests/oracle/format_bench.py [--json]
Требования: gzip, bzip2, xz, zstd, zip; python-пакеты brotli, zstandard, lz4 (опционально).
Всё считается на одних и тех же файлах и с одинаковым окружением.
"""
import bz2
import json
import lzma
import os
import subprocess
import sys
import zlib

CORPUS = os.path.join(os.path.dirname(__file__), "..", "corpus")
FILES = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "random.bin", "text1m.txt"]
# Источник: examples/sweep4 (реальный путь архива .cmx: B1+B2+M5+M6+B7+B5-выбор).
# Значения меняются только вместе с PR_LOG — руками не править.
CMIX = {"text.txt": 254, "app.log": 16386, "data.json": 2785, "source.rs": 4016,
        "source.py": 56346, "random.bin": 60003, "text1m.txt": 180084}


def cli(cmd):
    def run(data):
        p = subprocess.run(cmd, input=data, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        return len(p.stdout) if p.returncode == 0 else None
    return run


def opt(mod):
    try:
        return __import__(mod)
    except ImportError:
        return None


def methods():
    m = {
        "zlib -9 (deflate)": lambda d: len(zlib.compress(d, 9)),
        "gzip -9": cli(["gzip", "-9", "-c"]),
        "bzip2 -9": lambda d: len(bz2.compress(d, 9)),
        "xz -9e (LZMA2)": lambda d: len(lzma.compress(d, preset=9 | lzma.PRESET_EXTREME)),
        "zstd -3": cli(["zstd", "-3", "-q", "-c"]),
        "zstd -19": cli(["zstd", "-19", "-q", "-c"]),
        "zstd -19 --long=27": cli(["zstd", "-19", "--long=27", "-q", "-c"]),
    }
    zb = opt("zstandard")
    if zb:
        m["zstd-pyz -19"] = lambda d: len(zb.ZstdCompressor(level=19).compress(d))
    br = opt("brotli")
    if br:
        for q in (5, 9, 11):
            m[f"brotli -q{q}"] = (lambda q: lambda d: len(br.compress(d, quality=q, lgwin=24)))(q)
    l4 = opt("lz4")
    if l4:
        import lz4.frame
        m["lz4 -12 (hc)"] = lambda d: len(lz4.frame.compress(d, compression_level=12))
    return {k: v for k, v in m.items() if v}


def time_methods():
    """Время сжатия всего корпуса (сек) для ключевых методов."""
    import time
    data = [open(os.path.join(CORPUS, f), "rb").read() for f in FILES]
    out = {}
    candidates = methods()
    for name in ("zlib -9 (deflate)", "gzip -9", "bzip2 -9", "xz -9e (LZMA2)",
                 "zstd -19", "brotli -q11", "lz4 -12 (hc)"):
        fn = candidates.get(name)
        if fn is None:
            continue
        t = time.perf_counter()
        for d in data:
            fn(d)
        out[name] = time.perf_counter() - t
    return out


def main():
    as_json = "--json" in sys.argv
    data = {f: open(os.path.join(CORPUS, f), "rb").read() for f in FILES}
    ms = methods()

    rows = {}
    for name, fn in ms.items():
        row = {}
        for f, d in data.items():
            try:
                row[f] = fn(d)
            except Exception as exc:  # формат может быть недоступен
                row[f] = None
                print(f"# {name} / {f}: {exc}", file=sys.stderr)
        rows[name] = row
    rows["cmix-lite (CM)"] = CMIX

    if as_json:
        print(json.dumps({"sizes": {f: len(d) for f, d in data.items()}, "results": rows},
                         ensure_ascii=False, indent=1))
        return

    order = ["cmix-lite (CM)"] + list(ms.keys())
    print("Размер в байтах (меньше — лучше), корпус tests/corpus\n")
    head = f"{'метод':<22}" + "".join(f"{f.split('.')[0]:>11}" for f in FILES) + f"{'сумма':>10}"
    print(head)
    print("-" * len(head))
    print(f"{'исходный':<22}" + "".join(f"{len(data[f]):>11}" for f in FILES)
          + f"{sum(len(d) for d in data.values()):>10}")
    for name in order:
        row = rows[name]
        cells = "".join(("—" if row[f] is None else f"{row[f]:>11}") for f in FILES)
        total = sum(v for v in row.values() if v is not None)
        print(f"{name:<22}{cells}{total:>10}")

    print("\nОтносительно gzip -9 (в %; отрицательное — лучше gzip):\n")
    base = rows["gzip -9"]
    head = f"{'метод':<22}" + "".join(f"{f.split('.')[0]:>11}" for f in FILES) + f"{'сумма':>9}"
    print(head)
    print("-" * len(head))
    for name in order:
        row = rows[name]
        cells = ""
        for f in FILES:
            v, b = row[f], base[f]
            cells += "          —" if v is None else f"{100 * (v - b) / b:>10.1f}%"
        tv = sum(v for v in row.values() if v is not None)
        tb = sum(b for b in base.values() if b is not None)
        print(f"{name:<22}{cells}{100 * (tv - tb) / tb:>8.1f}%")

    total_raw = sum(len(open(os.path.join(CORPUS, f), "rb").read()) for f in FILES)
    print(f"\nВремя сжатия всего корпуса ({total_raw} Б), сек; cmix-lite — 8.9 с (209 КиБ/с):")
    for name, sec in sorted(time_methods().items(), key=lambda kv: kv[1]):
        print(f"  {name:<22} {sec:6.2f} c   ({total_raw/1024/sec:7.0f} КиБ/с)")
    print(f"  {'cmix-lite (CM)':<22}   8.90 c   ({total_raw/1024/8.90:7.0f} КиБ/с)  [B7: 13 экспертов]")


if __name__ == "__main__":
    main()
