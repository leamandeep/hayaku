import { api, state } from '../api.js';
import { pageHeader, showFlash } from '../ui.js';
import { $, esc, formatDuration } from '../utils.js';

function runtimeHtml(status) {
  return `
    <div class="kv-item"><span class="label">Status</span><span class="value"><span class="badge badge-vector">healthy</span></span></div>
    <div class="kv-item"><span class="label">Version</span><span class="value">Hayaku ${esc(status.version)}</span></div>
    <div class="kv-item"><span class="label">Port</span><span class="value">${esc(status.port)}</span></div>
    <div class="kv-item"><span class="label">Uptime</span><span class="value">${esc(formatDuration(status.uptime_seconds))}</span></div>
    <div class="kv-item"><span class="label">Workspaces</span><span class="value">${status.workspace_count}</span></div>
    <div class="kv-item"><span class="label">Layers</span><span class="value">${status.layer_count}</span></div>
    <div class="kv-item"><span class="label">Workspace folder</span><span class="value mono">${esc(status.workspace_dir)}</span></div>
    <div class="kv-item"><span class="label">Settings file</span><span class="value mono">${esc(status.settings_file || 'settings.toml')}</span></div>
    <div class="kv-item"><span class="label">Tile cache</span><span class="value">${status.cache.entries} / ${status.cache.max} tiles · max-age ${status.cache.max_age_seconds ?? 300}s</span></div>
    <div class="kv-item"><span class="label">Concurrency</span><span class="value">${status.concurrency?.in_flight ?? 0} / ${status.concurrency?.limit ?? '—'} data requests</span></div>
    <div class="kv-item"><span class="label">Authentication</span><span class="value">${status.auth?.enabled ? 'Enabled' : 'Disabled'}</span></div>`;
}

export async function renderStatus(root) {
  const status = await api('/status');
  state.status = status;

  root.innerHTML =
    pageHeader({
      title: 'Server Status',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Server Status' }],
    }) +
    `<section class="panel">
      <h2>Runtime</h2>
      <div class="kv-grid" id="runtime-kv">${runtimeHtml(status)}</div>
      <div class="action-row">
        <button class="btn btn-primary" id="reload-btn" type="button">Reload configuration</button>
      </div>
    </section>`;

  const runtime = $('#runtime-kv');
  const reloadBtn = $('#reload-btn');
  reloadBtn.addEventListener('click', async () => {
    reloadBtn.disabled = true;
    try {
      const res = await api('/reload', { method: 'POST' });
      const fresh = await api('/status');
      state.status = fresh;
      runtime.innerHTML = runtimeHtml(fresh);
      showFlash(
        'success',
        res.changed ? 'Configuration reloaded from disk and tile cache cleared.' : 'Configuration is up to date; tile cache cleared.',
      );
    } catch (err) {
      showFlash('error', err.message);
    } finally {
      reloadBtn.disabled = false;
    }
  });
}
