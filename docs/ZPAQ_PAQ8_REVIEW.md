# ZPAQ and PAQ8: architecture review and CMix takeaways

Reviewed 2026-12-07. This is a source/specification review, not a benchmark of ZPAQ or PAQ8 executables. Neither `zpaq` nor `paq8`/`paq8l` is installed in the workspace PATH. References are listed at the end.

## Executive summary

- **PAQ8** is primarily a bitwise prediction engine: many specialized context experts emit next-bit probabilities; adaptive mixers combine them; secondary probability maps calibrate the final prediction; an arithmetic coder emits bits. Its strength comes from combining diverse predictors, not from a single transform.
- **ZPAQ** is both a container standard and a configurable compression system. The format stores enough model structure, context-generation bytecode (ZPAQL), and optional postprocessor bytecode for a generic decoder to reproduce the stream. It also adds independently recoverable blocks, named segments, integrity checks, and an append-only journaling/deduplication archive mode.
- **CMix already implements several PAQ ideas** (bitwise range coding, adaptive context models, a mixer, probability maps, match/word/sparse experts) and multiple ZPAQ-like routing ideas (raw/LZ/BWT/hybrid choices, independent files and BWT blocks). The most transferable remaining ideas are a PAQ-style sparse/noncontiguous predictor, careful match-confidence gating, random-data early bypass, and ZPAQ-style content-defined fragmentation if incremental deduplication is a product goal. Copying full PAQ8/ZPAQ machinery would be a large speed, memory, and format-compatibility tradeoff.

## PAQ8 findings

The PAQ family predicts the input one bit at a time and arithmetic-codes each bit from the probability assigned by a set of models. PAQ differs from a single order-n model by mixing predictions from many different contexts. The PAQ8L study describes 552 prediction models in its general configuration, followed by a learned mixer and an adaptive probability map (APM). The first-layer mixer is sparsely trained: only the active experts/weights are updated per bit, which makes the ensemble practical compared with training every weight on every bit. PAQ8L also chooses specialized model families based on file type; the Hutter-prize PAQ8 variants add stronger word/dictionary modeling for text but sacrifice generality.

Useful architectural concepts:

1. **Complementary contexts.** Contiguous n-grams are combined with sparse contexts (selected previous bytes with gaps), word contexts, run models, and match predictions. These predictors fail on different data patterns, so mixing can help even when an individual expert is weak.
2. **Match confidence and gating.** A match expert predicts continuation of a previously observed context; confidence grows with match length. Some variants gate or suppress other experts on very long matches to save compute.
3. **Adaptive mixing, not just fixed selection.** Online logistic weights let the model learn which expert is useful in the current context. PAQ8 uses a deterministic selection/gating scheme to limit the active weight updates and reduce cost.
4. **APM/SSE calibration.** A secondary estimator uses both the mixer prediction and a small context to correct systematic over- or under-confidence before arithmetic coding.
5. **Specialist models.** x86, image, sparse/binary, and word models are enabled only where appropriate; this is a key reason PAQ is not one universal generic context table.

CMix comparison from the current source: `model.rs` already has bitwise prediction, six byte-order context tables, match/word/sparse and byte-class/distance-related experts, adaptive mixer weight sets, repeat-distance state, and multiple adaptive probability maps. It is not a PAQ8 clone, but the broad design family is the same. The useful work is therefore an ablation-tested new predictor/context, not simply “add a mixer” or increase every model table.

## ZPAQ findings

### Compression model and format

ZPAQ does not mandate one compression algorithm. Its block header describes a linear component graph (up to 255 components), a ZPAQL program (`HCOMP`) that computes contexts, and optionally a postprocessor (`PCOMP`). Components include CM, ICM, MATCH, ISSE, SSE, AVG, MIX2, and MIX. Prediction is bitwise and arithmetic-coded. Context generation and postprocessing are part of the compressed representation, so a generic decoder can run newer model configurations without hardcoding each compressor version.

The standard has independently decompressible blocks; segments inside a block are decoded in sequence and can represent files or file fragments. Integrity can be checked per segment/block. On x86, the reference implementation can JIT-translate ZPAQL to native code; otherwise it interprets the VM. This self-description is powerful but introduces a VM, validation, resource limits, bytecode versioning, and a much larger security surface.

### Routing and block strategies

The reference zpaq utility exposes levels that trade speed/memory for compression. Its documented methods range from LZ77 (hash-chain or suffix-array matching) through LZ77/BWT with low-order CM for selected data, to a higher-order context-mixing model with over 20 bit-prediction components. It detects data that is already compressed/uncompressible on several levels and bypasses expensive modeling. E8E9 is used when x86 code is detected. Independent blocks are compressed in parallel.

For journaling backups, ZPAQ uses rolling/content-dependent fragments (nominal average 64 KiB), hashes them for deduplication, then groups unmatched fragments by type into larger compression blocks. Its docs describe default block scales of 16 MiB or 64 MiB depending on method. This is a backup/deduplication strategy, not evidence that arbitrary small independent chunks improve a standalone archive's ratio.

### Compatibility and project relevance

ZPAQ's compatibility strategy is “store the decoder/model description with the data.” CMix's explicit requirement is instead to keep writing v3 and keep reading v2/v3. Adopting a ZPAQL-like VM would be a major new format and security project, not a low-risk compression tweak. The better immediate takeaway is the separation of concerns: per-block codec description, strict bounded decoding, clear independent block boundaries, and integrity checks.

## Implications for CMix experiments

1. **Do not port PAQ8 wholesale.** It is memory- and CPU-intensive, and source-level PAQ8L is GPL-licensed. Study the ideas; avoid copying implementation code unless the project deliberately accepts that license.
2. **Ablate one model at a time.** Likely candidates: one or two sparse contexts useful on binary/code data; a PAQ-style match-length confidence schedule; alternative calibration/gating only if it improves a held-out corpus. Each must be evaluated on the fixed full archive, not only predictor scores.
3. **Keep specialist routing conservative.** ZPAQ and PAQ both use data detection and specialized paths. CMix already has this pattern (ELF/E8E9, W1/hybrid, MTF/BWT, LZ); add a route only when its complete framed body beats the incumbent.
4. **Random/incompressible bypass.** ZPAQ's early “store directly” decision is a useful speed/memory guard. CMix already compares raw and coded candidates, though a cheap entropy/compressibility probe could avoid running expensive branches on obvious random data; test whether probe cost pays back.
5. **Chunking must match the use case.** ZPAQ content-defined fragments solve deduplication and recovery, then larger blocks recover compression context. They should not be confused with resetting the model every few hundred KiB. CMix's own measurements showed ratio loss when independent CM states were forced on small pieces.
6. **If experimenting with a ZPAQ-like self-description, scope it separately.** First design a bounded declarative model identifier/config grammar rather than an arbitrary executable VM, and put it under a new format version/mode. Do not change the v2/v3 readers or emit new semantics under an old mode id.

No ZPAQ/PAQ8 code was imported; no compatibility or production code was changed as part of this review.

## References

- Matt Mahoney, [ZPAQ Open Standard, Level 2](https://mattmahoney.net/dc/zpaq201.pdf) — format, components, bytecode contexts, postprocessing, block/segment semantics.
- Matt Mahoney, [The ZPAQ Compression Algorithm](https://mattmahoney.net/dc/zpaq_compression.pdf) — compression methods, block grouping, routing, JIT, backup/dedup design.
- ZPAQ official site, [features and compatibility](https://mattmahoney.net/zpaq/) and [manual/source](https://github.com/zpaq/zpaq/blob/master/zpaq.pod) — operating modes, fragments, integrity, memory/speed tradeoffs, libzpaq.
- Byron Knoll and Nando de Freitas, [A Machine Learning Perspective on Predictive Coding with PAQ](https://arxiv.org/abs/1108.3298) — PAQ8L architecture, model mixer, expert selection and online learning.
- [PAQ8L source mirror](https://github.com/JohannesBuchner/paq/blob/master/paq8l/paq8l.cpp) — implementation and licensing header (GPL lineage); use for study, not code reuse without a license decision.
