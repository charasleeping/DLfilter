# Search and collection benchmark review

## Decisions

Measurements used a local 459,699-work catalogue on Apple M5, arm64 macOS 27.0.1. The reference executable was built from the working tree immediately before the clear controls and ranked Random changes. Each experiment compared release binaries locally. The search harness checked complete response bodies for equality, including IDs, order, totals, scores, and card metadata.

Search figures below are milliseconds. Each number is the median of five round statistics, with 30 requests per workload and cache condition per round. Binary order alternated by round. “Uncached” means an empty **ranking-result entry** for that query; the process, prepared indexes, and filesystem could already be warm. A valid absent reference ID varied the cache key without changing the candidates. The warm measurement immediately repeated that query. The p95 uses the observed element at floor(0.95 × (n − 1)). All measurements concern this machine and snapshot.

| Isolated experiment | Median, reference → candidate | p95, reference → candidate | Decision |
|---|---:|---:|---|
| Exact product ID, uncached | 1.04 → 0.28 | 1.07 → 0.30 | Keep sparse ordering |
| Product-ID prefix, uncached | 1.08 → 0.28 | 1.10 → 0.29 | Keep sparse ordering |
| Rare title, uncached | 1.32 → 0.54 | 1.38 → 0.57 | Keep sparse ordering |
| Mixed query 女 魔法少女, uncached | 30.22 → 1.38 | 38.34 → 1.87 | Apply indexed terms before short substring checks |
| Two-character query 少女, uncached | 21.04 → 7.06 | 21.95 → 7.62 | Reject the full in-memory bigram index on memory grounds |
| Broad scored page one, uncached | 12.14 → 4.32 | 12.77 → 4.51 | Reject the bounded-heap path after testing pagination and reuse |
| Same scored page one, warm | 0.59 → 4.33 | 0.64 → 4.45 | Existing full ranking reuses cached scores |
| First page followed by second, uncached sequence | 13.17 → 17.19 | 14.52 → 18.18 | Full ranking wins over rebuilding on page two |
| Scored page five, uncached | 11.82 → 12.16 | 12.38 → 12.57 | Keep the full ranking |

Sparse ordering and mixed-term reordering won their target workloads in all five rounds. The inverse title-order array costs four bytes per catalogue work (about 1.75 MiB here). A separate 30-sample comparison of the two ordering algorithms used real title order and deterministic random candidate sets. At 1/8 density the bitmap scan took 1,888 µs versus 864 µs for sorting matches. At full density the scan took 1,311 µs versus 6,855 µs. The shipped cutoff is a conservative 1/8; candidate clustering can move the crossover. Dense keywords and empty browsing retain the established ordering path.

The transient bigram prototype used Unicode character pairs from titles and makers, included ID and supplemental-title candidates, and verified substring matches. Sampled resident memory reached 595 MiB versus 446 MiB. Both variants wrote 249,667,628 bytes of cache files, and preparation took 23.85 versus 23.18 seconds. The project’s existing 512 MiB search memory target ruled out enabling it by default. Short-only queries keep the substring path. The mixed-query improvement does not require the bigram index.

## Combined search build

The combined comparison at the selected 1/8 cutoff returned identical response bodies on all ten workloads. Uncached medians went from 1.14 to 0.28 ms for exact ID, 1.36 to 0.55 ms for rare title, 1.73 to 0.94 ms for a medium-density ID prefix, and 20.49 to 1.16 ms for the mixed query. All four workloads improved in every round. Both builds produced 249,667,628 bytes of prepared indexes. Under the wider workload, peak RSS reached 925 MiB on both builds (924.61 and 924.02 MiB respectively); this workload exceeds the historical 512 MiB target even on the baseline.

Unrestricted uncached browsing in that comparison moved from 1.71 to 1.84 ms. A final shortcut now copies the preordered newest-work IDs when the eligibility bitmap covers every catalogue work, and bypasses text processing when the query is empty. This removes one bitmap membership check per work while retaining linear output cost. The shortcut was added after the combined test run; its end-to-end latency is unverified.

## Background collection

The helper ran locally, produced deterministic titles, and made zero network calls. Each of five alternating rounds covered a fresh eight-title collection followed by an eight-title resume. Search requests ran throughout collection. Titles and rollback records lived in private caches. Figures describe the local scheduler and search, not DLsite network throughput.

| Measurement | Reference → candidate | Decision |
|---|---:|---|
| Fresh English collection, median first checkpoint | 495 → 211 ms | Keep SQL eligibility and ordered disk-backed pending queue |
| Resumed collection, median first checkpoint | 531 → 207 ms | Keep; faster in all five fresh and resumed rounds |
| Fresh collection, median search p95 during publication | 4.70 → 2.91 ms | Keep bounded publication; p95 improved in four of five rounds |
| Resumed collection, median search p95 during publication | 4.11 → 3.25 ms | Improved in four of five rounds |
| First newly visible title on fresh collection | 0.21 → 2.20 s | Expected trade-off for batching |
| Fresh collection throughput including startup, publication variants | 2.13 → 2.14 titles/s | No meaningful throughput change |

The old candidate scan returned 459,699 catalogue rows to Rust. SQL emitted 3,385 pending English work/language pairs on a fresh run and 3,377 after the first eight checkpoints. Across all three languages, an independent ordered comparison matched all 6,089 pairs and all 3,044 remaining pairs after marking alternate entries complete. The queue is materialized in SQLite temporary storage and consumed one row at a time. In a separate first-helper and high-water memory check, fresh/resumed time to first lookup was 476/492 ms before and 174/173 ms after. Peak RSS was 398 versus 393 MiB.

Each lookup is committed before publication. Visible changes accumulate for at most two seconds from the first change or eight new titles before requesting the search permits. Permit contention and indexing time can add to visibility latency. Empty lookups do not trigger publication. Pause, completion, and helper shutdown flush the pending changes. Restart tests cover both resuming and discarding a paused collection, including protection of previously collected titles.

## Reproduction

From the repository root, pass paths to two separately built release executables. The benchmark data directory must contain the five serving-catalogue files. Both comparison tools use disposable cache and preset directories.

```sh
python scripts/benchmark.py --baseline /path/to/before --candidate /path/to/after --output comparison.json --samples 30
python scripts/compare_collection.py --baseline /path/to/before --candidate /path/to/after --output collection.json
cargo run --release --locked --example benchmark_order -- database/works.sqlite
```

[Round measurements and parameters](search-collection.json) include warm timings and variation. Reported per-round RSS samples are distinct from process high-water RSS. The first five-round collection capture measured time to any visible benchmark title on resume, which can include a title from the previous run. Use fresh runs for the publication delay; the follow-up instrument measures visibility above the starting title count.
