# Hayaku

## What it is
Hayaku is a lightweight, no-hassle alternative to GeoServer: a fast geospatial server that serves map tiles and vector data from one simple `hayaku.toml` per workspace. The admin UI is the control plane for workspaces, layers, previews, and server status.

## Platform
web

## Audience
GIS practitioners and developers running a small map server who want to inspect layers, preview data, and manage configuration without GeoServer's weight.

## Primary jobs
- See server health, workspaces, layers, and tile cache state at a glance.
- Add, edit, and remove workspaces and layers, written straight back to the TOML source of truth.
- Preview raster and vector layers on a map.
- Jump to any page or entity from the global search.

## Product truth (inferred from repo)
- UI is served at `/admin` by the Rust/Axum server; sources live in `web/` (`index.html`, `styles.css`, `app.js`).
- Existing screens: Welcome/dashboard, Server Status, Workspaces, Stores, Layers, Layer Groups, Layer Preview, About.
- Navigation also lists planned sections (Services, Settings, Tile Caching, Security, Tools) marked with phases.
- Configuration edits write to workspace `hayaku.toml` files; file is the source of truth.
- No authentication: "Local admin" chip.

## Mode
Operate — a tool people use to complete tasks. Clarity, density, and consistency lead; restraint over spectacle.

## Constraints
- Keep existing routes, functional controls, copy facts, and the positional-layout constraints in the GeoServer admin spec (`DESIGN.md`): no `position: fixed/sticky/absolute`, flow-first grid/flex layout, native `<dialog>`, dedicated scroll containers.
- Light theme used in daylight office work; no dark-only treatment.
- No new dependencies; self-contained CSS.

## Brand commitments
- Plain name: Hayaku. Fast, light, quick delivery (Kiki's Delivery Service vibe). Branding is intentionally de-emphasized for now.
