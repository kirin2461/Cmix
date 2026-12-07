# LZ/CM hybrid probe on a >4 MiB input

Date: 2026-12-07. Input: `tests/corpus/text4m.txt`, 4,194,537 bytes. This is a body-level experiment, not a full archive benchmark.

## What is already in CMix

The router already has LZ candidates: raw LZ, LZ→CM, LZ→BWT→RLE2→CM, and LZ→BWT→MTF→RLE2→CM. The LZ preprocessor emits literal-run and match commands; CM then range-codes the byte representation. This is LZ/CM in the broad pipeline sense, though it is not a full LZMA encoder with LZMA's token-conditioned probability models. On word-heavy inputs, the early W1 decision can return before those LZ candidates are probed.

## Measurements

The normal whole-file router chose W1 (mode 11), with body size 697,759 B. Candidate streams were independently inverted and compared byte-for-byte to the source. Reported body sizes include one flag byte where the corresponding format path stores one.

| Candidate chain | Body bytes | Versus W1 | Encode time* |
|---|---:|---:|---:|
| W1→CM (current route) | 697,759 | baseline | 11.31 s |
| LZ tokens→CM | 962,485 | +37.94% | 7.89 s total |
| LZ tokens→BWT→RLE2→CM | 932,296 | +33.61% | about 5.49 s total |
| LZ tokens→BWT→MTF→RLE2→CM | 999,296 | +43.22% | about 6.62 s total |
| LZ tokens→W1→CM | 961,663 | +37.82% | about 8.66 s total |
| LZ tokens without CM | 1,553,134 | +122.59% | about 0.18 s |

*Single local release runs; total times include LZ parsing where applicable and are not repeated medians. They are exploratory, not stable speed claims.

Other checks: direct raw CM gave 714,502 B (+2.40% vs W1). All LZ, LZ→CM, LZ→BWT variants, and LZ→W1 variants roundtripped. The BWT-after-LZ variants were checked through inverse RLE2, inverse MTF when applicable, BWT block decoding, and inverse LZ.

## Conclusion

On this text-heavy 4 MiB fixture, tokenizing first and then CM-coding is faster in these single runs but loses 34–44% in body size versus W1. Adding BWT after LZ did not close the gap; MTF made it worse. Therefore, do not force these paths for W1 inputs when archive size is the objective. Keep the existing router's size-based comparison for inputs where W1-fast does not return early. If speed becomes a priority, LZ→BWT→CM may be worth a separately gated speed mode, but it must not silently trade away size under the current policy.

This does not evaluate a tightly coupled LZMA-style token coder whose CM contexts separately model literals, match lengths, and distances; that would be a new codec and format path, not the current byte-stream LZ→CM pipeline. No code or v3 format change was made in this probe.
