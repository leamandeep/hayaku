# Hayaku

![Under development](https://img.shields.io/badge/status-under--development-c23a2b)

> Under development — APIs, config and UI may change.

Hayaku is a lightweight, pure-Rust alternative to GeoServer. Each workspace is a folder with one `workspace.toml`, serving raster tiles, vector overlays and a small admin UI.

![Hayaku admin — Welcome](docs/welcome.png)

## Benchmark

![Hayaku vs GeoServer benchmark](docs/benchmark.svg)

Same Docker host, same data, default settings. Hayaku wins on vector WFS (~74x lower p50), startup (~10x faster), memory (~4.2x less) and image size (~7.2x smaller). GeoServer is faster on raster WMS (61.6 vs 75.6 ms p50). Full method and tables: [`docs/benchmark-geoserver.md`](docs/benchmark-geoserver.md).

## Run

```bash
cargo run --release -- --port 3000
```

The server creates and uses `~/.hayaku` on first run. Pass a folder to use a different data root, or set `HAYAKU_WORKSPACES`.

```bash
hayaku --port 3000 D:\data\hayaku
```

- Admin UI: <http://localhost:3000/admin>
- Workspace preview: <http://localhost:3000/w/demo/>

## Layout

```text
~/.hayaku/
  settings.toml          # server-wide settings (port, tile cache)
  demo/
    workspace.toml       # layers for this workspace
    data/                # uploaded or bundled files (e.g. population_hex.tif)
```

The bundled demo workspace in this repo (`workspaces/demo`) includes `population_hex.tif`, a hexagonal population visualization derived from WorldPop 2020 data for Rwanda.
