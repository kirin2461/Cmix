#!/usr/bin/env python3
"""Эмпирический оракул для B2 (docs/THEORY.md §7.5): доля совпадений, попадающих
в кэш последних k расстояний. Обосновывает размер кэша (у LZMA/zstd/brotli — 4).

Жадный LZ-парсер с хэш-таблицей 4-байтовых контекстов; для каждого совпадения
считаем, лежит ли его расстояние среди k последних использованных расстояний.
Запуск: python3 tests/oracle/rep_distance_stats.py
"""
import os

CORPUS = os.path.join(os.path.dirname(__file__), "..", "corpus")
FILES = ["app.log", "data.json", "source.py", "source.rs", "text1m.txt"]
MIN_MATCH = 4
MAX_K = 8


def analyze(data: bytes):
    table = {}
    pos = 0
    cache = []          # LRU: последние использованные расстояния
    hits = [0] * (MAX_K + 1)
    misses = 0
    total = 0
    bits_explicit = 0.0
    bits_rep = 0.0
    while pos + MIN_MATCH <= len(data):
        key = data[pos:pos + MIN_MATCH]
        cand = table.get(key, -1)
        table[key] = pos
        if cand >= 0:
            dist = pos - cand
            length = MIN_MATCH
            while (pos + length < len(data) and cand + length < pos
                   and data[cand + length] == data[pos + length]):
                length += 1
            total += 1
            idx = cache.index(dist) if dist in cache else -1
            if idx >= 0:
                for k in range(idx + 1, MAX_K + 1):
                    hits[k] += 1
                bits_rep += (idx + 1).bit_length()
            else:
                for k in range(1, MAX_K + 1):
                    hits[k] += 1 if False else 0
                misses += 1
                bits_rep += 20.0
            bits_explicit += 20.0
            # обновить LRU
            if idx >= 0:
                cache.pop(idx)
            cache.insert(0, dist)
            del cache[4:]
            pos += length
        else:
            pos += 1
    return total, misses, hits, bits_explicit, bits_rep


def main():
    print(f"{'файл':>12} {'совпадений':>11} " + " ".join(f"h{k}" for k in (1, 2, 4, 8))
          + "   экономия бит (кэш=4)")
    for name in FILES:
        path = os.path.join(CORPUS, name)
        if not os.path.exists(path):
            continue
        data = open(path, "rb").read()
        total, misses, hits, exp_bits, rep_bits = analyze(data)
        if total == 0:
            continue
        cols = " ".join(f"{100 * hits[k] / total:4.1f}%".rjust(5) for k in (1, 2, 4, 8))
        print(f"{name:>12} {total:>11} {cols}   {exp_bits - rep_bits:10.0f}")


if __name__ == "__main__":
    main()
