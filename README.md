# Hayaku

![Under development](https://img.shields.io/badge/status-under--development-c23a2b)

> Under development — APIs, config and UI may change.

Hayaku is a lightweight, pure-Rust alternative to GeoServer. Each workspace is a folder with one `workspace.toml`, serving raster tiles, vector overlays and a small admin UI.

![Hayaku admin — Welcome](docs/welcome.png)

## Run

```bash
cargo run --release -- --port 3000 workspaces
```

- Admin UI: <http://localhost:3000/admin>
- Workspace preview: <http://localhost:3000/w/demo/>

## Layout

```text
workspaces/
  settings.toml          # server-wide settings (port, tile cache)
  demo/
    workspace.toml       # layers for this workspace
    data/                # uploaded or bundled files (e.g. population_hex.tif)
```

The demo workspace includes `population_hex.tif`, a hexagonal population visualization derived from WorldPop 2020 data for Rwanda.
