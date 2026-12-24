import { api, ADMIN, state } from '../api.js';
import { pageHeader } from '../ui.js';
import { esc, formatDuration } from '../utils.js';

export async function renderWelcome(root) {
  const status = await api('/status');
  state.status = status;
  const workspaces = status.workspaces || [];
  root.innerHTML =
    pageHeader({ title: 'Welcome', crumbs: [{ label: 'Home' }] }) +
    `<section class="stat-grid">
      <a class="stat-card" href="${ADMIN}/data/workspaces" data-link><div class="stat-label">Workspaces</div><div class="stat-value">${status.workspace_count}</div><div class="stat-hint">Configured workspaces</div></a>
      <a class="stat-card" href="${ADMIN}/data/layers" data-link><div class="stat-label">Layers</div><div class="stat-value">${status.layer_count}</div><div class="stat-hint">Rasters, vectors &amp; groups</div></a>
      <a class="stat-card" href="${ADMIN}/status" data-link><div class="stat-label">Tile cache</div><div class="stat-value">${status.cache.entries}<span class="muted" style="font-size:15px"> / ${status.cache.max}</span></div><div class="stat-hint">Tiles held in memory</div></a>
      <a class="stat-card" href="${ADMIN}/status" data-link><div class="stat-label">Uptime</div><div class="stat-value">${esc(formatDuration(status.uptime_seconds))}</div><div class="stat-hint">Since server start</div></a>
    </section>
    <div class="two-col">
      <section class="panel">
        <h2>Quick actions</h2>
        <div class="action-row">
          <a class="btn btn-primary" href="${ADMIN}/data/layers?new=1" data-link>Publish layer</a>
          <a class="btn" href="${ADMIN}/data/preview" data-link>Open layer preview</a>
          <a class="btn" href="${ADMIN}/data/workspaces" data-link>Manage workspaces</a>
        </div>
      </section>
      <section class="panel">
        <h2>Workspaces</h2>
        ${
          workspaces.length
            ? `<ul class="stack" style="list-style:none;padding:0;margin:0">${workspaces
                .map(
                  (name) =>
                    `<li class="inline-actions"><a class="btn btn-sm" href="${ADMIN}/data/layers?workspace=${encodeURIComponent(name)}" data-link>${esc(name)} layers</a><a class="btn btn-sm" href="/w/${encodeURIComponent(name)}/" target="_blank" rel="noopener">Open map</a></li>`,
                )
                .join('')}</ul>`
            : '<p class="muted">No workspaces yet. Create one from the Workspaces page.</p>'
        }
      </section>
    </div>
    <p class="muted small">Hayaku ${esc(status.version)} · workspace folder <code>${esc(status.workspace_dir)}</code></p>`;
}
