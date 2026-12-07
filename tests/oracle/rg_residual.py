#!/usr/bin/env python3
"""P4' (docs/PHYSICS.md §6.4): остаётся ли информация для RG-каскада после того,
как модель уже видит порядковый контекст?

Считаем I(κ₂; x | ctx_k) для контекста порядка k = 0..4, где
  κ₂   — класс четырёх байтов b₋₅…b₋₈ (далёкий масштаб),
  x    — следующий байт,
  ctx_k — последние k байт (то, что модель видит через order-k эксперта).

Плагин-оценка MI смещена вверх на конечных данных, поэтому для каждого k
строится null-модель: те же данные с перемешанным порядком x (permutation),
и остаток = I_набл − I_null. Порог заранее: остаток < 0.01 бит при k=4 →
тема RG-каскада закрыта полностью.
"""
import numpy as np

CLASS = np.array(
    [0 if b in (0x20, 9, 10, 13) else
     1 if 0x30 <= b <= 0x39 else
     2 if 0x61 <= b <= 0x7A else
     3 if 0x41 <= b <= 0x5A else
     4 if (b < 0x20 or b >= 0x80) else 5
     for b in range(256)], dtype=np.int64)


def cond_entropy(rows, tot):
    n = tot.sum()
    if n == 0:
        return 0.0
    p = np.where(tot[:, None] > 0, rows / np.maximum(tot[:, None], 1), 0.0)
    h = -np.where(p > 0, p * np.log2(np.maximum(p, 1e-12)), 0.0).sum(axis=1)
    return float((tot / n * h).sum())


def mi(k1, k2, x, rng=None):
    if rng is not None:
        x = x[rng.permutation(len(x))]
    a = bucketize(k1)
    joint_ctx = a * 12 + k2
    rows1 = np.zeros((joint_ctx.max() + 1, 256))
    np.add.at(rows1, (joint_ctx, x), 1)
    h_ctx = cond_entropy(rows1, rows1.sum(axis=1))
    return h_ctx  # H(x|ctx,κ₂)


BUCKETS = 1 << 12


def bucketize(k1):
    """Контексты в модель попадают через хеш-таблицу ограниченного размера,
    поэтому и оценку делаем по бакетам, а не по всем различным контекстам
    (иначе плагин-оценка требует памяти 256·|ctx|)."""
    h = (k1.astype(np.uint64) * np.uint64(0x9E3779B97F4A7C15)) >> np.uint64(48)
    return (h % np.uint64(BUCKETS)).astype(np.int64)


def h_ctx_only(k1, x, rng=None):
    k1 = bucketize(k1)
    if rng is not None:
        x = x[rng.permutation(len(x))]
    rows = np.zeros((k1.max() + 1, 256))
    np.add.at(rows, (k1, x), 1)
    return cond_entropy(rows, rows.sum(axis=1))


rng = np.random.default_rng(12345)
print("файл          k  H(x|ctx)  H(x|ctx,κ₂)  I_набл   I_null   остаток")
for name in ["text1m.txt", "source.py", "data.json"]:
    d = np.frombuffer(open(f"tests/corpus/{name}", "rb").read()[:300_000], dtype=np.uint8).astype(np.int64)
    c = CLASS[d]
    x = d[8:]
    k2 = (c[0:-8] * 216 + c[1:-7] * 36 + c[2:-6] * 6 + c[3:-5]) % 12  # далёкий класс
    for k in range(0, 7):
        # контекст порядка k: последние k байт перед x
        if k == 0:
            k1 = np.zeros_like(k2)
        else:
            acc = np.zeros(len(x), dtype=np.int64)
            for j in range(k):
                acc = acc * 256 + d[7 - j : len(d) - 1 - j]
            k1 = acc
        h1 = h_ctx_only(k1, x)
        j1 = mi(k1, k2, x)
        # null: перемешиваем x, сохраняя структуру контекстов
        hn = h_ctx_only(k1, x, rng=rng)
        jn = mi(k1, k2, x, rng=rng)
        obs, null = h1 - j1, hn - jn
        print(f"{name:12} {k}  {h1:8.4f}  {j1:11.4f}  {obs:7.4f} {null:7.4f}  {obs-null:8.4f}")
    print()
