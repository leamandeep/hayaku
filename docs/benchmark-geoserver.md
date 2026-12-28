# Hayaku vs GeoServer benchmark

Date: 2026-12-27
Hayaku: 0.2.0 (`hayaku-bench:new`, Debian bookworm-slim runtime, 143.4 MB image)
GeoServer: 2.27.0 (official `docker.osgeo.org/geoserver:2.27.0` image, 1.09 GB, JDK 17, `-Xmx1g`, default settings)

Both servers ran as fresh Docker containers on the same Windows machine (Docker Desktop, WSL2) with the same host data directory bind-mounted read-only at `/data`. No CPU or memory limits were set on either container, and no tuning was applied to either server. Hayaku used its default settings (`max_concurrency` default, in-memory tile cache enabled; WMS bypasses the tile cache).

## Data

| Layer | Source | Size | Notes |
|---|---|---|---|
| `hex` (raster) | `population_hex.tif` | 144 KB | 1200x1055 RGB, DEFLATE COG, 3 overviews, EPSG:4326 |
| `austria` (vector) | `austria.gpkg` | 23 MB | 26,748 MultiPolygon features, EPSG:4326 |

GeoServer was configured through its REST API with a GeoPackage datastore and a GeoTIFF coverage store pointing at the same files served by Hayaku.

## Method

- Client: Node.js HTTP client on the host with keep-alive.
- Warmup: 8 requests per server per case before measuring.
- Sequential: 20 requests, reporting mean, p50, p95.
- Concurrent: 16 requests at concurrency 1, 48 at concurrency 8 and 32; reporting throughput (req/s) and p50/p95 latency.
- Raster WMS: 512x512 `GetMap` over Web Mercator (EPSG:3857), either 16 distinct windows tiling the dataset extent or the same full-extent map repeated.
- Vector WMS: 512x512 `GetMap` over Austria in EPSG:4326 (4x4 windows), default styling for each server.
- Vector WFS: 2.0 `GetFeature` with `COUNT=100` over the Austria bbox, `application/json` output.
- Cold start: `docker restart`, wait for readiness, then measure first request.
- Memory: `docker stats --no-stream` after the cold requests.

Raster response bytes differ because default styling and PNG encoding differ (Hayaku RGBA, GeoServer RGB). This benchmark compares endpoint latency/throughput, not pixel parity.

## Results

### Raster WMS GetMap 512x512 — 16 distinct windows

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | **50.8 ms** | 58.7 ms |
| Sequential p50 | **48.9 ms** | 57.3 ms |
| Sequential p95 | **60.7 ms** | 63.3 ms |
| Concurrency 1 | **21.0 req/s, p50 45.0 ms** | 16.3 req/s, p50 58.8 ms |
| Concurrency 8 | 88.2 req/s, p50 86.8 ms | **112.1 req/s, p50 61.9 ms** |
| Concurrency 32 | 94.9 req/s, p50 288.9 ms | **153.4 req/s, p50 170.7 ms** |

### Raster WMS GetMap 512x512 — same full map repeated

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | 54.4 ms | **33.0 ms** |
| Sequential p50 | 53.2 ms | **32.9 ms** |
| Sequential p95 | 59.0 ms | **37.1 ms** |
| Concurrency 1 | 18.3 req/s, p50 52.6 ms | **30.4 req/s, p50 31.6 ms** |
| Concurrency 8 | 79.6 req/s, p50 94.8 ms | **220.9 req/s, p50 33.8 ms** |
| Concurrency 32 | 84.7 req/s, p50 311.7 ms | **243.3 req/s, p50 114.7 ms** |

### Vector WMS GetMap 512x512 — Austria, 16 windows

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | 226.5 ms | **79.0 ms** |
| Sequential p50 | 20.5 ms | **12.6 ms** |
| Sequential p95 | 712.1 ms | **322.8 ms** |
| Concurrency 1 | 3.7 req/s, p50 24.4 ms | **10.8 req/s, p50 20.5 ms** |
| Concurrency 8 | 3.8 req/s, p50 1882.9 ms | **29.7 req/s, p50 28.7 ms** |
| Concurrency 32 | 3.7 req/s, p50 6626.0 ms | **46.1 req/s, p50 59.1 ms** |

### Vector WFS GetFeature — 100 features (GeoJSON)

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | **7.3 ms** | 1079.0 ms |
| Sequential p50 | **7.0 ms** | 1087.9 ms |
| Sequential p95 | **10.6 ms** | 1271.9 ms |
| Concurrency 1 | **124.7 req/s, p50 7.6 ms** | 0.9 req/s, p50 1044.1 ms |
| Concurrency 8 | **213.5 req/s, p50 36.4 ms** | 4.4 req/s, p50 1793.6 ms |
| Concurrency 32 | **213.0 req/s, p50 119.2 ms** | 6.9 req/s, p50 4530.3 ms |

### Cold start, first request, footprint (containers)

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Ready to serve after restart | **0.56 s** | 8.48 s |
| First raster WMS GetMap | **80.9 ms** | 452.3 ms |
| First vector WMS GetMap | 2141.7 ms | **1062.4 ms** |
| First WFS GetFeature 100 | **35.5 ms** | 1432.9 ms |
| Container memory after cold requests | **31.0 MiB** | 693.6 MiB |
| Docker image size | **143.4 MB** | 1.09 GB |

## Findings

1. **Hayaku is far ahead on WFS**: 7.0 ms p50 vs 1087.9 ms (~155x faster) and 213 req/s vs 6.9 req/s at concurrency 32.
2. **Hayaku wins varied-window raster WMS sequentially** (48.9 vs 57.3 ms p50) and at concurrency 1, but GeoServer still leads on repeated full-map raster and high-concurrency raster throughput.
3. **GeoServer renders vector WMS faster** (79.0 vs 226.5 ms mean); Hayaku's vector WMS concurrency stays low because GeoPackage reads serialize on one SQLite connection.
4. **Hayaku starts ~15x faster, uses ~22x less memory and ships a ~7.6x smaller image** than GeoServer.

## Caveats

- Single run per metric on Docker Desktop (WSL2); host I/O and networking add variance.
- Raster/vector WMS output bytes differ due to default styling, so this compares endpoint behaviour rather than pixel-identical tiles.
- A three-way comparison including TerraServe is in [`docs/benchmark-terraserve.md`](benchmark-terraserve.md).
