# Hayaku — Feature Roadmap & Reference (`feature.md`)

Hayaku is a lightweight, pure-Rust-first alternative to GeoServer. This file maps GeoServer 3.0's capability set into Hayaku's phased scope—without turning Hayaku into a Java/OGC monolith.

## GDAL & Fallback Rule (Read First)

- **Default path:** Pure Rust (`async-tiff` for COGs/tiled TIFFs, `proj4rs` for projections, `image` for PNG/JPEG). No external process spawns during requests.
- **Fallback rule:** Only load/enable GDAL (via an optional `gdal-fallback` feature or offline CLI parity checks) when a concrete format, codec, or CRS operation is missing in existing Rust geospatial crates.
- **Plugin rule:** Everything outside Phase 0–1 stays a plugin, optional feature, or deferred decision.

---

## Phase 0 — Validated Baseline (Done)

- **COG tile read (`async-tiff`):** Local (`object_store::LocalFileSystem`) and remote HTTPS range requests (`ReqwestReader`), verified against GDAL 3.12.1 CLI on `eox_cloudless.tif` (`256x256` RGB DEFLATE tile).
- **Benchmark harness:** Track time to first tile, sampled/peak RSS, and self-contained binary size.

## Phase 1 — Core Web Tiles & Project Config (Current Focus)

- **Raster sources:** GeoTIFF / COG (local + HTTP range).
- **Vector sources:** GeoPackage (single-file SQLite).
- **Outputs:** XYZ/web tiles (PNG, JPEG) + minimal browser preview page.
- **Config & live reload:** Single TOML project file watched with `notify`; minimal UI writes back to TOML.
- **Admin basics:** Structured logging, health/status endpoint, basic layer preview.

## Phase 2 — Modern APIs, Caching & Styling

- **Services:** OGC API - Features (JSON/GeoJSON), WMS-like map rendering (multi-layer compositing, `GetFeatureInfo`/legends equivalent).
- **Tile caching:** In-memory/disk tile cache with `ETag` and `Cache-Control`, seeding/truncating, custom gridsets, disk quotas.
- **Raster/vector expansion:** Multi-tile concurrency, LZW/ZSTD/JPEG codecs, PostGIS, SQL views, reprojection via `proj4rs`.
- **Styling:** Simple declarative styles (JSON/YAML/CSS-like), scale-based rules, labelling, layer groups.
- **Ops:** Basic auth/API keys, per-project/layer access rules, request concurrency limits (Control Flow equivalent).

## Phase 3 — Interoperability & Extensions (Plugins / Optional)

- **Services:** WFS / WFS-T, WCS, WMTS / TMS, multi-dimensional WMTS, SLDService.
- **Data sources:** Shapefile, Cascaded WFS/WMS/WMTS, Coverage Views, ImageMosaic, Image Pyramid, pregeneralized features.
- **Outputs:** GeoTIFF/TIFF, SVG, PDF, CSV, Shapefile, KML, MapML, DXF, Vector Tiles.
- **Styling:** SLD/SE, YSLD/MBStyle, chart symbols, rendering transformations (heatmaps/contours/clusters), blending/z-ordering, variable substitution.
- **Caching & security:** S3/object-store blob stores, OIDC/CAS/LDAP/X.509, CSRF/brute-force protection, REST API, monitoring, bulk importer.

## Phase 4 — Heavy / Deferred (Only If Demanded)

- **Services:** CSW, WPS, OGC API - Processes.
- **Enterprise/niche formats:** Oracle/SQL Server/MySQL/DB2/MongoDB, App Schema, NetCDF/GRIB, JPEG2K, ArcGrid/WorldImage, Raster Attribute Tables, Excel, OGR formats, PNG-WIND, STAC/OpenSearch EO.
- **Admin & platform:** JDBCConfig, feature templating, backup/restore, multilingual metadata/INSPIRE, cross-layer filtering, URL param extractors, IAU planetary CRS, multi-tenant/GeoFence-style RBAC, GeoServer 3.0 UI parity (dark mode, full-screen preview, JVM/servlet equivalents).

---

## Quick Mapping from GeoServer 3.0 Sections

| GeoServer Section | Hayaku Placement |
|---|---|
| 1. Services | Phase 2 (OGC API - Features, WMS-like); Phase 3–4 (WFS/WCS/WMTS/WPS/CSW) |
| 2. Vector Data Sources | Phase 1 (GeoPackage); Phase 2 (PostGIS); Phase 3–4 (rest) |
| 3. Raster Data Sources | Phase 0–1 (GeoTIFF/COG); Phase 2–4 (codecs/mosaics/GDAL fallback) |
| 4. Output Formats | Phase 1 (PNG/JPEG tiles); Phase 2–4 (GeoJSON, Vector Tiles, exports) |
| 5. Styling & Cartography | Phase 2 (simple styles/labels); Phase 3 (SLD/CSS/transforms) |
| 6. Tile Caching | Phase 2 (cache + headers + quotas); Phase 3 (S3/blob stores) |
| 7. Security | Phase 2 (basic auth/rules); Phase 3–4 (OIDC/LDAP/enterprise) |
| 8. Administration | Phase 1 (TOML + preview); Phase 2–4 (REST, monitoring, limits) |
| 9. New in 3.0 | Borrow UX ideas (search, clean preview); skip Java/Tomcat/Jetty |
| 10. Community Modules | Evaluate as Rust plugins/crates only when concrete demand exists |
