# Hayaku

![Under development](https://img.shields.io/badge/status-under--development-c23a2b)

> Under development — APIs, config and UI may change.

Hayaku is a lightweight, pure-Rust alternative to GeoServer. Each workspace is a folder with one `workspace.toml`, serving raster tiles, vector overlays and a small admin UI with light/dark themes, local accounts and role-based access, and a GitHub release update alert.

![Hayaku admin — Welcome](docs/welcome.png)

## Benchmark

![Hayaku vs GeoServer benchmark](docs/benchmark.svg)

Hayaku 0.2.0 vs GeoServer 2.27.0 — same Docker host, same data, default settings. Hayaku wins on vector WFS (~155x lower p50: 7.0 vs 1087.9 ms), startup (~15x faster: 0.56 vs 8.48 s), memory (~22x less: 31 vs 694 MiB) and image size (~7.6x smaller: 143 MB vs 1.09 GB). On raster WMS with 16 varied windows Hayaku is also slightly ahead (48.9 vs 57.3 ms p50), while GeoServer is faster on the repeated full-map case (32.9 vs 53.2 ms) and at high concurrency. Full method and tables: [`docs/benchmark-geoserver.md`](docs/benchmark-geoserver.md).

Three-way benchmark vs GeoServer and TerraServe (0.2.0): TerraServe is fastest on uncached raster WMS and cold start; GeoServer on vector WMS; Hayaku on WFS, memory and footprint vs GeoServer. Tables and caveats: [`docs/benchmark-terraserve.md`](docs/benchmark-terraserve.md).

## Install

Download the archive for your OS from [GitHub Releases](https://github.com/leamandeep/hayaku/releases/latest). No Rust toolchain needed.

| OS | Asset |
|---|---|
| Windows x64 | `hayaku-x86_64-pc-windows-msvc.zip` |
| Linux x64 | `hayaku-x86_64-unknown-linux-gnu.tar.gz` |
| macOS arm64 | `hayaku-aarch64-apple-darwin.tar.gz` |

Or grab it from the command line.

**PowerShell (Windows)** — one command, no admin needed:

```powershell
irm https://raw.githubusercontent.com/leamandeep/hayaku/main/install.ps1 | iex
```

This downloads the latest release, installs to `%LOCALAPPDATA%\hayaku`, adds it to your PATH, and starts Hayaku.

**curl (Linux)**

```bash
curl -fL -o hayaku.tar.gz https://github.com/leamandeep/hayaku/releases/latest/download/hayaku-x86_64-unknown-linux-gnu.tar.gz
tar -xzf hayaku.tar.gz
./hayaku
```

**curl (macOS arm64)**

```bash
curl -fL -o hayaku.tar.gz https://github.com/leamandeep/hayaku/releases/latest/download/hayaku-aarch64-apple-darwin.tar.gz
tar -xzf hayaku.tar.gz
./hayaku
```

The first run creates `~/.hayaku` and starts the admin UI at <http://localhost:3000/admin>. Default login is `admin` / `123456` — change it under Settings → Users & Roles after signing in.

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
    data/                # uploaded or bundled files (rainfall.tif, india_roads.gpkg)
```

The bundled demo workspace in this repo (`workspaces/demo`) ships two India layers:

- `rainfall` — annual precipitation (mm/year) from [WorldClim 2.1](https://www.worldclim.org/) 10-minute data, clipped to India and resampled to 0.1°. Styled with a dark-to-light blue raster ramp in `workspace.toml`; the same style is available as SLD in [`docs/rainfall-blue.sld`](docs/rainfall-blue.sld). CC BY 4.0.
- `highways` — major road network from [Natural Earth](https://www.naturalearthdata.com/) 1:10m roads, clipped and simplified to India as GeoPackage (public domain).

## Uninstall

Stop Hayaku if it is running, then remove the binary and its data folder.

**Windows (PowerShell)** — removes the install folder, its PATH entry, and `%USERPROFILE%\.hayaku`:

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\hayaku" -ErrorAction SilentlyContinue
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$cleaned = ($userPath -split ';' | Where-Object { $_ -and $_ -ne "$env:LOCALAPPDATA\hayaku" }) -join ';'
[Environment]::SetEnvironmentVariable('Path', $cleaned, 'User')
Remove-Item -Recurse -Force "$env:USERPROFILE\.hayaku" -ErrorAction SilentlyContinue
```

**Linux / macOS** — removes the binary from where you unpacked it and `~/.hayaku`:

```bash
rm -f ./hayaku
rm -rf ~/.hayaku
```

If you installed the binary somewhere else (for example `/usr/local/bin/hayaku`), delete that file too.
