#!/usr/bin/env python3
"""Оракул: что дадут порядки 7–8 (PPM-подобный backoff с учётом разрежения).

Метод: обучение на первой половине, оценка на второй. Для каждого тестового
байта идём от старшего порядка к младшему, смешивая оценки с весом n/(n+K):
  p = KT_оценка_контекста * n/(n+K) + p_backoff * K/(n+K)
Синглтоны (n=1) почти не влияют — именно так разрежение наказывается, чего не
делает агрегатная MI.
"""
import sys
import numpy as np


def ctx_ids(d, k, hashes=None):
    """Идентификаторы контекстов порядка k (байтовые, без хеширования — k≤8 при 1 МиБ)."""
    n = len(d) - k
    ids = np.zeros(n, dtype=np.int64)
    for j in range(k):
        ids = ids * 256 + d[k - 1 - j : len(d) - 1 - j]
    return ids


def ppmbits(d, kmax, K=16.0):
    half = len(d) // 2
    tr, te = d[:half], d[half:]
    # счётчики: для каждого k — словарь ctx -> вектор 256
    tabs = []
    for k in range(kmax + 1):
        ids_tr = ctx_ids(tr, k) if k else np.zeros(len(tr), dtype=np.int64)
        x_tr = tr[k:]
        uniq, inv = np.unique(ids_tr, return_inverse=True)
        rows = np.zeros((len(uniq), 256), dtype=np.float32) + 0.5
        np.add.at(rows, (inv, x_tr), 1.0)
        tabs.append((uniq, {int(u): i for i, u in enumerate(uniq)}, rows))

    bits = 0.0
    n_test = 0
    seen_ge2 = 0
    seen_any = 0
    for k in range(kmax, -1, -1):
        pass  # прогрев не нужен: считаем по тесту за один проход ниже

    ids_te = [ctx_ids(te, k) if k else np.zeros(len(te), dtype=np.int64) for k in range(kmax + 1)]
    x_te = te[kmax:]
    off = kmax
    for i in range(len(x_te)):
        p = np.ones(256) / 256.0
        for k in range(0, kmax + 1):
            uniq, pos, rows = tabs[k]
            cid = int(ids_te[k][i + off - k])
            pi = pos.get(cid)
            if pi is None:
                continue
            row = rows[pi]
            n = row.sum() - 128.0  # вычитаем KT-приор (0.5*256)
            if n <= 0:
                continue
            emp = row / row.sum()
            w = n / (n + K)
            p = w * emp + (1 - w) * p
            if k == kmax:
                seen_any += 1
                if n >= 2:
                    seen_ge2 += 1
        bits += -np.log2(max(p[x_te[i]], 1e-12))
        n_test += 1
    return bits / n_test, seen_any / max(n_test, 1), seen_ge2 / max(n_test, 1)


for path in ["tests/corpus/text1m.txt", "tests/corpus/source.py"]:
    d = np.frombuffer(open(path, "rb").read(), dtype=np.uint8)
    d = d[: min(len(d), 1 << 20)]
    print(f"\n=== {path} ({len(d)} байт) ===")
    for k in (4, 5, 6, 7, 8):
        bpb, any_, ge2 = ppmbits(d, k)
        print(f"  порядки 0..{k}: {bpb:.4f} бит/байт   "
              f"(контекст k встретился в обучении: {any_*100:5.1f}%, из них ≥2 раз: {ge2*100:5.1f}%)")
