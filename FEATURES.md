# Hayaku — Feature Roadmap & Reference (`feature.md`)

Hayaku is a lightweight, pure-Rust-first alternative to GeoServer. This file maps GeoServer 3.0's capability set into Hayaku's phased scope—without turning Hayaku into a Java/OGC monolith.

## GDAL & Fallback Rule (Read First)

- **Default path:** Pure Rust (`async-tiff` for COGs/tiled TIFFs, `proj4rs` for projections, `image` for PNG/JPEG). No external process spawns during requests.
- **Fallback rule:** Only load/enable GDAL (via an optional `gdal-fallback` feature or offline CLI parity checks) when a concrete format, codec, or CRS operation is missing in existing Rust geospatial crates.
- **Plugin rule:** Everything outside Phase 0–1 stays a plugin, optional feature, or deferred decision.

---

## Phase 0 — Validated Baseline (Done)

- [x] **COG tile read (`async-tiff`):** Local (`object_store::LocalFileSystem`) and remote HTTPS range requests (`ReqwestReader`), verified against GDAL 3.12.1 CLI on `eox_cloudless.tif` (`256x256` RGB DEFLATE tile).
- [x] **Benchmark baseline:** Time to first tile, sampled/peak RSS, and self-contained binary size recorded in project notes.

## Phase 1 — Core Web Tiles & Project Config (Done)

- [x] **Raster sources:** GeoTIFF / COG (local + HTTP range).
- [x] **Vector sources:** GeoPackage (single-file SQLite).
- [x] **Outputs:** XYZ/web tiles (PNG, JPEG) + minimal browser preview page.
- [x] **Config & live reload:** Single TOML project file watched with `notify`; minimal UI writes back to TOML.
- [x] **Admin basics:** Structured logging, health/status endpoint, basic layer preview.

## Phase 2 — Modern APIs, Caching & Styling

- **Services:**
  - [x] OGC API - Features (`/ogc/{ws}`: collections and GeoJSON items with bbox/limit/offset).
  - [x] WMS-like map rendering (`/ows/{ws}/wms`: GetCapabilities, GetMap with multi-layer compositing, PNG/JPEG).
  - [x] `GetFeatureInfo` equivalent: `/w/{ws}/query/{layer}` and WMS GetFeatureInfo for vector features / raster pixels.
  - [x] Legends equivalent (GetLegendGraphic / legend endpoint).
- **Tile caching:**
  - [x] In-memory tile cache with `ETag`, `If-None-Match` → 304, `Cache-Control`, and bounded tile count.
  - [x] Disk tile cache (`tile-cache/` under the workspaces root, capped by `cache.disk_max_mb`).
  - [x] Seeding and truncating cache entries (`/api/cache`, `/api/cache/{ws}/{layer}`, `/api/cache/seed`).
  - [x] Preview tile URLs versioned by config hash/timestamp so style edits appear immediately.
  - [ ] Custom gridsets.
  - [x] Disk quotas and eviction policies (`cache.disk_max_mb` oldest-file eviction).
- **Raster/vector expansion:**
  - [ ] Multi-tile concurrency (parallel tile fetches/rendering).
  - [ ] LZW / ZSTD / JPEG codec verification and coverage.
  - [ ] PostGIS source.
  - [ ] SQL views.
  - [x] Reprojection via `proj4rs` (CRS overrides and vector output in WGS84).
- **Styling:**
  - [x] Simple declarative styles: inline `[layers.style]` in `workspace.toml`; CSS-like and YAML formats not implemented.
  - [x] Style JSON import in admin UI (`fill`, `stroke`, `width`, `opacity`, `min_zoom`, `max_zoom`, `label`).
  - [x] Scale-based rules: `min_zoom` / `max_zoom`.
  - [x] Labelling: feature property labels rendered with built-in ASCII bitmap font.
  - [x] Layer groups (nested groups with alpha compositing).
- **Ops:**
  - [x] Basic auth (`Authorization: Basic`) and API keys (`Bearer` / `X-API-Key`).
  - [x] Per-workspace and per-layer access rules (`[access] public = true`).
  - [x] Request concurrency limits for `/w/*`, `/ogc/*`, `/ows/*` (`server.max_concurrency`).

## Phase 3 — Interoperability & Extensions (Plugins / Optional)

- **Services:**
  - [x] WFS 2.0.0 KVP (GetCapabilities, DescribeFeatureType, GetFeature with GeoJSON/GML 3.2).
  - [ ] WFS-T (transactions / inserts / updates / deletes).
  - [x] WCS 1.0.0 KVP (GetCapabilities, DescribeCoverage, GetCoverage PNG/JPEG and raw multi-band Float32 GeoTIFF for rasters).
  - [x] WMTS 1.0.0 KVP (GetCapabilities, GetTile; `WebMercatorQuad` gridset).
  - [x] TMS service definition (`/tms/{ws}/{layer}/{z}/{x}/{y}.png|jpg`, flipped Y, shares XYZ cache).
  - [ ] Multi-dimensional WMTS.
  - [ ] SLDService.
- **Data sources:**
  - [x] Shapefile (`.shp` + `.shx`/`.dbf`/`.prj`, attributes and CRS detection).
  - [ ] Cascaded WFS / WMS / WMTS.
  - [ ] Coverage Views.
  - [ ] ImageMosaic.
  - [ ] Image Pyramid.
  - [ ] Pregeneralized features.
- **Outputs:**
  - [x] GeoJSON (OGC API Features and WFS `OUTPUTFORMAT=application/geo+json`).
  - [x] GeoTIFF / TIFF export (WCS `FORMAT=GeoTIFF` / `image/tiff`, preserves source bands and nodata).
  - [ ] SVG.
  - [ ] PDF.
  - [x] CSV (WFS `OUTPUTFORMAT=csv` and OGC API Features `?f=csv`).
  - [ ] Shapefile export.
  - [ ] KML.
  - [ ] MapML.
  - [ ] DXF.
  - [ ] Vector Tiles.
- **Styling:**
  - [x] GeoServer SLD subset import/export (API + admin UI; fill, stroke, width, opacity, label, scale denominators).
  - [ ] Full SLD/SE 1.1 profile.
  - [ ] YSLD / MBStyle.
  - [ ] Chart symbols.
  - [ ] Rendering transformations (heatmaps, contours, clusters).
  - [ ] Blending / z-ordering.
  - [ ] Variable substitution.
- **Caching & security:**
  - [ ] S3 / object-store blob stores.
  - [ ] OIDC / CAS / LDAP / X.509.
  - [ ] CSRF / brute-force protection.
  - [x] REST API for admin CRUD (workspaces, layers, settings, logs, uploads, SLD import/export).
  - [x] Monitoring / metrics (Prometheus text at `/metrics`).
  - [x] Workspace settings (name, namespace URI, default/isolated, enabled, per-service toggles) in admin UI + API.
  - [x] Workspace service enable/disable enforcement (WMS/WMTS/WFS/WCS/OGC API; disabled workspace blocks tiles).
  - [x] ZIP upload extraction with per-file format/extension checks.
  - [ ] Bulk importer.

## Phase 4 — Heavy / Deferred (Only If Demanded)

- **Services:**
  - [ ] CSW.
  - [ ] WPS.
  - [ ] OGC API - Processes.
- **Enterprise/niche formats:**
  - [ ] Oracle / SQL Server / MySQL / DB2 / MongoDB.
  - [ ] App Schema.
  - [ ] NetCDF / GRIB.
  - [ ] JPEG2K.
  - [ ] ArcGrid / WorldImage.
  - [ ] Raster Attribute Tables.
  - [ ] Excel.
  - [ ] OGR formats.
  - [ ] PNG-WIND.
  - [ ] STAC / OpenSearch EO.
- **Admin & platform:**
  - [ ] JDBCConfig.
  - [ ] Feature templating.
  - [ ] Backup/restore.
  - [ ] Multilingual metadata / INSPIRE.
  - [ ] Cross-layer filtering.
  - [ ] URL param extractors.
  - [ ] IAU planetary CRS.
  - [ ] Multi-tenant / GeoFence-style RBAC.
  - [ ] GeoServer 3.0 UI parity (dark mode, full-screen preview, JVM/servlet equivalents).

---

## Quick Mapping from GeoServer 3.0 Sections

| GeoServer Section | Hayaku Placement |
|---|---|
| 1. Services | Phase 2 (OGC API - Features, WMS); Phase 3 (WFS/WCS/WMTS done, workspace service toggles done, WFS-T/multi-dimensional/SLDService pending); Phase 4 (WPS/CSW) |
| 2. Vector Data Sources | Phase 1 (GeoPackage); Phase 3 (Shapefile done, cascading/views/mosaics pending); Phase 2/4 (PostGIS, rest) |
| 3. Raster Data Sources | Phase 0–1 (GeoTIFF/COG); Phase 2–4 (codecs/mosaics/GDAL fallback) |
| 4. Output Formats | Phase 1 (PNG/JPEG tiles); Phase 3 (GeoJSON + CSV + GeoTIFF done, other exports pending) |
| 5. Styling & Cartography | Phase 2 (simple styles/labels); Phase 3 (SLD subset done, full SLD/SE/transforms pending) |
| 6. Tile Caching | Phase 2 (memory + disk cache, quotas/eviction, seeding/truncation, style cache-busting done; custom gridsets pending); Phase 3 (S3/blob stores) |
| 7. Security | Phase 2 (basic auth/rules done); Phase 3–4 (OIDC/LDAP/enterprise) |
| 8. Administration | Phase 1 (TOML + preview); Phase 2 (REST admin API done; monitoring/limits partly done) |
| 9. New in 3.0 | Borrow UX ideas (search, clean preview); skip Java/Tomcat/Jetty |
| 10. Community Modules | Evaluate as Rust plugins/crates only when concrete demand exists |
