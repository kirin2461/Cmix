# Chunked compression: what is already implemented and what was measured

Date: 2026-12-07.

## Existing implementation

CMix already has two levels of chunking:

1. BWT transforms each file in 1 MiB blocks in `bwt::encode_blocks`; blocks are encoded in parallel and their BWT records are concatenated in order.
2. `format::compress_step` uses `cm::compress_pieces` only when the entropy-coder input exceeds 4 MiB. Independent pieces start with fresh CM models; each result is a self-delimiting CM block, and encoded blocks are concatenated for the existing sequential decoder. `piece_len` targets roughly half the stream, rounded to 512 KiB.

This gives parallelism but resets learned context at piece boundaries. The proposal to independently compress chunks and merge them is therefore partly present already. A different proposal—run the *file-level mode router* on each source chunk—would need a new v3 body/container representation, as the current router selects one mode per file.

## Fresh direct-CM chunk probe

Ran `cargo run --release --example piece_tradeoff -j 1`. This compares `cm::compress` with explicit `cm::compress_pieces` on the three checked-in files below. Each chunked result was decompressed and compared byte-for-byte. **These are CM payload microbenchmarks, not full archive results; they do not include file-level routing or container overhead.**

| Input | Whole size/time | 256 KiB pieces | 512 KiB pieces | 1 MiB pieces |
|---|---:|---:|---:|---:|
| `text1m.txt` (1,048,576 B) | 178,126 B / 3.09 s | 195,566 B (+9.79%) / 1.88 s (1.64×) | 188,217 B (+5.67%) / 1.92 s (1.61×) | 178,126 B (+0.00%) / 3.04 s (1.02×) |
| `source.py` (300,000 B) | 56,940 B / 0.93 s | 58,440 B (+2.63%) / 0.77 s (1.21×) | 56,940 B (+0.00%) / 0.95 s (0.98×) | 56,940 B (+0.00%) / 0.87 s (1.07×) |
| `app.log` (285,912 B) | 17,842 B / 0.61 s | 18,763 B (+5.16%) / 0.54 s (1.13×) | 17,842 B (+0.00%) / 0.60 s (1.02×) | 17,842 B (+0.00%) / 0.54 s (1.13×) |

For files that actually split, resetting CM state trades compression ratio for speed: the strongest measured speedup here (1.64×) costs 9.79% on the payload. At 512 KiB the prose payload grows 5.67%; the smaller files do not split at that setting. One-MiB pieces do not split any sample, so they show no size change.

## Large-file route-per-chunk probe

The only checked-in corpus fixture larger than 4 MiB is `text4m.txt` (4,194,537 B). The ordinary whole-file router selected mode 11 (W1), with a 697,759 B body (10.706 s in the release probe). To test the user's distinct proposal, the existing router was invoked separately on each source chunk; each chunk was decoded with its selected mode, concatenated, and compared byte-for-byte with the source. The estimate charges a 4-byte chunk count and 9 bytes per record (`raw_len`, `mode`, `body_len`) but is not yet a serialized archive mode.

| Chunk size | Chunks / chosen modes | Routed bodies + frame | vs whole-file body | Probe elapsed* |
|---|---|---:|---:|---:|
| 512 KiB | 9 / eight W1 + one raw | 811,067 B | +16.24% | 24.857 s |
| 1 MiB | 5 / four W1 + one raw | 749,712 B | +7.45% | 24.858 s |
| 2 MiB | 3 / two W1 + one raw | 718,177 B | +2.93% | 23.506 s |

*Sequential experimental loop, including a fresh router probe for every chunk; not comparable to the full-file one-pass time and not a parallel implementation. All three reassembled outputs roundtripped exactly.

The normal 4 MiB `compress_step` policy did **not** participate for this file: the whole-file router chose W1, whose encoder bypasses `compress_step`. Separate direct-CM chunk tests above did cross the threshold, but were payload-level experiments. Neither test is a full archive result.

## Decision

Do not enable per-source-chunk routing for this file: even 2 MiB chunks plus modest framing are 2.93% larger than whole-file routing; finer chunks regress more. This is a measurement on the only available >4 MiB checked-in fixture, not a general result. No production code or archive format changed. For future larger-file trials, retain whole-file routing as the fallback, parallelize chunk probes/encodes if testing speed, charge real v3 framing and metadata, and require a complete archive roundtrip before integration.
