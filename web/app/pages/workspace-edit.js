import { api, ADMIN, state } from '../api.js';
import { navigate, refreshHealth, refreshSearchIndex } from '../main.js';
import { pageHeader, confirmDialog, showFlash } from '../ui.js';
import { $, esc } from '../utils.js';

const SERVICES = [
  { key: 'wms', label: 'WMS', desc: 'Web Map Service — rendered map images.' },
  { key: 'wmts', label: 'WMTS', desc: 'Web Map Tile Service — tiled map images.' },
  { key: 'wfs', label: 'WFS', desc: 'Web Feature Service — vector features.' },
  { key: 'wcs', label: 'WCS', desc: 'Web Coverage Service — raster coverages and GeoTIFF.' },
  { key: 'ogcapi', label: 'OGC API - Features', desc: 'GeoJSON and CSV collections over OGC API Features.' },
];

export async function renderWorkspaceEdit(root, wsName) {
  let data;
  try {
    data = await api(`/workspaces/${encodeURIComponent(wsName)}`);
  } catch (err) {
    root.innerHTML =
      pageHeader({
        title: 'Workspace',
        crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Workspaces', href: '/data/workspaces' }],
      }) +
      `<section class="panel"><p class="form-error">${esc(err.message)}</p><p><a href="${ADMIN}/data/workspaces" data-link>Back to workspaces</a></p></section>`;
    return;
  }

  const settings = data.workspace || {};
  const services = settings.services || {};
  const layerCount = Array.isArray(data.layers) ? data.layers.length : 0;

  root.innerHTML =
    pageHeader({
      title: `Edit workspace: ${data.name}`,
      crumbs: [
        { label: 'Home', href: '/' },
        { label: 'Data' },
        { label: 'Workspaces', href: '/data/workspaces' },
        { label: data.name },
      ],
      actions: `<a class="btn" href="${ADMIN}/data/workspaces" data-link id="ws-cancel-btn">Cancel</a><button class="btn btn-primary" type="submit" form="workspace-edit-form" id="ws-save-btn">Save</button>`,
    }) +
    `<form id="workspace-edit-form" novalidate>
      <section class="panel">
        <h2>General</h2>
        <div class="form-grid">
          <label class="field"><span>Name</span><input name="name" required pattern="[A-Za-z0-9_-]+" value="${esc(data.name)}" autocomplete="off"><small>Letters, digits, '-' and '_' only. Renaming moves the workspace folder.</small></label>
          <label class="field"><span>Namespace URI</span><input name="namespace_uri" value="${esc(settings.namespace_uri ?? `http://${data.name}`)}" placeholder="http://${esc(data.name)}"><small>Unique XML namespace URI for this workspace, like a GeoServer namespace.</small></label>
        </div>
        <div class="kv-grid" style="margin-top:14px">
          <div class="kv-item"><span class="label">Layers</span><span class="value">${layerCount}</span></div>
          <div class="kv-item"><span class="label">Folder</span><span class="value mono">${esc(data.name)}/workspace.toml</span></div>
        </div>
      </section>
      <section class="panel">
        <h2>Workspace settings</h2>
        <div class="form-grid">
          <div class="field">
            <span>Enabled</span>
            <label class="check-inline"><input type="checkbox" name="enabled"${settings.enabled !== false ? ' checked' : ''}> Enable this workspace</label>
            <small>When disabled, its tiles and all services stop responding.</small>
          </div>
          <div class="field">
            <span>Default workspace</span>
            <label class="check-inline"><input type="checkbox" name="default"${settings.default ? ' checked' : ''}> Set as default</label>
            <small>Only one workspace can be the default; enabling this clears the others.</small>
          </div>
          <div class="field">
            <span>Isolation</span>
            <label class="check-inline"><input type="checkbox" name="isolated"${settings.isolated ? ' checked' : ''}> Isolated workspace</label>
            <small>Keeps this workspace separate from global catalog listings.</small>
          </div>
        </div>
      </section>
      <section class="panel">
        <h2>Services</h2>
        <p class="muted">Select which services this workspace publishes.</p>
        <div class="form-grid">
          ${SERVICES.map(
            (svc) => `<div class="field">
              <span>${esc(svc.label)}</span>
              <label class="check-inline"><input type="checkbox" name="svc_${esc(svc.key)}"${services[svc.key] !== false ? ' checked' : ''}> Enable ${esc(svc.label)}</label>
              <small>${esc(svc.desc)}</small>
            </div>`,
          ).join('')}
        </div>
        <p class="form-error" id="workspace-edit-error" role="alert"></p>
      </section>
    </form>`;

  const form = $('#workspace-edit-form');
  const errorEl = $('#workspace-edit-error');
  const saveBtn = $('#ws-save-btn');
  const field = (name) => form.elements.namedItem(name);

  const formKey = () =>
    [
      field('name').value.trim(),
      field('namespace_uri').value.trim(),
      field('enabled').checked,
      field('default').checked,
      field('isolated').checked,
      ...SERVICES.map((svc) => field(`svc_${svc.key}`).checked),
    ].join('|');
  let initial = formKey();
  const updateDirty = () => {
    state.dirty = formKey() !== initial;
  };
  form.addEventListener('input', updateDirty);
  form.addEventListener('change', updateDirty);

  $('#ws-cancel-btn').addEventListener('click', async (e) => {
    if (!state.dirty) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const ok = await confirmDialog({
      title: 'Discard unsaved changes?',
      message: 'Your edits to this workspace have not been saved.',
      okText: 'Discard changes',
    });
    if (!ok) return;
    state.dirty = false;
    navigate('/data/workspaces');
  });

  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errorEl.textContent = '';
    const name = field('name').value.trim();
    if (!/^[A-Za-z0-9_-]+$/.test(name)) {
      errorEl.textContent = 'Name must use letters, digits, "-" or "_" only.';
      return;
    }
    saveBtn.disabled = true;
    try {
      const body = {
        name,
        workspace: {
          namespace_uri: field('namespace_uri').value.trim(),
          enabled: field('enabled').checked,
          default: field('default').checked,
          isolated: field('isolated').checked,
          services: Object.fromEntries(SERVICES.map((svc) => [svc.key, field(`svc_${svc.key}`).checked])),
        },
      };
      const saved = await api(`/workspaces/${encodeURIComponent(wsName)}`, { method: 'PUT', body });
      state.dirty = false;
      await refreshSearchIndex();
      refreshHealth();
      const savedName = saved.name || name;
      showFlash('success', `Workspace "${savedName}" saved.`);
      if (savedName !== wsName) {
        navigate(`/data/workspaces/${encodeURIComponent(savedName)}`, { replace: true });
        return;
      }
      initial = formKey();
    } catch (err) {
      errorEl.textContent = err.message;
    } finally {
      saveBtn.disabled = false;
    }
  });
}
