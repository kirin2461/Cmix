#!/usr/bin/env python3
"""RSMI (real-space mutual information): выбор огрубления прошлого.

Физика: real-space RG огрубляет блок спинов так, чтобы сохранить максимум
информации о «дальней» части системы (окружении). Здесь:
  видимое = предыдущий байт b, огрубление = класс κ(b) (гейт микшера),
  окружение = следующий байт x.
Критерий RSMI: максимизировать I(κ(b); x), т.е. минимизировать Σ_c p_c·H(x|c).

Запуск: python3 tests/oracle/rsmi_classes.py [K] [файлы…]
Выход: tests/oracle/rsmi_classes.json (разбиения) — из него генерируется
таблица RSMI_CLASS для src/model.rs (см. --emit-rust).
"""
import json
import sys

import numpy as np

CORPUS = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "text1m.txt"]


def byte_class(b):
    """Текущее ручное разбиение из src/model.rs (базовая линия)."""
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


def ent_cost(rows):
    tot = rows.sum(axis=1)
    n = tot.sum()
    if n == 0:
        return 0.0
    p = np.where(tot[:, None] > 0, rows / np.maximum(tot[:, None], 1), 0.0)
    h = -np.where(p > 0, p * np.log2(np.maximum(p, 1e-12)), 0.0).sum(axis=1)
    return float((tot / n * h).sum())


def class_rows(M, labels, K):
    rows = np.zeros((K, 256))
    for b in range(256):
        rows[labels[b]] += M[b]
    return rows


def optimize(M, K, sweeps=60):
    """Локальный поиск разбиения 256 байт на K классов по критерию RSMI."""
    labels = np.array([byte_class(b) if K == 6 else byte_class(b) for b in range(256)])
    if K > 6:
        extra = [b for b in range(256) if byte_class(b) == 5]
        for i, b in enumerate(extra):
            labels[b] = 6 + (i % (K - 6))
    rows = class_rows(M, labels, K)
    base = ent_cost(rows)
    for _ in range(sweeps):
        moved = False
        for b in range(256):
            if M[b].sum() == 0:
                continue
            a = labels[b]
            rows[a] -= M[b]
            best_c, best_cost = None, None
            for c in range(K):
                if c == a:
                    continue
                rows[c] += M[b]
                full = ent_cost(rows)
                rows[c] -= M[b]
                if best_cost is None or full < best_cost:
                    best_c, best_cost = c, full
            rows[a] += M[b]
            if best_cost is not None and best_cost < base - 1e-9:
                rows[a] -= M[b]
                rows[best_c] += M[b]
                labels[b] = best_c
                base = best_cost
                moved = True
        if not moved:
            break
    return labels, base


def main():
    K = int(sys.argv[1]) if len(sys.argv) > 1 else 8
    if "--emit-rust" in sys.argv:
        data = json.load(open("tests/oracle/rsmi_classes.json"))
        labels = data["__corpus__"]["runs"][str(K)]["labels"]
        lines = []
        for i in range(0, 256, 16):
            chunk = ", ".join(str(v) for v in labels[i : i + 16])
            lines.append(f"    {chunk},")
        print(f"pub const RSMI_CLASS_K{K}: [u8; 256] = [")
        print("\n".join(lines))
        print("];")
        return

    out = {}
    M_all = np.zeros((256, 256))
    for name in CORPUS:
        raw = open(f"tests/corpus/{name}", "rb").read()[:200_000]
        d = np.frombuffer(raw, dtype=np.uint8).astype(np.int64)
        M = np.zeros((256, 256))
        np.add.at(M, (d[:-1], d[1:]), 1)
        M_all += M
        H1 = ent_cost(np.array([M.sum(axis=0)]))
        manual = np.array([byte_class(b) for b in range(256)])
        c_man = ent_cost(class_rows(M, manual, 6))
        runs = {}
        for k in (6, 8, 10, 16):
            lab, c = optimize(M, k)
            runs[k] = {"mi": H1 - c, "labels": lab.tolist()}
        out[name] = {
            "H1": H1,
            "manual_mi": H1 - c_man,
            "runs": {str(k): v for k, v in runs.items()},
        }
        print(f"{name:12} MI: ручные {H1-c_man:.4f} → K=6 {runs[6]['mi']:.4f}"
              f" (+{(runs[6]['mi']/(H1-c_man)-1)*100:.0f}%), K=16 {runs[16]['mi']:.4f}")

    H1 = ent_cost(np.array([M_all.sum(axis=0)]))
    manual = np.array([byte_class(b) for b in range(256)])
    c_man = ent_cost(class_rows(M_all, manual, 6))
    runs = {}
    for k in (6, 8, 10, 16):
        lab, c = optimize(M_all, k)
        runs[k] = {"mi": H1 - c, "labels": lab.tolist()}
    out["__corpus__"] = {
        "H1": H1,
        "manual_mi": H1 - c_man,
        "runs": {str(k): v for k, v in runs.items()},
    }
    print(f"\nвесь корпус MI: ручные {H1-c_man:.4f} → K=6 {runs[6]['mi']:.4f}"
          f" (+{(runs[6]['mi']/(H1-c_man)-1)*100:.0f}%), K=10 {runs[10]['mi']:.4f}"
          f" (+{(runs[10]['mi']/(H1-c_man)-1)*100:.0f}%)")
    json.dump(out, open("tests/oracle/rsmi_classes.json", "w"), indent=1)
    print("сохранено tests/oracle/rsmi_classes.json")

    labels = runs[6]["labels"]
    for c in range(6):
        bs = [b for b in range(256) if labels[b] == c]
        ex = " ".join(chr(b) if 32 <= b < 127 else hex(b) for b in bs[:16])
        print(f"  класс {c}: [{len(bs):3d}] {ex}")


if __name__ == "__main__":
    main()
