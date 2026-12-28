# Hayaku

<!-- impeccable:product-schema 1 -->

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
- UI is served at `/admin` by the Rust/Axum server; sources live in `web/` (`index.html`, `styles.css`, `app/*.js`, `app/pages/*.js`).
- Existing screens: Welcome/dashboard, Server Status, Workspaces, Stores, Layers, Layer Groups, Layer Preview, About.
- Navigation also lists planned sections (Services, Settings, Tile Caching, Security, Tools) marked with phases.
- Configuration edits write to workspace `hayaku.toml` files; file is the source of truth.
- Authentication: local accounts with role-based access; admin UI and `/api/*` require sign-in. OGC data is protected unless marked public while `auth.enabled` is true, and open when authentication is disabled.

## Mode
Operate — a tool people use to complete tasks. Clarity, density, and consistency lead; restraint over spectacle.

## Brand commitments
- Name stays plain: Hayaku.
- Planned brand mark: a pixel-art Earth logo. The asset is not drawn by agents; reserve the slot until the user supplies it.
- The interface itself should signal modern, minimal, lightweight, and fast.
- Brand voice: fast, light, quick delivery (Kiki's Delivery Service vibe); branding stays intentionally de-emphasized.

## Constraints
- Keep existing routes, functional controls, copy facts, and the positional-layout constraints in the GeoServer admin spec (`DESIGN.md`): no `position: fixed/sticky/absolute`, flow-first grid/flex layout, native `<dialog>`, dedicated scroll containers.
- Light theme used in daylight office work; no dark-only treatment.
- User explicitly rejected the current surveyor field-ledger palette (pale lichen ground, ink-green, vermilion).
- User explicitly rejected the current Add layer modal as unfriendly; controls must be self-evident and findable without hunting.
- The previous "surveyor's field ledger" direction in the surface brief is superseded and must be replaced, not polished.
- No new dependencies; self-contained CSS.
