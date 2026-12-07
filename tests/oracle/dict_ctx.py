#!/usr/bin/env python3
"""Оракул: даёт ли словарный контекст (префикс текущего идентификатора) то, чего
не даёт порядковый контекст?

Сравниваем H(класс x | 4 последних байта) и H(класс x | 4 байта + хеш префикса
идентификатора). Кросс-обучение по блокам (4 КБ), 2 фолда, алфавит = классы
(6 символов) — чтобы оценка MI не утонула в смещении.
"""
import numpy as np

CLASS = np.array([0 if b in (0x20, 9, 10, 13) else
                  1 if 0x30 <= b <= 0x39 else
                  2 if 0x61 <= b <= 0x7A else
                  3 if 0x41 <= b <= 0x5A else
                  4 if (b < 0x20 or b >= 0x80) else 5 for b in range(256)], dtype=np.int64)
BUCKETS = 1 << 14


def hcond(ctx, y, nctx):
    rows = np.zeros((nctx, 6))
    np.add.at(rows, (ctx, y), 1)
    tot = rows.sum(axis=1)
    n = tot.sum()
    if n == 0:
        return 0.0
    p = np.where(tot[:, None] > 0, rows / np.maximum(tot[:, None], 1), 0.0)
    h = -np.where(p > 0, p * np.log2(np.maximum(p, 1e-12)), 0.0).sum(axis=1)
    return float((tot / n * h).sum()), n


for path in ["tests/corpus/source.py", "tests/corpus/app.log", "tests/corpus/text1m.txt"]:
    d = np.frombuffer(open(path, "rb").read()[:1 << 20], dtype=np.uint8).astype(np.int64)
    n = len(d) - 5
    order4 = np.zeros(n, dtype=np.int64)
    for j in range(4):
        order4 = order4 * 256 + d[4 - j: len(d) - 1 - j]
    # префикс идентификатора: накопленный хеш букв/цифр с момента последнего разделителя
    # префикс идентификатора для позиции p — хеш букв/цифр до p включительно
    idents = np.zeros(len(d), dtype=np.uint64)
    acc = np.uint64(0)
    for i in range(len(d)):
        b = int(d[i])
        if (0x30 <= b <= 0x39) or (0x41 <= b <= 0x5A) or (0x61 <= b <= 0x7A) or b == 0x5F:
            acc = np.uint64((int(acc) * 1099511628211 + b) & 0xFFFFFFFFFFFFFFFF)
        else:
            acc = np.uint64(0)
        idents[i] = acc
    ident = idents[4:4 + n]
    y = CLASS[d[5:]]
    blocks = (np.arange(n) // (8 * 4096)) % 2
    h_ord = h_dict = 0.0
    tot = 0.0
    for fold in (0, 1):
        train = blocks == fold
        test = ~train
        m = np.uint64(0x9E3779B97F4A7C15)
        c4 = ((order4.astype(np.uint64) * m) >> np.uint64(50)).astype(np.int64)
        cid = ((ident.astype(np.uint64) * m) >> np.uint64(50)).astype(np.int64)
        for name, ctx, nc in (("order4", c4, BUCKETS),
                              ("order4+ident", c4 * 64 + (cid % 64), BUCKETS * 64)):
            tr_rows = np.zeros((nc, 6))
            np.add.at(tr_rows, (ctx[train], y[train]), 1)
            tot_ = tr_rows.sum(axis=1)
            p = np.where(tot_[:, None] > 0, tr_rows / np.maximum(tot_[:, None], 1), 1.0 / 6)
            pr = p[ctx[test]]
            pr = np.where(pr.sum(axis=1)[:, None] > 0, pr, 1.0 / 6)
            bits = -np.log2(np.maximum(pr[np.arange(test.sum()), y[test]], 1e-12)).sum()
            if name == "order4":
                h_ord += bits
            else:
                h_dict += bits
            tot += test.sum()
    print(f"{path:26} H(y|order4) = {h_ord/tot:.4f}  H(y|order4+ident) = {h_dict/tot:.4f}  "
          f"Δ = {(h_dict/h_ord-1)*100:+.2f}%")
