# Project: Hayaku

Hayaku (Japanese for “quickly”) is a lightweight, extensible alternative to GeoServer. Its identity is fast, efficient, no hassle, nothing to learn. The philosophy: simplify complicated things. If you can do it, you should be able to explain it to anyone. No BS.

## Reference files

- Feature roadmap & GeoServer 3.0 mapping: `feature.md` (read it for phased scope, vector data coverage, and GDAL fallback rules).

## Core principles

- Simple over complete. Do not rebuild GeoServer’s complexity. Say no to features that add hassle.
- Lightweight and efficient by default.
- Nothing to learn. Sensible defaults for everything. Users override only when they want to.
- Extensible through plugins, not through a bloated core.

## Architecture

### One file per project

Every project has a single toml config file in the project folder. That file is the source of truth for all settings: layers, data sources, styling, and plugins. No scattered settings, no hidden state.

### Live updates

When the toml file changes, Hayaku picks up the change and shows the update right away. No manual restart, no redeploy.

### Plugin system

The core stays small. Extra capabilities come from plugins. Installing a plugin should be as easy as adding a single file, with no complicated setup.

### Simplified UI

A minimal UI lets users change settings without touching the file. Changes made in the UI are written back to the toml file, so the file and the UI always agree. The UI must never become a headache: few options, clear names, sensible defaults.

### Code splitting & folder layout

Split code into clear, domain-named folders and files with descriptive names. Never dump everything into a single folder or giant module:

```text
src/
  config/       # project.toml parsing, validation, watcher, reload state
  tiles/        # COG/async-tiff reader, tile cache, PNG/JPEG encoding
  vector/       # GeoPackage (and later PostGIS / feature readers)
  server/       # Axum routes, headers, minimal preview page
  plugins/      # trait boundaries, registry, discovery
```

## Tech stack

- Language: Rust.
- Backend: Axum, on tokio. Small memory footprint and simple to use.
- COG reading: `async-tiff` in-process as the primary pure-Rust path for tiled TIFFs and COGs (local via `object_store::LocalFileSystem`, remote via HTTP range requests).
- Reference and fallback: GDAL stays out of the server runtime by default (no shelling out to `gdal` / `gdal_translate` per request). Use the installed GDAL 3.12.1 CLI in tests/benchmarks for parity checks, and only enable `gdal-fallback` when Rust crates are missing a needed format or feature (see `feature.md`).
- Projections: `proj4rs`, which is pure Rust.
- Tile encoding: the `image` crate for PNG and JPEG.
- Config and live reload: `serde` with `toml` for the project file, and `notify` to watch it for changes.

## Build approach

- v0 COG benchmark is done on `eox_cloudless.tif` (512x256, 256x256 RGB DEFLATE tiles): `async-tiff` beat GDAL 3.12.1 CLI on local (40.7 / 33.8 ms vs. 177.9 / 147.2 ms), remote HTTPS (285 / 275 ms vs. 1903 / 1755 ms), sampled RSS (2.6 MB vs. 27.2 MB), and binary size (6.69 MB self-contained) with identical tile pixels.
- Treat CLI numbers as end-to-end baselines, not library-vs-library proof.
- Next benchmark gates: multi-tile concurrency, LZW/ZSTD/JPEG codecs, larger headers/overviews, and cold vs. warm range requests.
- Replace hot spots with Rust code only when measured, keeping before/after logs (time to first tile, memory use, binary size) for blog notes.

## Initial scope

- Inputs: GeoTIFF or COG, and GeoPackage.
- Outputs: web tiles, plus a preview page.
- Everything else is a plugin or a later decision.

## Branding

- Name stays plain: Hayaku. No suffix.
- Vibe: fast and light, a Ghibli feel, like Kiki’s Delivery Service. Quick, simple, gets there and delivers.
- Goal: the GitHub repo should rank for the name. Use the name plus what it does in the repo description, add topics like geospatial, tiles and cog, and repeat the name next to those words in the README.

## Instructions for agents

- Discuss with the user before writing any new module (scope, file layout, dependencies, and why it cannot wait).
- Split code into clear, domain-named folders and files with proper names—do not think in a single folder or monolithic file.
- Prioritize readability and explicit control flow over clever shortcuts, dense iterator chains, or line-count tricks; write short functions without sacrificing clarity.
- Use the plugin pattern (small traits, registries, and discovery boundaries) for optional or extensible capabilities.
- Use the state pattern narrowly—only where real lifecycle, reload, or fallback transitions exist (such as project config live-reload or reader resolution), never as boilerplate for straight-line reads.
- Do not add settings, options, or dependencies without a clear reason.
- Do not shell out to system GDAL binaries from Hayaku at runtime.
- Any code suggestion must say exactly where it goes: which file, class, method, or cell.
- Explain things plainly. If it cannot be explained simply, rethink the design.

## Open decisions

- Tile-serving approach, and which non-COG / codec gaps (multi-tile, LZW/ZSTD/JPEG, CRS warps) need Rust work vs. an optional `gdal-fallback` feature.
- Plugin file format and how plugins are discovered.
- README tagline.

# Note

Skip branding for a while
