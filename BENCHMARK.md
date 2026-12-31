# TokReef 1.0.0 performance checks

[简体中文](BENCHMARK.zh-CN.md) · [Project](README.md)

## Memory follow-up

With the monitoring endpoint disabled, the same x86_64 host ran three 10-minute phases at 100 requests per second. Idle intervals lasted 90, 90 and 180 seconds. Values are process PSS medians in MiB over the final 30 seconds of each idle interval.

| System disk | First | Second | Third |
| --- | ---: | ---: | ---: |
| Previous static musl binary | 112.73 | 209.68 | 288.31 |
| Updated GNU binary with optional launcher settings | 16.27 | 16.40 | 16.39 |

Instrumentation, linking and startup settings all changed. No single change explains the full difference. With the metrics fix alone, a musl memory-backed screening run ended the three pauses at about 48.7, 61.9 and 82.0 MiB.

- With one scrape per second on the system disk, another process sharing the executable exited. PSS varied by 8.19 MiB, just over the 8 MiB target, while end-of-pause RSS varied by 0.65 MiB. A separate executable copy on memory-backed storage ran five 10-minute phases followed by a final 10-minute pause. Idle PSS medians ranged from 25.92 to 26.84 MiB.
- After pausing scrapes for 30 minutes on memory-backed storage, the first read took 0.697 ms and covered the intervening requests.
- In another 30-minute system-disk test with monitoring and the optional launcher settings, 179,989 of 180,000 calls succeeded. P95 was 9.821 ms and P99 was 15.180 ms. Eleven 503s occurred in one second due to pre-dispatch registration timeouts. No charge was applied. The zero-rejection goal was missed.
- Five alternating runs per build with four workers gave median throughput of 318.043 and 320.233 successful requests/s, P95 of 19.122 and 18.922 ms, and P99 of 24.226 and 24.060 ms for the previous and updated builds respectively. The relative performance checks passed. P95 remained above the original 17.21 ms target.

- The same GNU executable ran for 30 minutes at 100 requests/s in each mode. Direct startup yielded median process PSS of 178.24 MiB, P95 of 9.603 ms and no 503s. With the launcher, median PSS was 26.83 MiB, P95 was 9.821 ms and there were eleven 503s. Sequential trials under varying disk conditions cannot establish whether the settings contributed to the rejections. The launcher remains optional.

The following sections retain the earlier measurements from before the memory changes.

## Thirty minutes on the system disk

Tested on 2026-12-29 with one native Linux x86_64 gateway, CPU affinity restricted to four of eight logical CPUs, about 16 GB RAM and an ext4 system disk. SQLite used WAL and FULL synchronization. The load driver and simulated upstream ran on the same host over loopback. These results apply to this setup.

| Planned requests/s | Successful / planned | Unsent | 429 | 503 | P50 | P95 | P99 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 179,998 / 180,000 | 0 | 0 | 2 | 5.621 ms | 9.699 ms | 14.809 ms |

The success rate of 99.9989% met the 99.9% threshold and P99 stayed under 100 ms. The zero-overload-rejection target was missed. Both 503s occurred in the first minute during the second with the highest observed average write wait of 7.123 ms. One-second samples cannot establish the cause. All requests in the remaining 29 minutes succeeded. Of 1,800 queue samples, 17 showed a waiter. Peak sampled depth was one with no sustained buildup.

Combined gateway and load driver RSS peaked at 200.27 MiB. The first and last five-minute medians were 67.4 and 194.6 MiB. A longer run and a post-load idle interval are needed to assess retention.

The test rotated 48 synthetic employees through Chat Completions with local observation enabled. Each simulated response reported 100 input and 20 output tokens. After 1,000 warm-up calls, 32 slots scheduled one request every 10 ms. Calls more than 100 ms late counted as unsent. Latency runs from actual launch to the end of a successful response. P99 including scheduling delay was 15.390 ms.

The load tests raised per-employee limits except when testing defaults. The gateway retained its 64 concurrent request limit. Defaults permit 60 requests per minute and four in flight per employee. Measure your own production capacity separately.

## Concurrency and recovery

Five runs with four workers each used 30 seconds of warm-up and at least 60 seconds and 10,000 measured requests. Median successful throughput was 322.921/s, P95 was 19.106 ms and P99 was 23.906 ms. The historical 17.21 ms P95 target was missed.

| Scenario | Successful / planned | 429 | 503 | Unsent | P95 ms | P99 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Default burst of 64 | 64 / 64 | 0 | 0 | 0 | 207.063 | 217.027 |
| 1 workers | 2,000 / 2,000 | 0 | 0 | 0 | 10.135 | 14.869 |
| 16 workers | 2,000 / 2,000 | 0 | 0 | 0 | 65.268 | 73.59 |
| 64 workers | 2,000 / 2,000 | 0 | 0 | 0 | 241.032 | 256.242 |
| 128 workers | 74 / 2,000 | 1925 | 1 | 0 | 195.407 | 200.99 |
| Before burst, 100/s | 1,000 / 1,000 | 0 | 0 | 0 | 13.352 | 20.232 |
| Burst, 200/s | 6,000 / 6,000 | 0 | 0 | 0 | 17.576 | 26.007 |
| Recovery, 100/s | 1,000 / 1,000 | 0 | 0 | 0 | 10.427 | 15.869 |
| Streaming, 40 ms | 400 / 400 | 0 | 0 | 0 | 53.013 | 56.892 |
| One 500 ms stream per 8 calls | 800 / 800 | 0 | 0 | 0 | 509.152 | 514.447 |

The default 64-request burst ran once. Fixed concurrency used 2,000 calls per level without pacing or retries. With 128 workers, fast rejections above the global limit of 64 shorten the run, so this sample cannot estimate sustained capacity. The burst steps lasted 10, 30 and 10 seconds at 100, 200 and 100 requests/s. Stream timing includes the entire response.

Including warm-up, 180,998 provider calls matched 180,998 usage records and unique IDs. Debits matched per employee. No receipts were left unresolved. A separate test stopped the process after the provider received a request. The 200 completed requests before and after the restart were each charged once. The interrupted call went to manual review without replay or automatic debit.

## Simulated review only

The native Linux checks completed all 1,500 calls per mode. P95 was 9.174 ms with protection off, 9.674 ms with hybrid observation, 9.065 ms with full observation and 59.577 ms with full enforcement.

Separate OrbStack ARM64 volume tests used 100 warm-up calls and 1,500 measured calls at 100/s per mode. The simulated reviewer waited 50 ms. Every fifth hybrid input triggered review. Observe runs in the background. Enforce waits for a decision. No external review provider was contacted.

| Mode | Successful / planned | P95 ms | P99 ms | Review calls including warm-up |
| --- | ---: | ---: | ---: | ---: |
| Off | 1500 / 1500 | 5.664 | 7.231 | 0 |
| Local observe | 1500 / 1500 | 6.223 | 9.974 | 0 |
| Hybrid observe | 1500 / 1500 | 7.851 | 12.945 | 320 |
| Full observe | 1500 / 1500 | 7.605 | 11.792 | 1600 |
| Full enforce | 1500 / 1500 | 59.335 | 61.035 | 1600 |

The table shows the isolated repeat. During an earlier run that overlapped with image compilation the driver missed 536 hybrid observe, 207 full observe and 151 full enforce calls. These were excluded from successful counts. Use a dedicated environment to validate your own load.
