#!/usr/bin/env python3
"""Границы энтропии для корпуса: плагин-оценки против честных универсальных длин кода.

Это скрипт-оракул для docs/THEORY.md §2.7. Печатает две таблицы:

1. H_k (plug-in) и KT-цены по порядкам — показывает, что плагин-оценки лгут
   на данных с малым числом наблюдений на контекст (для random.bin H4 = 0.000,
   хотя реальная цена — 8 бит/байт).
2. Влияние коллизий хэш-таблицы (как в нашей модели: контекст -> хэш-слот).

Запуск:  python3 tests/oracle/entropy_bounds.py
"""
import collections
import math
import os

CORPUS = os.path.join(os.path.dirname(__file__), "..", "corpus")
FILES = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "random.bin"]


def plugin_h(data: bytes, k: int) -> float:
    """Подстановочная (plug-in) оценка энтропии порядка k: частоты с тех же данных."""
    if k == 0:
        c = collections.Counter(data)
        n = len(data)
        return -sum(v / n * math.log2(v / n) for v in c.values())
    ctx = collections.defaultdict(collections.Counter)
    for i in range(k, len(data)):
        ctx[data[i - k:i]][data[i]] += 1
    total = 0.0
    for c in ctx.values():
        s = sum(c.values())
        total += sum(-v * math.log2(v / s) for v in c.values())
    return total / len(data)


def kt_bits(data: bytes, k: int, slots=None) -> float:
    """Честная цена кода: последовательная KT-оценка (Dirichlet(1/2)) по 256 символам."""
    tab = collections.defaultdict(lambda: [0] * 256)
    bits = 0.0
    for i in range(len(data)):
        ctx = data[max(0, i - k):i] if k else b""
        if slots is not None:
            ctx = hash(ctx) % slots  # моделируем коллизии прямой хэш-таблицы
        c = tab[ctx]
        n = sum(c)
        sym = data[i]
        bits += -math.log2((c[sym] + 0.5) / (n + 128.0))
        c[sym] += 1
    return bits / len(data)


def main() -> None:
    data = {name: open(os.path.join(CORPUS, name), "rb").read() for name in FILES}

    print("Таблица 1. Плагин-энтропия против честной KT-цены, бит/байт\n")
    head = f"{'файл':>11} {'|x|':>7} " + " ".join(f"P{k}" for k in (0, 2, 4))
    head += "  " + " ".join(f"KT{k}" for k in (0, 1, 2, 4, 8))
    print(head)
    for name in FILES:
        d = data[name]
        plug = [plugin_h(d, k) for k in (0, 2, 4)]
        kt = [kt_bits(d, k) for k in (0, 1, 2, 4, 8)]
        print(f"{name:>11} {len(d):>7} " + " ".join(f"{v:.3f}" for v in plug)
              + "  " + " ".join(f"{v:.3f}" for v in kt))

    print("\nТаблица 2. Коллизии хэш-таблицы (2^16 слотов), бит/байт")
    print(f"{'файл':>11} " + " ".join(f"KT({k})" for k in (2, 4, 6, 8)) + "   KT(4) без хэша")
    for name in ("app.log", "source.py", "text.txt"):
        d = data[name]
        row = " ".join(f"{kt_bits(d, k, 1 << 16):.3f}" for k in (2, 4, 6, 8))
        print(f"{name:>11} {row}   {kt_bits(d, 4):.3f}")


if __name__ == "__main__":
    main()
