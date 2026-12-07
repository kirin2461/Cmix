# BWT post-transform experiments (exploratory; not archive results)

Date: 2026-12-07. This experiment evaluates byte payloads with CMix's current range coder; it does **not** change the v3 format or the production router.

## Method and limits

Used the seven named files in `target/bench10/bench10/` and the current `bwt::encode_blocks` output (including its block count, lengths, and primary indices). For each file, applied the transform to that serialized BWT stream, then compressed the payload with `cm::compress(Config::default())`. For each chain, decompressed and inverted every transform and verified the exact serialized BWT bytes; BWT block decode was also checked against the original file. Sizes below are compressed payload sizes only: **not complete archive sizes**, with no archive names/metadata/CRCs, and no repeated full-archive timing. The timings are one local pass per candidate and are exploratory, not stable performance rankings.

Candidates:

- `BWT`: serialized BWT blocks sent directly to CM.
- `MTF`, `M1FF`, `MTF2`: recency transforms over that same byte stream. M1FF moves list position 2 to front and positions >2 to position 2. MTF2 additionally moves position 2 to front only when the preceding transformed index was 0.
- `+RLE2`: current varint zero-run transform after the corresponding recency transform.
- `+RUNA/B`: bzip2-style binary RUNA/RUNB digits for zero runs. For this probe only, symbols were serialized as little-endian u16 before the existing byte-oriented CM coder; this is not a dedicated integer-symbol entropy coder and should not be interpreted as a fair production-quality RUNA/B implementation.

## Compressed payload bytes

Percentages are relative to direct BWT→CM payload size for that same file.

| File | BWT | MTF+RLE2 | M1FF+RLE2 | MTF+RUNA/B | Best measured |
|---|---:|---:|---:|---:|---|
| `exe.bin` | 303,371 | 306,262 (+0.95%) | 304,434 (+0.35%) | 311,586 (+2.71%) | BWT |
| `data.json` | 1,609 | 1,156 (−28.15%) | 1,408 (−12.49%) | 1,283 (−20.26%) | MTF+RLE2 |
| `app.log` | 8,286 | 8,718 (+5.21%) | 9,926 (+19.79%) | 10,689 (+29.00%) | BWT |
| `index.html` | 4,549 | 4,189 (−7.91%) | 4,176 (−8.20%) | 4,329 (−4.84%) | MTF2+RLE2: 4,161 (−8.53%) |
| `source.py` | 59,345 | 56,022 (−5.60%) | 55,756 (−6.05%) | 57,237 (−3.55%) | M1FF+RLE2 |
| `source.rs` | 4,221 | 3,675 (−12.94%) | 3,673 (−12.98%) | 3,816 (−9.59%) | M1FF+RLE2 |
| `text1m.txt` | 211,149 | 201,121 (−4.75%) | 200,812 (−4.90%) | 205,736 (−2.56%) | M1FF+RLE2 |

The individual alternatives often trade off sharply by content: the executable and log regress while JSON/code/text improve. RUNA/B loses with this u16-to-byte serialization and existing byte-model coder, so this implementation is rejected; a native symbol coder would be a distinct future test. M1FF+RLE2 edges normal MTF+RLE2 on three text/code examples, but the differences are modest (0.3–1.1% of those payloads), while log and binary data are poor candidates. This is insufficient evidence to replace the current per-file chooser or to claim an archive-level gain.

## Existing-router integration and full archive result

M1FF+RLE2 was added as candidate mode 14 (mode 15 with E8E9) in the existing whole-file, size-based probe. It is not forced by extension: the router emits it only when its complete candidate body is smaller. V3 metadata uses `m`/`M`; the decoder dispatches by stored flags and applies the inverse M1FF chain. Version 2 syntax and mode parsing are unchanged. Contract coverage now asserts that the checked-in `source.rs` selects M1FF, roundtrips, and that v3 metadata roundtrips both markers.

On the exact 10-file archive (`target/bench10/bench10`, 2,511,665 raw bytes), three runs produced **522,142 B** each, byte-identical. This is only **30 B (0.0057%) smaller** than the 522,172 B baseline; it does not approach the overall −5% goal. Creation median was 5.692 s, extraction median 6.564 s. Each run passed `cmix test` and SHA-256 verification of all ten extracted files. Selected modes include M1FF for `README.md`, `index.html`, and `source.rs`; the archive-level delta stays tiny because the router already chose other strong candidates for the larger files.

Tests after integration: `format_contract` 17/17, `lib` 26/26, and the M1FF+RLE2 property roundtrip passed; the format contract includes the existing v2-reader test. This is the actual archive result, separate from the earlier payload-only table. Keep M1FF as a safe no-regression router option, but continue searching for materially larger gains. BBWT, buffer reuse, and a native integer-symbol RUNA/B coder remain unimplemented and unmeasured.
