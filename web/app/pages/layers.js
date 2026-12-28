import { api, ADMIN, ACCEPT_UPLOAD, uploadFiles, primaryUploadedPath, fileStem, uploadListHtml } from '../api.js';
import { pageHeader, createDataTable, confirmDialog, showFlash } from '../ui.js';
import { $, esc, kindBadge } from '../utils.js';
import { styleEditorHtml, wireStyleEditor, fillStyleEditor, readStyleEditor } from '../style-editor.js';
import { refreshHealth, refreshSearchIndex } from '../main.js';

function layerRowActions(row) {
  const base = `/data/layers/${encodeURIComponent(row.workspace)}/${encodeURIComponent(row.name)}`;
  if (row.group) {
    return `<a class="btn btn-sm" href="${ADMIN}/data/preview?workspace=${encodeURIComponent(row.workspace)}&layer=${encodeURIComponent(row.name)}" data-link>Preview</a>
      <a class="btn btn-sm" href="${ADMIN}/data/layer-groups" data-link>Groups</a>
      <button class="btn btn-sm btn-ghost-danger" type="button" data-action="delete" data-key="${esc(row.workspace + '/' + row.name)}">Delete</button>`;
  }
  return `<a class="btn btn-sm" href="${ADMIN}/data/preview?workspace=${encodeURIComponent(row.workspace)}&layer=${encodeURIComponent(row.name)}" data-link>Preview</a>
    <a class="btn btn-sm" href="${ADMIN}${base}" data-link>Edit</a>
    <button class="btn btn-sm btn-ghost-danger" type="button" data-action="delete" data-key="${esc(row.workspace + '/' + row.name)}">Delete</button>`;
}

export async function renderLayers(root, query) {
  const initialWs = query.get('workspace') || '';
  root.innerHTML =
    pageHeader({
      title: 'Layers',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Layers' }],
      actions: `<button class="btn btn-primary" id="new-layer-btn" type="button">+ Add layer</button>`,
    }) +
    `<section class="panel" style="padding:16px">
      <div id="layers-table-slot"></div>
    </section>
    <dialog id="layer-dialog" class="modal wide">
      <form id="layer-form">
        <h2>Add layer</h2>
        <p>Name it, point to the data. Everything else has a sensible default.</p>
        <div class="form-section">
          <div class="sec-label">Where it lives</div>
          <div class="form-grid">
            <label class="field"><span>Workspace</span><select name="workspace" required></select></label>
            <label class="field"><span>Layer name</span><input name="name" required pattern="[A-Za-z0-9_-]+" placeholder="e.g. sentinel2" autocomplete="off"></label>
          </div>
        </div>
        <div class="form-section">
          <div class="sec-label">Upload the data</div>
          <div class="form-grid">
            <div class="field full">
              <div class="upload-row">
                <button type="button" class="btn" id="layer-upload-btn">Upload file(s)…</button>
                <input type="file" id="layer-file" multiple hidden accept="${ACCEPT_UPLOAD}">
                <span class="upload-status" id="layer-upload-status">GeoTIFF/COG (.tif, .tiff), GeoPackage, GeoJSON, Shapefile (.shp + .shx/.dbf/.prj)</span>
              </div>
              <ul class="upload-list" id="layer-upload-list" hidden></ul>
            </div>
          </div>
        </div>
        <details class="advanced">
          <summary>Advanced options · CRS, access, style</summary>
          <div class="form-grid">
            <label class="field"><span>CRS override (optional)</span><input name="epsg" type="number" min="1" max="65535" placeholder="Auto-detect"><small>Only needed for vectors when the CRS cannot be detected.</small></label>
            <div class="field"><span>Public access</span><label class="check-inline"><input type="checkbox" name="public_access"> Allow anonymous data requests</label><small>When auth is enabled, unchecked layers require credentials (workspace must also be public).</small></div>
            <div class="field full">
              <span>Style (optional)</span>
              ${styleEditorHtml({}, { idPrefix: 'new-style' })}
              <small>Saved inline as <code>[layers.style]</code> in this workspace's <code>workspace.toml</code>.</small>
            </div>
          </div>
        </details>
        <p class="form-error" id="layer-error" role="alert"></p>
        <div class="dialog-actions">
          <span class="dialog-note">Saved to this workspace's <code>workspace.toml</code></span>
          <button type="button" class="btn" data-close>Cancel</button>
          <button type="submit" class="btn btn-primary">Add layer</button>
        </div>
      </form>
    </dialog>`;

  const dialog = $('#layer-dialog');
  const form = $('#layer-form');
  const errorEl = $('#layer-error');
  const uploadBtn = $('#layer-upload-btn');
  const fileInput = $('#layer-file');
  const uploadStatus = $('#layer-upload-status');
  const uploadList = $('#layer-upload-list');
  const uploadHint = uploadStatus.textContent;
  const styleEditor = form.querySelector('[data-style-editor]');
  wireStyleEditor(styleEditor, { onError: (message) => { errorEl.textContent = message; } });
  const styleStatus = styleEditor.querySelector('[data-style-status]');
  const styleHint = styleStatus.textContent;
  let allLayers = [];
  let table;
  let uploadedSource = '';

  uploadBtn.addEventListener('click', () => {
    if (!form.elements.workspace.value) {
      errorEl.textContent = 'Create a workspace first before uploading.';
      return;
    }
    errorEl.textContent = '';
    fileInput.click();
  });
  fileInput.addEventListener('change', async () => {
    const files = Array.from(fileInput.files || []);
    if (!files.length) return;
    const ws = form.elements.workspace.value;
    uploadBtn.disabled = true;
    uploadStatus.textContent = 'Uploading…';
    errorEl.textContent = '';
    try {
      const saved = await uploadFiles(ws, files);
      uploadedSource = primaryUploadedPath(saved);
      if (!form.elements.name.value.trim()) {
        const primary = saved.find((f) => f.name.toLowerCase().endsWith('.shp')) || saved[0];
        form.elements.name.value = fileStem(primary.name);
      }
      uploadStatus.textContent = `Uploaded ${saved.length} file(s) to ${ws}/data/`;
      uploadList.hidden = false;
      uploadList.innerHTML = uploadListHtml(saved);
    } catch (err) {
      errorEl.textContent = err.message;
      uploadStatus.textContent = 'Upload failed';
    } finally {
      uploadBtn.disabled = false;
      fileInput.value = '';
    }
  });

  async function refreshWorkspaceSelect() {
    const ws = await api('/workspaces');
    const names = ws.workspaces || [];
    form.elements.workspace.innerHTML = names
      .map((n) => `<option value="${esc(n)}">${esc(n)}</option>`)
      .join('');
    if (initialWs && names.includes(initialWs)) form.elements.workspace.value = initialWs;
    return names;
  }

  const openDialog = async () => {
    await refreshWorkspaceSelect();
    form.reset();
    errorEl.textContent = '';
    uploadStatus.textContent = uploadHint;
    uploadList.hidden = true;
    uploadList.innerHTML = '';
    uploadedSource = '';
    fileInput.value = '';
    fillStyleEditor(styleEditor, {});
    styleStatus.textContent = styleHint;
    await refreshWorkspaceSelect();
    dialog.showModal();
    form.elements.name.focus();
  };
  $('#new-layer-btn').addEventListener('click', openDialog);
  dialog.querySelector('[data-close]').addEventListener('click', () => dialog.close());
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errorEl.textContent = '';
    if (!uploadedSource) {
      errorEl.textContent = 'Upload a data file first.';
      return;
    }
    const ws = form.elements.workspace.value;
    const epsgRaw = form.elements.epsg.value.trim();
    const body = {
      name: form.elements.name.value.trim(),
      source: uploadedSource,
      access: { public: form.elements.public_access.checked },
    };
    if (epsgRaw) body.epsg = Number(epsgRaw);
    try {
      const style = readStyleEditor(styleEditor);
      if (style) body.style = style;
    } catch (err) {
      errorEl.textContent = err.message;
      return;
    }
    try {
      await api(`/workspaces/${encodeURIComponent(ws)}/layers`, { method: 'POST', body });
      dialog.close();
      await load();
      await refreshSearchIndex();
      refreshHealth();
      showFlash('success', `Layer "${body.name}" added to workspace "${ws}".`);
    } catch (err) {
      errorEl.textContent = err.message;
    }
  });

  const deleteLayers = async (keys, tableApi) => {
    const rows = keys.map((k) => {
      const [workspace, name] = k.split('/');
      return { workspace, name };
    });
    const single = rows.length === 1;
    const ok = await confirmDialog({
      title: single ? `Delete layer "${rows[0].name}"?` : `Delete ${rows.length} layers?`,
      message: single
        ? 'The layer is removed from its workspace workspace.toml. Group layers inside it are removed too.'
        : 'The selected layers are removed from their workspace workspace.toml files. Group layers include their children.',
      okText: single ? 'Delete layer' : `Delete ${rows.length} layers`,
    });
    if (!ok) return;
    try {
      for (const row of rows) {
        await api(`/workspaces/${encodeURIComponent(row.workspace)}/layers/${encodeURIComponent(row.name)}`, {
          method: 'DELETE',
        });
      }
      tableApi.clearSelection();
      await load();
      await refreshSearchIndex();
      refreshHealth();
      showFlash('success', single ? `Layer "${rows[0].name}" deleted.` : `${rows.length} layers deleted.`);
    } catch (err) {
      showFlash('error', err.message);
    }
  };

  const workspaceFilter = document.createElement('label');
  workspaceFilter.className = 'field';
  workspaceFilter.innerHTML = `<span>Workspace</span><select aria-label="Filter by workspace"><option value="">All workspaces</option></select>`;
  const workspaceSelect = workspaceFilter.querySelector('select');
  const kindFilter = document.createElement('label');
  kindFilter.className = 'field';
  kindFilter.innerHTML = `<span>Type</span><select aria-label="Filter by type"><option value="">All types</option><option value="raster">Raster</option><option value="vector">Vector</option><option value="group">Group</option></select>`;
  const kindSelect = kindFilter.querySelector('select');
  const filterBar = document.createElement('div');
  filterBar.className = 'table-toolbar';
  filterBar.append(workspaceFilter, kindFilter);

  async function load() {
    const [wsRes, layers] = await Promise.all([api('/workspaces'), api('/layers')]);
    allLayers = layers || [];
    const names = wsRes.workspaces || [];
    const current = workspaceSelect.value || initialWs;
    workspaceSelect.innerHTML =
      `<option value="">All workspaces</option>` +
      names.map((n) => `<option value="${esc(n)}">${esc(n)}</option>`).join('');
    if (names.includes(current)) workspaceSelect.value = current;
    applyFilters();
    await refreshWorkspaceSelect();
  }

  function applyFilters() {
    const ws = workspaceSelect.value;
    const kind = kindSelect.value;
    const filtered = allLayers.filter((l) => (!ws || l.workspace === ws) && (!kind || (kind === 'group' ? l.group : l.kind === kind && !l.group)));
    table.setRows(filtered);
  }

  workspaceSelect.addEventListener('change', () => {
    applyFilters();
    const url = new URL(location.href);
    if (workspaceSelect.value) url.searchParams.set('workspace', workspaceSelect.value);
    else url.searchParams.delete('workspace');
    history.replaceState({}, '', url);
  });
  kindSelect.addEventListener('change', applyFilters);

  table = createDataTable({
    rowKey: (r) => `${r.workspace}/${r.name}`,
    searchPlaceholder: 'Search layers by name, source, CRS…',
    emptyText: 'No layers match the current filters.',
    bulkLabel: 'Delete selected layers',
    columns: [
      { key: 'kind', label: 'Type', value: (r) => (r.group ? 'group' : r.kind), render: (r) => kindBadge(r.group ? 'group' : r.kind) },
      {
        key: 'name',
        label: 'Name',
        value: (r) => `${r.workspace}/${r.name}`,
        render: (r) => {
          const indent = '&nbsp;'.repeat(Math.max(0, r.depth || 0) * 3);
          const label = `${indent}${r.group ? '' : ''}<strong>${esc(r.name)}</strong>`;
          if (r.group) return label;
          const href = `${ADMIN}/data/layers/${encodeURIComponent(r.workspace)}/${encodeURIComponent(r.name)}`;
          return `${indent}<a href="${href}" data-link><strong>${esc(r.name)}</strong></a>`;
        },
      },
      { key: 'workspace', label: 'Workspace', render: (r) => esc(r.workspace) },
      {
        key: 'source',
        label: 'Source',
        className: 'source-cell',
        value: (r) => r.source || '',
        render: (r) => (r.source ? `<span class="source-code">${esc(r.source)}</span>` : '<span class="muted">—</span>'),
      },
      {
        key: 'epsg',
        label: 'CRS',
        value: (r) => r.epsg || '',
        render: (r) => (r.epsg ? `EPSG:${r.epsg}` : '—'),
      },
      {
        key: 'style',
        label: 'Style',
        value: (r) => (r.style ? JSON.stringify(r.style) : ''),
        render: (r) => (r.style ? 'Custom' : '<span class="muted">Default</span>'),
      },
      {
        key: 'access',
        label: 'Access',
        value: (r) => (r.access?.public ? 'public' : 'private'),
        render: (r) => (r.access?.public ? 'Public' : '<span class="muted">Private</span>'),
      },
      {
        key: '__actions',
        label: 'Actions',
        sortable: false,
        searchable: false,
        className: 'actions-cell',
        render: (r) => layerRowActions(r),
      },
    ],
    onAction: (action, row) => {
      if (action === 'delete') deleteLayers([`${row.workspace}/${row.name}`], table);
    },
    onBulkDelete: deleteLayers,
  });

  const slot = $('#layers-table-slot');
  slot.append(filterBar, table.el);
  await load();
  if (query.get('new') === '1') openDialog();
}
