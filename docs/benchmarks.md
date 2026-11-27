# Performance benchmarks

Measured November 27, 2026 on an Apple M2 with 16 GiB of RAM, macOS 27.2.1, Rust 1.84.1 and Swift 6.4.2.

`scripts/benchmark.sh core` builds and runs an optimized Rust test executable. It creates a fresh on-disk SQLite store with 1,000 synthetic conversations and 10,000 finalized messages, producing 10,000 chunks. It measures 100 first-page queries per mode after 10 warmups. All results were local. The hybrid measurement uses synthetic 384-dimensional vectors to exercise storage, cosine distance and fusion without measuring model inference.

| Mode | p50 | p95 | Target |
|---|---:|---:|---:|
| Keyword | 11.99 ms | 12.38 ms | < 500 ms |
| Hybrid retrieval with synthetic vectors | 91.59 ms | 123.75 ms | < 500 ms |

The benchmark process peaked at 8,765,440 bytes RSS. Preloading the synthetic corpus and vectors took 76.92 seconds. Corpus setup runs separately from query measurements and includes each fixture's SQLite writes.

`scripts/benchmark.sh idle` starts a debug workspace with a temporary store, capture paused and the local browser bridge available. It waits 60 seconds before exiting. This measures the process across launch and the idle interval, with no active provider session. The observed run used 0.49 seconds of user CPU and 0.17 seconds of system CPU across 62.39 seconds, averaging 1.06% of one core. Maximum RSS was 120,455,168 bytes. The app completed the measurement; the first wrapper run then encountered a shell parsing error because the script was edited while that invocation was running.

Real capture latency, BGE inference latency, concurrent indexing responsiveness and the 100,000-chunk dataset remain unmeasured. Workspace-level measurements are tracked in T71.

## Workspace

`scripts/benchmark.sh workspace` used an on-disk fixture with 100 boards, 1,000 conversations, 10,000 keyword chunks, 100 saved plans and 100 open tasks. Each measurement used 100 samples after 10 warmups. Rediscover used warm SQLite reads with intelligence disabled and no embeddings.

| Operation | p50 | p95 |
|---|---:|---:|
| Board list | 0.064 ms | 0.079 ms |
| Board detail queries | 0.112 ms | 0.156 ms |
| Rediscover in keyword mode | 0.617 ms | 0.667 ms |

Peak process RSS was 9,322,496 bytes. These timings exclude SwiftUI rendering and semantic rediscovery. The IP-denied test suite passed with Disabled intelligence.
