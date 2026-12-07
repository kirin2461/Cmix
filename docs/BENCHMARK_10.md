# Benchmark: 10 files, mixed formats

## Corpus

Ten distinct project/corpus files, 2,511,665 raw bytes total. Nine extensions plus one extensionless file:

| File | Extension | Bytes |
|---|---:|---:|
| `app.log` | `.log` | 285,912 |
| `data.json` | `.json` | 139,583 |
| `exe.bin` | `.bin` | 706,720 |
| `source.py` | `.py` | 300,000 |
| `source.rs` | `.rs` | 12,487 |
| `text1m.txt` | `.txt` | 1,048,576 |
| `README.md` | `.md` | 5,820 |
| `Cargo.toml` | `.toml` | 409 |
| `index.html` | `.html` | 11,092 |
| `LICENSE` | none | 1,066 |

## Method

Compared actual multi-file archives containing the same `bench10/` tree:

- CMix v3, default settings (`mem_delta=0`, `lr=128`), including names, metadata, CRCs, the `.py` hybrid route, and the x86-64 ELF section-filter/zero-run route added in PR-046.
- ZIP/Deflate `-9`.
- GNU tar + gzip `-9`, bzip2 `-9`, xz `-9`, and zstd `-19` (single-threaded).

Three compression and extraction runs per method; times below are medians. Each archive was extracted and every output file was SHA-256 checked against the source. CMix additionally passed `cmix test`. Timings are wall-clock CLI timings on this host, 2 vCPU x86_64, Linux 6.1.190; they include process startup and output writes. External compressors were available as gzip 1.13, bzip2 1.0.8, xz 5.8.1, zstd 1.5.7, Info-ZIP 3.0. `7z` and Brotli CLI were unavailable.

## Results

| Method | Archive bytes | Of raw | Compress median | Extract median |
|---|---:|---:|---:|---:|
| **CMix v3** | **522,142** | **20.79%** | 5.692 s | 6.564 s |
| ZIP / Deflate -9 | 680,290 | 27.08% | 0.235 s | 0.070 s |
| tar + gzip -9 | 684,013 | 27.23% | 0.216 s | 0.054 s |
| tar + bzip2 -9 | 622,433 | 24.78% | 0.214 s | 0.139 s |
| tar + xz -9 | 531,836 | 21.17% | 0.883 s | 0.081 s |
| tar + zstd -19 | 558,920 | 22.25% | 0.905 s | 0.055 s |

CMix produced the smallest archive in this comparison: 9,694 bytes (1.82%) smaller than xz -9. With M1FF+RLE2 available to the existing size-based router, the latest three-run creation median is about 6.4× slower than xz; extraction is about 81.0× slower on this corpus. M1FF reduced the previous archive result by 30 bytes (0.0057%), with all ten-file roundtrips and deterministic output preserved. The executable-specific filter remains responsible for the larger earlier reduction; the M1FF gain is small and corpus-specific. The ratios come from one mixed set, not a general claim about all files or settings.

All six formats round-tripped byte-for-byte in all three runs. The archive includes the same paths and file payloads; CMix stores per-file CRC/size metadata, while ZIP and tar formats have their own container metadata.
