# GeoServer Web Administration Interface — Design Specification

> **Purpose:** This document defines the information architecture, domain structure, core modules, and implementation guidelines for building or redesigning the GeoServer Web Administration Interface. It is structured to be handed directly to an AI coding agent or frontend engineering team.

## 1. System Overview & Insights

From the GeoServer Web Administration documentation, the UI serves as a dense, stateful control plane for a geospatial server. Its core responsibility is bridging **raw spatial data**, **OGC web services**, **cartographic styling**, and **enterprise security**.

### Key Architectural Insights

* **Hierarchical Resource Model:** Everything flows strictly through `Workspace → Store → Layer → Layer Group`. The UI must make this parent-child relationship obvious (e.g., via breadcrumbs, cascading dropdowns, or scoped filters).

* **Heavy Configuration Forms:** Modules like WMS/WFS settings, Image Processing, and Security contain dozens of parameters. Collapsible fieldsets, tabs, and sensible defaults are essential to prevent cognitive overload.

* **Dual Workflow (GUI + REST):** Nearly every admin screen mirrors a GeoServer REST API endpoint. UI state and form schemas should map cleanly to REST payloads.

* **Role-Aware Rendering:** Navigation items and actions change based on authentication (root/admin vs. read-only vs. workspace-scoped roles).

* **Safe Mutability:** Destructive actions (deleting workspaces/stores, resetting catalogs) require explicit confirmation dialogs, and server-wide config changes should clearly differentiate between *Save* (apply immediately) and *Apply/Reload*.

## 2. Layout & Redesign Constraints (Position-Free)

To ensure the redesign remains flexible, maintainable, and responsive across breakpoints, the agent must follow **flow-first layout rules** and avoid CSS `position` hacks:

* **No Positional Layout Hacks:** Do **not** use `position: fixed`, `position: sticky`, `position: absolute`, or `relative` offset nudges for layout chrome, headers, navigation, toolbars, footers, or drawers.

* **Use Grid & Flexbox:** Build all shells, navigation groups, toolbars, cards, forms, and split panes using CSS Grid (`display: grid`, `minmax()`, `grid-template-columns`) and Flexbox (`display: flex`, `gap`, `flex-wrap`) in normal document flow.

* **Dedicated Scroll Containers:** Manage scrolling on explicit pane/container tracks (`overflow: auto` / `overflow-y: auto`) rather than floating overlays or `z-index` stacking ladders.

* **Native Overlays & Drawers:** Use native `<dialog>` elements for confirmations/modals and state-driven layout toggles (grid/flex collapse) for responsive navigation.

* **Freedom to Arrange:** The agent is free to choose the visual placement and ergonomics of chrome (utility bars, navigation groups, action rows, and split panes) as long as all functional regions below are preserved in clean document flow.

## 3. Functional Regions & Information Architecture

### Utility & Status Region

* Brand / Server identifier (include Cluster Node badge if running in a clustered production environment).

* Global Search / Quick Jump (jump to any Layer, Store, Workspace, or Setting).

* Server Status indicator (Health / Catalog Reload trigger).

* Logged-in User Menu & Logout.

### Navigation Hierarchy (Grouped by Domain)

Mirror GeoServer's domain grouping using collapsible accordions or expandable sections:

1. **About & Status** (Welcome, Server Status, Logs, About GeoServer)

2. **Data** (Layer Preview, Workspaces, Stores, Layers, Layer Groups, Styles)

3. **Services** (WMS, WFS, WCS, WMTS, WPS, CSW, OGC API - Features)

4. **Settings** (Global, Image Processing, Raster Access, Contact, JAI/ImageIO)

5. **Tile Caching (GeoWebCache)** (Tile Layers, Caching Defaults, Gridsets, Disk Quotas, BlobStores)

6. **Security** (Settings, Authentication, Passwords, Users/Groups/Roles, Data, Services, REST, URL Checks, CSP)

7. **Tools & Demos** (Demos, Bulk Load, Resource Browser, Catalog Reload)

### Primary Content Region

* **Header Group:** Page Title, Breadcrumbs (`Home > Data > Layers > [Layer Name]`), and primary action buttons (`+ Add new`, `Save`, `Cancel`).

* **Feedback Banner:** Inline success/warning/error alerts rendered in normal document flow (including validation errors on save).

* **Workspace Content:** Data tables (with search, pagination, sorting, bulk delete) or tabbed configuration forms.

## 4. Core Module Specifications

### 4.1 Welcome & About GeoServer

* **Welcome Dashboard:** Quick-glance stats (number of Workspaces, Stores, Layers, active Services), quick-action shortcuts (`Publish Layer`, `Layer Preview`), and current GeoServer version.

* **Server Status:** System metrics (JVM memory, data directory location, lock provider, native library availability) plus a **Reload Configuration** button.

### 4.2 Data Management (`Data` Domain)

* **Workspaces:** CRUD table mapping Name, Namespace URI, Default flag, and Isolated Workspace toggle.

* **Stores (Vector, Raster, Database, Cascaded):**

  * Wizard step 1: Choose Store Type (Shapefile, GeoPackage, PostGIS, GeoTIFF, ImageMosaic, WMS/WFS cascade, etc.).

  * Wizard step 2: Dynamic connection form based on type (file path browser vs. DB host/port/user/pool settings).

* **Layers:**

  * List view: Type icon (Point/Line/Polygon/Raster), Name, Store, Workspace, Enabled status, SRS.

  * Detail view (Tabbed):

    * *Data:* CRS/SRS handling, bounding boxes (compute from data / native bounds), feature type attributes.

    * *Publishing:* Default & alternate styles, WMS/WFS attribution, queryable flags.

    * *Dimensions:* Time & Elevation configuration.

    * *Tile Caching:* Per-layer GWC settings & grid subsets.

* **Layer Groups:** Ordered list of child layers/groups (drag-and-drop or move controls), mode selector (Single, Named Tree, Container Tree, Earth Observation).

* **Browse / Layer Preview:** Filterable table with one-click preview links (OpenLayers interactive map, GeoJSON, GML, KML, WMS GetMap).

### 4.3 Styling (`Styles` Domain)

* **Style List:** Name, Workspace, Format (`SLD`, `CSS`, `YSLD`, `MBStyle`).

* **Style Editor:**

  * Two-pane layout using Grid/Flex tracks (stacks naturally on narrow viewports): Code editor (syntax highlighting + format validation) and live Layer Preview map.

  * Toolbar: Validate, Apply, Save, Legend Preview, Copy from existing style.

### 4.4 OGC Services (`Services` Domain)

* Dedicated configuration views for **WMS**, **WFS**, **WCS**, **WMTS**, **WPS**, **CSW**, and **OGC API - Features**.

* Standardized sections per service:

  * *Service Metadata* (Title, Abstract, Fees, Access Constraints, Keywords).

  * *Operational Limits* (Max rendering time, max memory, max features, allowed output formats).

  * *SRS List* (Limited CRS list selector).

  * *Workspace Override Toggle* (allow configuring per-workspace virtual services).

### 4.5 Security (`Security` Domain)

* **Security Settings:** Active role service, strong/weak encryption, CSRF protection whitelist.

* **Authentication:** Filter chains, authentication providers (LDAP, OAuth2/OIDC, CAS, Header Proxy, Root account).

* **Users, Groups & Roles:** Tabbed CRUD management with role inheritance mapping.

* **Data / Service / REST Security Rules:** Matrix/Table editor mapping `Workspace.Layer` + `Operation (r/w/a)` → `Allowed Roles`.

### 4.6 Tile Caching (`GeoWebCache` Domain)

* **Tile Layers:** Seed/Truncate action modal, disk usage indicator, gridset assignments.

* **Gridsets:** Custom CRS/tile-matrix definitions.

* **BlobStores & Disk Quotas:** Storage backend configuration (File, S3) and quota eviction policies.

## 5. Reusable UI Component Checklist

The agent should build these foundational components first:

1. `AppShell` (Grid/Flex container with utility, navigation, and content slots — no CSS `position` hacks)

2. `DataTable` (Search, column sorting, pagination, row checkboxes, empty state, bulk actions bar)

3. `ResourceForm` (Form wrapper with inline action row for `Save` / `Apply` / `Cancel`, dirty-state warning, inline field validation)

4. `TabbedPanel` (Deep-linkable via URL query/hash for complex pages like Layer Edit)

5. `CodeEditor` (Syntax highlighting for XML/SLD, CSS, YAML/YSLD, JSON/MBStyle, ECQL)

6. `ConfirmModal` (Native `<dialog>` for destructive operations like delete or catalog reset)

7. `KeyValueList` / `MetadataEditor` (For dynamic key-value pairs and OGC vendor parameters)

8. `StatusBadge` (Enabled/Disabled, Vector/Raster/Group icons, Health indicators)

## 6. Instructions for the Coding Agent

1. **Use Impeccable:** Apply **Impeccable** for the visual design system, typography, spacing, and UI craft across all components and views while respecting the position-free layout rules above.

2. **Routing:** Mirror the navigation hierarchy in URL routes (e.g., `/data/workspaces`, `/data/layers/:id?tab=publishing`, `/services/wms`, `/security/rules`).

3. **Mock Data / API Layer:** Abstract all API calls behind a clean service layer (`src/services/geoserverApi.*`) matching GeoServer REST conventions so the UI can run with mock data first and swap to live endpoints later.

4. **Accessibility & Keyboard UX:** Ensure all forms, tables, dialogs, and navigation groups support keyboard navigation and clear focus states.

5. **Incremental Build Order:**

   * **Phase 1:** App Shell + Welcome + Server Status.

   * **Phase 2:** Data Management (Workspaces → Stores → Layers → Layer Preview).

   * **Phase 3:** Style Editor (Grid/Flex two-pane code editor + preview placeholder).

   * **Phase 4:** Services (WMS/WFS settings forms) + Tile Caching.

   * **Phase 5:** Security & Tools (Users/Roles, Data Rules, Resource Browser).