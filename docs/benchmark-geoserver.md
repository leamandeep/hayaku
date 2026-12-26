# Hayaku vs GeoServer benchmark

Date: 2026-12-26
Hayaku: 0.1.0 (`hayaku-bench:latest`, built with `rust:1-bookworm`, Debian bookworm-slim runtime, 152 MB image)
GeoServer: 2.27.0 (official `docker.osgeo.org/geoserver:2.27.0` image, 1.09 GB, JDK 17, `-Xmx1g`, default settings)

Both servers ran as fresh Docker containers on the same Windows machine (Docker Desktop, WSL2) with the same host data directory bind-mounted read-only at `/data`. No CPU or memory limits were set on either container, and no tuning was applied to either server. Hayaku used its default settings (`max_concurrency` default, in-memory tile cache enabled; WMS bypasses the tile cache).

## Data

| Layer | Source | Size | Notes |
|---|---|---|---|
| `hex` (raster) | `population_hex.tif` | 144 KB | 1200x1055 RGB, DEFLATE COG, 3 overviews, EPSG:4326 |
| `austria` (vector) | `austria.gpkg` | 23 MB | 26,748 MultiPolygon features, EPSG:4326; converted from the 38 MB `austria_crops.geojson` with GDAL 3.12.1 (`ogr2ogr -f GPKG`) |

GeoServer was configured through its REST API with a GeoPackage datastore and a GeoTIFF coverage store pointing at the same files served by Hayaku.

## Method

- Client: Node.js HTTP client on the host with keep-alive, sequential and concurrent requests.
- Warmup: 8 requests per server per case before measuring.
- Sequential: 60 requests, reporting mean, p50, p95.
- Concurrent: 40 requests at concurrency 1, 160 requests at concurrency 8 and 32; reporting throughput (req/s) and p50/p95 latency.
- Raster case uses 512x512 WMS `GetMap` over Web Mercator (EPSG:3857), either 16 distinct windows tiling the dataset extent or the same full-extent map repeated.
- Vector case uses WFS 2.0 `GetFeature` with `COUNT=100` over the dataset extent, `application/json` output.
- Cold start / first request measured after `docker restart` of each container.

Requests used:

- Hayaku raster: `/ows/bench/wms?...LAYERS=hex&CRS=EPSG:3857&BBOX=...&WIDTH=512&HEIGHT=512&FORMAT=image/png`
- GeoServer raster: `/geoserver/bench/wms?...LAYERS=bench:hex&SRS=EPSG:3857&BBOX=...&WIDTH=512&HEIGHT=512&FORMAT=image/png`
- Hayaku vector: `/ows/bench/wfs?...TYPENAMES=austria&OUTPUTFORMAT=application/json&COUNT=100&BBOX=...`
- GeoServer vector: `/geoserver/bench/ows?...typeNames=bench:austria&outputFormat=application/json&count=100&bbox=...,EPSG:4326`

Caveat: raster response bytes differ because default styling and PNG encoding differ (Hayaku RGBA, GeoServer RGB; 237 KB vs 54 KB for the full 512x512 map). This benchmark compares endpoint latency/throughput, not pixel parity.

## Results

### Raster WMS GetMap 512x512 — 16 distinct windows

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | 78.2 ms | 61.6 ms |
| Sequential p50 | 75.6 ms | 61.6 ms |
| Sequential p95 | 96.3 ms | 67.9 ms |
| Concurrency 1 | 12.8 req/s, p50 75.9 ms | 17.7 req/s, p50 54.8 ms |
| Concurrency 8 | 69.1 req/s, p50 115.3 ms | 98.5 req/s, p50 74.5 ms |
| Concurrency 32 | 79.9 req/s, p50 371.7 ms | 132.1 req/s, p50 222.3 ms |

### Raster WMS GetMap 512x512 — same full map repeated

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | 87.2 ms | 24.6 ms |
| Sequential p50 | 87.4 ms | 23.8 ms |
| Sequential p95 | 95.2 ms | 29.6 ms |
| Concurrency 1 | 11.4 req/s, p50 87.9 ms | 38.5 req/s, p50 25.2 ms |
| Concurrency 8 | 56.0 req/s, p50 140.4 ms | 227.4 req/s, p50 32.4 ms |
| Concurrency 32 | 67.2 req/s, p50 438.0 ms | 280.2 req/s, p50 103.9 ms |

### Vector WFS GetFeature — 100 features (GeoJSON)

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Sequential mean | 14.2 ms | 1018.4 ms |
| Sequential p50 | 13.6 ms | 1010.8 ms |
| Sequential p95 | 18.2 ms | 1163.4 ms |
| Concurrency 1 | 69.2 req/s, p50 13.5 ms | 1.1 req/s, p50 916.9 ms |
| Concurrency 8 | 371.0 req/s, p50 22.8 ms | 4.6 req/s, p50 1678.8 ms |
| Concurrency 32 | 589.8 req/s, p50 44.2 ms | 7.6 req/s, p50 4094.0 ms |

### Cold start, first request, footprint (containers)

| Metric | Hayaku | GeoServer |
|---|---:|---:|
| Ready to serve after restart | 0.90 s | 8.65 s (WMS ready) |
| First WMS GetMap | 116.6 ms | 490.0 ms |
| First WFS GetFeature 100 | 14.3 ms | 1644.7 ms |
| Container memory after full rerun | 226 MiB | 953.7 MiB |
| Docker image size | 152 MB | 1.09 GB |

## Raster WMS implementation

- `src/tiles/raster.rs`: `render_xyz` output rows render in parallel with rayon into a flat RGBA buffer.
- `src/tiles/raster.rs`: EPSG:4326 transform is computed separably (lon per column, lat per row).
- `src/tiles/raster.rs`: decoded TIFF tiles are stored in a flat grid instead of a `HashMap`.
- `Cargo.toml`: added `rayon` (shared global thread pool; no per-request thread spawning).

Verification: full 512x512 WMS PNG is byte-identical to the original output (`sha256 9ddb5220...`), and `cargo test --release` passes (11 tests).

## Findings

1. Vector WFS is Hayaku's decisive win in containers too: 14.2 ms vs 1018.4 ms sequential (~72x), and 589.8 vs 7.6 req/s at concurrency 32. GeoPackage is loaded into memory at startup, while GeoServer pays per-request GeoPackage/GeoTools overhead.
2. GeoServer is faster on raster WMS in the container run: 61.6 vs 78.2 ms sequential on varied windows, 24.6 vs 87.2 ms on the repeated full map, and higher concurrency throughput. Its smaller RGB PNG and JAI/ImageIO path keep per-response cost lower; Hayaku's RGBA PNG is ~4.4x larger for the full map.
3. Hayaku starts much faster inside the container (0.90 s vs 8.65 s), uses ~4.2x less memory (226 MiB vs 953.7 MiB after load), and ships a ~7.2x smaller image (152 MB vs 1.09 GB).
4. Hayaku raster was slower in the container run (78.2 ms mean vs 47.3 ms native on the same varied-window case), while GeoServer stayed close to its native timing (61.6 vs 58.9 ms). The remaining raster bottleneck in containers is per-request tile work/file access; parallel row rendering and separable 4326 transforms are already in place.

## CLI release gaps observed

- `hayaku --help` is currently treated as a workspace root directory (no `--help` / `--version` flags). Add these before publishing the CLI.
- Existing CLI surface is `hayaku new <workspace> [root]` and `hayaku [root] --port <port>`; there is no install/package metadata beyond `cargo build --release`.
