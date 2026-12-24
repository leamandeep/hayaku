import { api, ADMIN } from '../api.js';
import { pageHeader, createDataTable, confirmDialog, showFlash } from '../ui.js';
import { $, esc } from '../utils.js';
import { refreshHealth, refreshSearchIndex } from '../main.js';

export async function renderWorkspaces(root) {
  root.innerHTML =
    pageHeader({
      title: 'Workspaces',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Workspaces' }],
      actions: `<button class="btn btn-primary" id="new-ws-btn" type="button">+ New workspace</button>`,
    }) +
    `<section class="panel" style="padding:16px">
      <div id="ws-table-slot"></div>
    </section>
    <dialog id="ws-dialog" class="modal">
      <form id="ws-form">
        <h2>New workspace</h2>
        <p>A workspace is a folder with its own <code>workspace.toml</code>.</p>
        <div class="form-grid">
          <label class="field full"><span>Name</span><input name="name" required pattern="[A-Za-z0-9_-]+" placeholder="e.g. citymap" autocomplete="off"><small>Letters, digits, '-' and '_' only.</small></label>
        </div>
        <p class="form-error" id="ws-error" role="alert"></p>
        <div class="dialog-actions">
          <button type="button" class="btn" data-close>Cancel</button>
          <button type="submit" class="btn btn-primary">Create workspace</button>
        </div>
      </form>
    </dialog>`;

  const dialog = $('#ws-dialog');
  const form = $('#ws-form');
  const errorEl = $('#ws-error');
  const openDialog = () => {
    form.reset();
    errorEl.textContent = '';
    dialog.showModal();
    form.elements.name.focus();
  };
  $('#new-ws-btn').addEventListener('click', openDialog);
  dialog.querySelector('[data-close]').addEventListener('click', () => dialog.close());
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errorEl.textContent = '';
    const name = form.elements.name.value.trim();
    try {
      await api('/workspaces', { method: 'POST', body: { name } });
      dialog.close();
      await load();
      await refreshSearchIndex();
      refreshHealth();
      showFlash('success', `Workspace "${name}" created.`);
    } catch (err) {
      errorEl.textContent = err.message;
    }
  });

  async function load() {
    const [wsRes, layers] = await Promise.all([api('/workspaces'), api('/layers')]);
    const rows = (wsRes.workspaces || []).map((name) => {
      const ls = layers.filter((l) => l.workspace === name);
      return {
        name,
        layers: ls.length,
        rasters: ls.filter((l) => l.kind === 'raster').length,
        vectors: ls.filter((l) => l.kind === 'vector').length,
        groups: ls.filter((l) => l.group).length,
      };
    });
    table.setRows(rows);
  }

  const deleteWorkspaces = async (names, tableApi) => {
    const ok = await confirmDialog({
      title: names.length === 1 ? `Delete workspace "${names[0]}"?` : `Delete ${names.length} workspaces?`,
      message: 'This permanently removes the workspace folder and its workspace.toml. Layers inside it will stop being served.',
      okText: names.length === 1 ? 'Delete workspace' : `Delete ${names.length} workspaces`,
    });
    if (!ok) return;
    try {
      for (const name of names) {
        await api(`/workspaces/${encodeURIComponent(name)}`, { method: 'DELETE' });
      }
      tableApi.clearSelection();
      await load();
      await refreshSearchIndex();
      refreshHealth();
      showFlash('success', names.length === 1 ? `Workspace "${names[0]}" deleted.` : `${names.length} workspaces deleted.`);
    } catch (err) {
      showFlash('error', err.message);
    }
  };

  const table = createDataTable({
    rowKey: 'name',
    searchPlaceholder: 'Search workspaces…',
    emptyText: 'No workspaces yet. Use “New workspace” to create one.',
    bulkLabel: 'Delete selected workspaces',
    columns: [
      {
        key: 'name',
        label: 'Name',
        render: (r) => `<a href="${ADMIN}/data/layers?workspace=${encodeURIComponent(r.name)}" data-link><strong>${esc(r.name)}</strong></a>`,
      },
      { key: 'layers', label: 'Layers', render: (r) => `${r.layers}` },
      { key: 'rasters', label: 'Rasters', render: (r) => `${r.rasters}` },
      { key: 'vectors', label: 'Vectors', render: (r) => `${r.vectors}` },
      { key: 'groups', label: 'Groups', render: (r) => `${r.groups}` },
      {
        key: '__actions',
        label: 'Actions',
        sortable: false,
        searchable: false,
        className: 'actions-cell',
        render: (r) =>
          `<span class="cell-actions">
            <a class="btn btn-sm" href="/w/${encodeURIComponent(r.name)}/" target="_blank" rel="noopener">Map</a>
            <a class="btn btn-sm" href="${ADMIN}/data/layers?workspace=${encodeURIComponent(r.name)}" data-link>Layers</a>
            <button class="btn btn-sm btn-ghost-danger" type="button" data-action="delete" data-key="${esc(r.name)}">Delete</button>
          </span>`,
      },
    ],
    onAction: (action, row) => {
      if (action === 'delete') deleteWorkspaces([row.name], table);
    },
    onBulkDelete: deleteWorkspaces,
  });
  $('#ws-table-slot').appendChild(table.el);
  await load();
  if (new URLSearchParams(location.search).get('new') === '1') openDialog();
}
