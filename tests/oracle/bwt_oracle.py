#!/usr/bin/env python3
"""Оракул: даёт ли BWT-предобработка выигрыш нашему типу модели?

BWT (Burrows-Wheeler) переставляет байты так, что одинаковые контексты
собираются рядом. Наш CM после этого видит другую статистику: не «что было
раньше», а «что рядом в отсортированном порядке».

Считаем эмпирическую условную энтропию порядка k для:
  raw → BWT → MTF → RLE(BWT)
и сравниваем с тем, что мы уже получаем кодеком.
"""
import sys
import numpy as np


def suffix_array(s, sample=None):
    """SA по префиксному удвоению, O(n log² n) на numpy. Для оракула хватает."""
    n = len(s)
    rank = s.astype(np.int64).copy()
    k = 1
    while True:
        second = np.where(np.arange(n) + k < n, rank[np.minimum(np.arange(n) + k, n - 1)], -1)
        key = rank * (n + 1) + (second + 1)
        order = np.argsort(key, kind="stable")
        new_rank = np.empty(n, dtype=np.int64)
        uniq = np.concatenate(([0], np.cumsum(np.diff(key[order]) != 0)))
        new_rank[order] = uniq
        rank = new_rank
        if rank.max() == n - 1 or k > n:
            break
        k *= 2
    return order


def bwt(data):
    s = np.frombuffer(data, dtype=np.uint8).astype(np.int64)
    sa = suffix_array(s)
    out = np.where(sa == 0, s[-1], s[np.maximum(sa - 1, 0)])
    return out.astype(np.uint8)


def mtf(data):
    tbl = list(range(256))
    out = np.zeros(len(data), dtype=np.uint8)
    for i, b in enumerate(data):
        j = tbl.index(int(b))
        out[i] = j
        if j:
            tbl.pop(j)
            tbl.insert(0, int(b))
    return out


def rle(b, maxrun=255):
    out = []
    i = 0
    n = len(b)
    while i < n:
        v = b[i]
        run = 1
        while i + run < n and b[i + run] == v and run < maxrun:
            run += 1
        out.append(v)
        if run > 1:
            out.append(run)
        i += run
    return np.array(out, dtype=np.int64)


def hk(d, k):
    d = np.frombuffer(d, dtype=np.uint8).astype(np.int64) if isinstance(d, (bytes, bytearray)) else np.asarray(d, dtype=np.int64)
    n = len(d) - k
    if n <= 0:
        return 0.0
    ctx = np.zeros(n, dtype=np.int64)
    for j in range(k):
        ctx = ctx * 256 + d[k - 1 - j: len(d) - 1 - j]
    _, inv = np.unique(ctx, return_inverse=True)
    x = d[k:]
    rows = np.zeros((inv.max() + 1, 256))
    np.add.at(rows, (inv, x), 1)
    tot = rows.sum(axis=1)
    p = np.where(tot[:, None] > 0, rows / np.maximum(tot[:, None], 1), 0)
    h = -np.where(p > 0, p * np.log2(np.maximum(p, 1e-12)), 0).sum(axis=1)
    return float((tot / tot.sum() * h).sum())


for path, ours_bpb in [("tests/corpus/app.log", 16386 * 8 / 285912),
                       ("tests/corpus/source.rs", 4016 * 8 / 12487),
                       ("tests/corpus/text1m.txt", 180084 * 8 / 1048576)]:
    raw = open(path, "rb").read()
    if len(raw) > 400_000:
        raw = raw[:400_000]
    print(f"\n=== {path} ({len(raw)} Б), наш кодек: {ours_bpb:.3f} бит/байт ===")
    print(f"  raw     : H1 {hk(raw,1):.3f}  H2 {hk(raw,2):.3f}  H3 {hk(raw,3):.3f}  H4 {hk(raw,4):.3f}")
    b = bwt(raw)
    print(f"  BWT     : H1 {hk(b,1):.3f}  H2 {hk(b,2):.3f}  H3 {hk(b,3):.3f}  H4 {hk(b,4):.3f}")
    m = mtf(b)
    print(f"  BWT+MTF : H1 {hk(m,1):.3f}  H2 {hk(m,2):.3f}  H3 {hk(m,3):.3f}")
    r = rle(m)
    print(f"  +RLE    : {len(r)} Б ({len(r)*8/len(raw):.3f} бит/байт до кодирования), "
          f"H2 {hk(r,2):.3f}  H3 {hk(r,3):.3f}")
