#!/usr/bin/env python3
"""P4 (docs/PHYSICS.md §6): проверка, нужен ли RG-каскад микшеров.

Гипотеза: второй слой с весами по «далёкому» классу κ₂ даёт выигрыш только если
I(κ₂; x | κ₁) > 0, где κ₁ — класс близкого прошлого (b₋₁b₋₂, как в B7),
κ₂ — класс далёкого (b₋₃…b₋₆), x — следующий байт.

Порог заранее: < 0.01 бит — каскад не нужен (гипотеза закрыта);
≥ 0.05 бит — реализуем второй слой и ждём −0.3…1%.
"""
import sys

import numpy as np


def byte_class(b):
    if b in (0x20, 9, 10, 13):
        return 0
    if 0x30 <= b <= 0x39:
        return 1
    if 0x61 <= b <= 0x7A:
        return 2
    if 0x41 <= b <= 0x5A:
        return 3
    if b < 0x20 or b >= 0x80:
        return 4
    return 5


CLASS = np.array([byte_class(b) for b in range(256)])


def cond_entropy(k1, k2, x, n1, n2):
    """H(x | k1, k2) через совместные счётчики."""
    joint = np.zeros((n1, n2, 256))
    np.add.at(joint, (k1, k2, x), 1)
    tot = joint.sum(axis=2)
    n = tot.sum()
    h = 0.0
    for a in range(n1):
        for b in range(n2):
            if tot[a, b] == 0:
                continue
            row = joint[a, b]
            p = row[row > 0] / tot[a, b]
            h += tot[a, b] / n * (-(p * np.log2(p)).sum())
    return h


def main():
    rows = []
    for name in ["text1m.txt", "source.py", "data.json", "app.log"]:
        d = np.frombuffer(open(f"tests/corpus/{name}", "rb").read()[:200_000], dtype=np.uint8)
        d = d.astype(np.int64)
        c = CLASS[d]
        x = d[6:]
        k1 = c[4:-2] * 6 + c[5:-1]  # класс пары (b-2, b-1) — как class_base в B7
        k2 = (c[0:-6] * 216 + c[1:-5] * 36 + c[2:-4] * 6 + c[3:-3]) % 12  # «далёкий» класс
        h1 = cond_entropy(k1, np.zeros_like(k2), x, 36, 1)
        h12 = cond_entropy(k1, k2, x, 36, 12)
        gain = h1 - h12
        rows.append((name, h1, h12, gain))
        print(f"{name:12} H(x|κ₁)={h1:.4f}  H(x|κ₁,κ₂)={h12:.4f}  I(κ₂;x|κ₁)={gain:.4f} бит")
    avg = sum(r[3] for r in rows) / len(rows)
    print(f"\nсреднее I(κ₂;x|κ₁) = {avg:.4f} бит")
    if avg < 0.01:
        print("вердикт: < 0.01 бит — RG-каскад НЕ нужен, гипотеза P4 закрыта")
    elif avg < 0.05:
        print("вердикт: 0.01…0.05 бит — каскад под вопросом, ожидаемый выигрыш < 0.3%")
    else:
        print("вердикт: ≥ 0.05 бит — реализуем второй слой (ожидание −0.3…1%)")


if __name__ == "__main__":
    sys.exit(main())
