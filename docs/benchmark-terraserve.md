# Hayaku vs GeoServer vs TerraServe benchmark

Date: 2026-12-27

| Server | Version / image | Notes |
|---|---|---|
| Hayaku | 0.2.0 (`hayaku-bench:new`, 143.4 MB) | Built with `rust:1-bookworm`, Debian bookworm-slim runtime, LTO release binary (9.3 MB), default settings |
| GeoServer | 2.27.0 (`docker.osgeo.org/geoserver:2.27.0`, 1.09 GB) | Official image, JDK 17, `-Xmx1g`, default settings |
| TerraServe | 0.3.7, commit `15b824a` (`terraserve-bench:latest`, 218 MB) | Built from repo `Dockerfile` (`rust:1-trixie` → `debian:trixie-slim`), `--wms-cache 0` for fair uncached compute |

All three ran as Docker containers on the same Windows machine (Docker Desktop, WSL2), with the same host data bind-mounted read-only at `/data`. No CPU or memory limits. Hayaku and TerraServe used their default settings except TerraServe's WMS render cache, which was disabled (`--wms-cache 0`) so the comparison measures rendering work rather than cache hits. A cached TerraServe run is noted separately below.

## Data

| Layer | Source | Size | Notes |
|---|---|---|---|
| `hex` (raster) | `population_hex.tif` | 144 KB | 1200x1055 RGB, DEFLATE COG, 3 overviews, EPSG:4326 |
| `austria` (vector) | `austria.gpkg` | 23 MB | 26,748 MultiPolygon features, EPSG:4326 |

## Method

- Client: Node.js HTTP client on the host with keep-alive.
- Warmup: 8 requests per server per case.
- Sequential: 20 requests, reporting mean, p50, p95.
- Concurrent: 16 requests at concurrency 1, 48 at concurrency 8 and 32; reporting throughput (req/s) and p50/p95 latency.
- Raster WMS: 512x512 `GetMap` over Web Mercator (EPSG:3857), 16 distinct windows or the same full map repeated.
- Vector WMS: 512x512 `GetMap` over Austria in EPSG:4326 (4x4 windows), default styling for each server.
- Vector WFS: `GetFeature` with `COUNT=100`, `application/json`. TerraServe does not implement WFS, so it is N/A there.
- Cold start: `docker restart`, wait for readiness endpoint, then measure first request.
- Memory: `docker stats --no-stream` after each container served the cold requests.

Raster response bytes differ due to each server's default styling/encoding (Hayaku RGBA, GeoServer RGB, TerraServe RGBA) — this measures endpoint latency/throughput, not pixel parity.

## Results

### Raster WMS GetMap 512x512 — 16 distinct windows

| Metric | Hayaku | GeoServer | TerraServe |
|---|---:|---:|---:|
| Sequential mean | 50.8 ms | 58.7 ms | **27.7 ms** |
| Sequential p50 | 48.9 ms | 57.3 ms | **26.4 ms** |
| Sequential p95 | 60.7 ms | 63.3 ms | **32.9 ms** |
| Concurrency 1 | 21.0 req/s, p50 45.0 ms | 16.3 req/s, p50 58.8 ms | **34.7 req/s, p50 27.6 ms** |
| Concurrency 8 | 88.2 req/s, p50 86.8 ms | 112.1 req/s, p50 61.9 ms | **161.4 req/s, p50 50.4 ms** |
| Concurrency 32 | 94.9 req/s, p50 288.9 ms | 153.4 req/s, p50 170.7 ms | **190.7 req/s, p50 140.1 ms** |

### Raster WMS GetMap 512x512 — same full map repeated

| Metric | Hayaku | GeoServer | TerraServe |
|---|---:|---:|---:|
| Sequential mean | 54.4 ms | **33.0 ms** | 34.5 ms |
| Sequential p50 | 53.2 ms | **32.9 ms** | 33.9 ms |
| Sequential p95 | 59.0 ms | 37.1 ms | **37.5 ms** |
| Concurrency 1 | 18.3 req/s, p50 52.6 ms | 30.4 req/s, p50 31.6 ms | **30.5 req/s, p50 32.1 ms** |
| Concurrency 8 | 79.6 req/s, p50 94.8 ms | **220.9 req/s, p50 33.8 ms** | 132.6 req/s, p50 59.2 ms |
| Concurrency 32 | 84.7 req/s, p50 311.7 ms | **243.3 req/s, p50 114.7 ms** | 185.5 req/s, p50 141.7 ms |

### Vector WMS GetMap 512x512 — Austria, 16 windows

| Metric | Hayaku | GeoServer | TerraServe |
|---|---:|---:|---:|
| Sequential mean | 226.5 ms | **79.0 ms** | 123.7 ms |
| Sequential p50 | 20.5 ms | 12.6 ms | **9.7 ms** |
| Sequential p95 | 712.1 ms | **322.8 ms** | 559.1 ms |
| Concurrency 1 | 3.7 req/s, p50 24.4 ms | 10.8 req/s, p50 20.5 ms | **6.2 req/s, p50 12.2 ms** |
| Concurrency 8 | 3.8 req/s, p50 1882.9 ms | **29.7 req/s, p50 28.7 ms** | 19.7 req/s, p50 28.9 ms |
| Concurrency 32 | 3.7 req/s, p50 6626.0 ms | **46.1 req/s, p50 59.1 ms** | 21.0 req/s, p50 77.0 ms |

Vector WMS latencies are bimodal: sparse windows render fast, dense windows dominate p95/mean. Hayaku's throughput stays flat across concurrency because GeoPackage reads serialize on one SQLite connection.

### Vector WFS GetFeature 100 features

| Metric | Hayaku | GeoServer | TerraServe |
|---|---:|---:|---:|
| Sequential mean | **7.3 ms** | 1079.0 ms | N/A |
| Sequential p50 | **7.0 ms** | 1087.9 ms | N/A |
| Sequential p95 | **10.6 ms** | 1271.9 ms | N/A |
| Concurrency 1 | **124.7 req/s, p50 7.6 ms** | 0.9 req/s, p50 1044.1 ms | N/A |
| Concurrency 8 | **213.5 req/s, p50 36.4 ms** | 4.4 req/s, p50 1793.6 ms | N/A |
| Concurrency 32 | **213.0 req/s, p50 119.2 ms** | 6.9 req/s, p50 4530.3 ms | N/A |

### Cold start, first request, footprint

| Metric | Hayaku | GeoServer | TerraServe |
|---|---:|---:|---:|
| Ready to serve after restart | 0.56 s | 8.48 s | **0.12 s** |
| First raster WMS GetMap | 80.9 ms | 452.3 ms | **40.2 ms** |
| First vector WMS GetMap | 2141.7 ms | **1062.4 ms** | 2258.8 ms |
| First WFS GetFeature 100 | **35.5 ms** | 1432.9 ms | N/A |
| Container memory after cold requests | 31.0 MiB | 693.6 MiB | **24.4 MiB** |
| Docker image size | 143.4 MB | 1.09 GB | 218 MB |

### Changes vs previous Hayaku run (`hayaku-bench:v020`)

| Metric | Previous | Current | Change |
|---|---:|---:|---:|
| Container memory | 110.9 MiB | **31.0 MiB** | 3.6x less |
| Docker image | 152.6 MB | **143.4 MB** | -9.2 MB |
| Ready after restart | 0.78 s | **0.56 s** | faster |
| Raster 16-window seq mean | 73.8 ms | **50.8 ms** | 1.45x faster |
| Vector WMS seq mean | 762.0 ms | **226.5 ms** | 3.4x faster |
| Vector WMS c32 | 10.2 req/s | 3.7 req/s | regression |
| WFS seq mean | 15.5 ms | **7.3 ms** | 2.1x faster |
| WFS c32 | 482.1 req/s | 213.0 req/s | regression |

### TerraServe default WMS cache (for reference)

TerraServe enables a 256 MiB `--wms-cache` by default. With defaults, repeated raster/vector WMS windows served from cache at ~0.8–1.1 ms p50 and 2,000–5,500 req/s. Hayaku's WMS path does not use its tile cache and GeoServer had no WMS cache configured, so the main tables disable it for an apples-to-apples compute comparison.

## Findings

1. **TerraServe is still the fastest raster and cold-start server**, at 27.7 ms on varied raster windows, 0.12 s ready time and 24.4 MiB memory. GeoServer is fastest on the repeated full-map raster case (33.0 ms mean, 243 req/s at concurrency 32).
2. **Hayaku raster is now between GeoServer and TerraServe sequentially** (50.8 ms vs 58.7 vs 27.7), but it loses on repeated full map and high concurrency. The raster decoded-tile cache helps; WMS still renders on the async reactor and isn't single-flighted.
3. **Hayaku vector WMS sequential improved 3.4x** (762 → 226 ms mean, p50 668 → 20 ms) via lazy R-tree reads, clipping and a blocking pool, but concurrency regressed. All GeoPackage reads are serialized by one `Mutex<Connection>`, and dense tiles re-read/parse WKB from the bind mount per request, so throughput stays at 3.7 req/s from c=1 to c=32.
4. **Hayaku keeps its decisive WFS advantage**, ~148x faster than GeoServer sequential (7.3 vs 1079 ms) and ~31x at concurrency 32, though WFS high-concurrency throughput also dropped from 482 to 213 req/s for the same SQLite serialization reason.
5. **Hayaku's footprint is now close to TerraServe and far below GeoServer**: 31 MiB vs 24 MiB vs 694 MiB after cold requests; 143 MB image vs 218 MB vs 1.09 GB. Readiness is 0.56 s vs 0.12 s vs 8.48 s.

## Caveats

- Same machine, single run per metric; Docker Desktop on Windows adds variable I/O and networking overhead.
- Different default styles/encodings produce different response sizes; raster/vector payloads are not pixel-identical.
- GeoServer uses its existing configured `bench` workspace and default styling; TerraServe uses `fixtures/styles/rgb.json` and `countries.vec.json`.
- Memory numbers are `docker stats` snapshots after the cold-request sequence, not peak RSS under sustained load.
- Raw JSON: `.tmp/bench/results-terraserve-new.json` and `.tmp/bench/cold-new.json`.
