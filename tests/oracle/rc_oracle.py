#!/usr/bin/env python3
"""Независимый оракул для range-кодера (SPEC §2).

Реализация написана по тексту контракта, а не по Rust-коду: перенос из LZMA
(carryless range coder), порядок интервалов:
    bit=0 -> [0, range-b),   bit=1 -> [range-b, range),   b = (range>>22)*p1

Назначение: сгенерировать эталонные потоки для тестов `tests/oracle_rc.rs`.
Запуск:  python3 tests/oracle/rc_oracle.py > tests/golden/rc_oracle.txt
"""
import random

PBITS = 22
PSCALE = 1 << PBITS
P_MIN = PSCALE >> 7
P_MAX = PSCALE - (PSCALE >> 7)


def split(rng, p1):
    """Точка деления интервала (SPEC §2 п.2): b = clamp((range*p1)>>22, 1, range-1).

    ВАЖНО: это исправленная версия. Первая редакция спеки предлагала
    (range >> 22) * p1 — такая формула квантует вероятность до 2..8 уровней
    при range < 2^32 и теряет десятки процентов на длинных сериях.
    """
    p = min(max(p1, 1), PSCALE - 1)
    b = (rng * p) >> PBITS
    return min(max(b, 1), rng - 1)


class Encoder:
    def __init__(self):
        self.low = 0
        self.range = 0xFFFFFFFF
        self.cache = 0
        self.cache_size = 1
        self.out = bytearray()

    def _shift_low(self):
        if (self.low & 0xFFFFFFFF) < 0xFF000000 or (self.low >> 32) != 0:
            carry = (self.low >> 32) & 0xFF
            temp = self.cache
            while True:
                self.out.append((temp + carry) & 0xFF)
                temp = 0xFF
                self.cache_size -= 1
                if self.cache_size == 0:
                    break
            self.cache = (self.low >> 24) & 0xFF
        self.cache_size += 1
        self.low = (self.low & 0xFFFFFF) << 8

    def encode(self, p1, bit):
        assert P_MIN <= p1 <= P_MAX, "p1 вне [P_MIN, P_MAX]"
        b = split(self.range, p1)
        if bit:
            self.low += self.range - b
            self.range = b
        else:
            self.range -= b
        while self.range < (1 << 24):
            self.range <<= 8
            self._shift_low()

    def finish(self):
        for _ in range(5):
            self._shift_low()
        return bytes(self.out)


class Decoder:
    def __init__(self, data):
        self.data = data
        self.pos = 0
        self.code = 0
        self.range = 0xFFFFFFFF
        for _ in range(5):
            self.code = ((self.code << 8) | self._next()) & 0xFFFFFFFF

    def _next(self):
        v = self.data[self.pos] if self.pos < len(self.data) else 0
        self.pos += 1
        return v

    def decode(self, p1):
        b = split(self.range, p1)
        zero_range = self.range - b
        if self.code < zero_range:
            self.range = zero_range
            bit = 0
        else:
            self.code -= zero_range
            self.range = b
            bit = 1
        while self.range < (1 << 24):
            self.range <<= 8
            self.code = ((self.code << 8) | self._next()) & 0xFFFFFFFF
        return bit


def main():
    rng = random.Random(20261204)
    print("# oracle: независимая Python-реализация range-кодера (tests/oracle/rc_oracle.py)")
    print("# формат: nbits<TAB>p1_csv<ТAB>bits<TAB>hex")
    cases = [
        (1, [PSCALE // 2], [1]),
        (1, [PSCALE // 2], [0]),
        (8, [PSCALE // 2] * 8, [1, 0, 1, 1, 0, 0, 1, 0]),
        (16, [P_MIN] * 16, [1] * 16),
        (16, [P_MAX] * 16, [0] * 16),
        (32, [PSCALE * 3 // 4] * 32, [1] * 32),
        (32, [PSCALE * 3 // 4] * 32, [0] * 32),
    ]
    for _ in range(40):
        n = rng.choice([1, 2, 3, 7, 13, 64, 257, 1000])
        probs = [rng.randrange(P_MIN, P_MAX + 1) for _ in range(n)]
        bits = [rng.randrange(2) for _ in range(n)]
        cases.append((n, probs, bits))

    for n, probs, bits in cases:
        e = Encoder()
        for p, b in zip(probs, bits):
            e.encode(p, b)
        stream = e.finish()
        # самопроверка оракула: декодер должен восстановить биты
        d = Decoder(stream)
        got = [d.decode(p) for p in probs]
        assert got == bits, "оракул не самосогласован"
        print(f"{n}\t{','.join(map(str, probs))}\t{''.join(map(str, bits))}\t{stream.hex()}")


if __name__ == "__main__":
    main()
