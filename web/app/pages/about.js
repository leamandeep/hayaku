import { esc } from '../utils.js';
import { pageHeader } from '../ui.js';
import { ADMIN } from '../api.js';

export async function renderAbout(root) {
  root.innerHTML =
    pageHeader({
      title: 'About Hayaku',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'About Hayaku' }],
    }) +
    `<section class="panel">
      <h2>Hayaku</h2>
      <p>Hayaku is a lightweight, pure-Rust alternative to GeoServer. A workspace is a folder with a single <code>workspace.toml</code> that defines its raster and vector layers, including nested layer groups.</p>
      <h3>Configuration</h3>
      <p class="muted">Each workspace lives in <code>&lt;workspaces&gt;/&lt;name&gt;/workspace.toml</code>. Server-wide settings (port, tile cache) live in <code>&lt;workspaces&gt;/settings.toml</code>. Edits made in this UI are written back to the workspace file, which remains the source of truth.</p>
      <h3>API</h3>
      <div class="kv-grid">
        <div class="kv-item"><span class="label">Status</span><span class="value mono">/api/status</span></div>
        <div class="kv-item"><span class="label">Workspaces</span><span class="value mono">/api/workspaces</span></div>
        <div class="kv-item"><span class="label">Layers</span><span class="value mono">/api/layers</span></div>
        <div class="kv-item"><span class="label">Reload</span><span class="value mono">POST /api/reload</span></div>
      </div>
    </section>`;
}
