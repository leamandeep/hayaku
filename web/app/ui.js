import { ADMIN } from './api.js';
import { $, esc } from './utils.js';

/* ---------- dialogs, alerts, components ---------- */

export function confirmDialog({ title, message, okText = 'Confirm', danger = true }) {
  const dialog = $('#confirm-dialog');
  $('#confirm-title').textContent = title || 'Confirm';
  $('#confirm-message').textContent = message || '';
  const ok = $('#confirm-ok');
  const cancel = $('#confirm-cancel');
  ok.textContent = okText;
  ok.className = `btn ${danger ? 'btn-danger' : 'btn-primary'}`;
  return new Promise((resolve) => {
    const cleanup = (result) => {
      ok.removeEventListener('click', onOk);
      cancel.removeEventListener('click', onCancel);
      dialog.removeEventListener('close', onClose);
      dialog.close();
      resolve(result);
    };
    const onOk = () => cleanup(true);
    const onCancel = () => cleanup(false);
    const onClose = () => cleanup(false);
    ok.addEventListener('click', onOk);
    cancel.addEventListener('click', onCancel);
    dialog.addEventListener('close', onClose);
    dialog.showModal();
    ok.focus();
  });
}

export function showFlash(type, message) {
  const slot = $('#flash-slot');
  if (!slot) return;
  const div = document.createElement('div');
  div.className = `alert alert-${type}`;
  div.setAttribute('role', type === 'error' ? 'alert' : 'status');
  div.innerHTML = `<span>${esc(message)}</span><button class="close" type="button" aria-label="Dismiss">×</button>`;
  div.querySelector('.close').onclick = () => div.remove();
  slot.append(div);
}

export function clearFlash() {
  const slot = $('#flash-slot');
  if (slot) slot.innerHTML = '';
}

export function pageHeader({ title, crumbs = [], actions = '' }) {
  const crumbHtml = crumbs
    .map((c, i) => {
      const sep = i > 0 ? '<span class="sep">/</span>' : '';
      const link = c.href ? `<a href="${ADMIN}${c.href}" data-link>${esc(c.label)}</a>` : `<span>${esc(c.label)}</span>`;
      return sep + link;
    })
    .join('');
  return `<header class="page-header">
    <div class="page-heading">
      ${crumbs.length ? `<nav class="breadcrumbs" aria-label="Breadcrumb">${crumbHtml}</nav>` : ''}
      <h1>${esc(title)}</h1>
    </div>
    ${actions ? `<div class="page-actions">${actions}</div>` : ''}
  </header>
  <div id="flash-slot"></div>`;
}

/* ---------- data table component ---------- */

export function createDataTable({
  columns,
  rows,
  rowKey,
  selectable = true,
  searchPlaceholder = 'Search…',
  pageSize = 10,
  emptyText = 'Nothing here yet.',
  toolbarExtra = null,
  onAction = null,
  onBulkDelete = null,
  bulkLabel = 'Delete selected',
}) {
  const el = document.createElement('div');
  const toolbar = document.createElement('div');
  toolbar.className = 'table-toolbar';
  const searchField = document.createElement('label');
  searchField.className = 'field search-field';
  searchField.innerHTML = `<span>Search</span><input type="search" aria-label="Search table" placeholder="${esc(searchPlaceholder)}">`;
  const searchInput = searchField.querySelector('input');
  toolbar.appendChild(searchField);
  if (toolbarExtra) toolbar.appendChild(toolbarExtra);

  const bulkBar = document.createElement('div');
  bulkBar.className = 'bulk-bar';
  bulkBar.hidden = true;

  const tableWrap = document.createElement('div');
  tableWrap.className = 'table-wrap';
  const table = document.createElement('table');
  table.className = 'data-table';
  tableWrap.appendChild(table);

  const footer = document.createElement('div');
  footer.className = 'table-footer';

  el.append(toolbar, bulkBar, tableWrap, footer);

  let currentRows = rows || [];
  let sortKey = null;
  let sortDir = 1;
  let page = 0;
  let query = '';
  const selected = new Set();
  const getKey = typeof rowKey === 'function' ? rowKey : (r) => r[rowKey];
  let rowsByKey = new Map();

  const valueOf = (col, row) => {
    if (col.value) return col.value(row);
    return row[col.key];
  };

  const filteredSorted = () => {
    const q = query.trim().toLowerCase();
    let list = currentRows;
    if (q) {
      list = list.filter((row) =>
        columns.some((col) => {
          if (col.searchable === false) return false;
          const v = valueOf(col, row);
          return String(v ?? '').toLowerCase().includes(q);
        }),
      );
    }
    if (sortKey) {
      const col = columns.find((c) => c.key === sortKey);
      if (col) {
        list = [...list].sort((a, b) => {
          const va = valueOf(col, a);
          const vb = valueOf(col, b);
          if (va == null && vb == null) return 0;
          if (va == null) return 1;
          if (vb == null) return -1;
          let cmp;
          if (typeof va === 'number' && typeof vb === 'number') cmp = va - vb;
          else cmp = String(va).localeCompare(String(vb), undefined, { numeric: true });
          return cmp * sortDir;
        });
      }
    }
    return list;
  };

  const renderHead = (list) => {
    const selectTh = selectable
      ? `<th class="check-col"><input type="checkbox" id="dt-select-all" aria-label="Select all on page"></th>`
      : '';
    const ths = columns
      .map((col) => {
        if (col.sortable === false) return `<th scope="col">${esc(col.label)}</th>`;
        const indicator = sortKey === col.key ? (sortDir > 0 ? ' ▲' : ' ▼') : '';
        const ariaSort = sortKey === col.key ? (sortDir > 0 ? 'ascending' : 'descending') : 'none';
        return `<th scope="col" aria-sort="${ariaSort}"><button type="button" class="sort-btn" data-sort="${esc(col.key)}">${esc(col.label)}${indicator}</button></th>`;
      })
      .join('');
    table.innerHTML = `<thead><tr>${selectTh}${ths}</tr></thead><tbody></tbody>`;
    const selectAll = table.querySelector('#dt-select-all');
    if (selectAll) {
      const pageRows = list.slice(page * pageSize, (page + 1) * pageSize);
      const keys = pageRows.map(getKey);
      selectAll.checked = keys.length > 0 && keys.every((k) => selected.has(k));
      selectAll.indeterminate = !selectAll.checked && keys.some((k) => selected.has(k));
      selectAll.onchange = () => {
        for (const k of keys) {
          if (selectAll.checked) selected.add(k);
          else selected.delete(k);
        }
        render();
      };
    }
  };

  const renderBody = (list) => {
    const tbody = table.querySelector('tbody');
    if (!tbody) return;
    const totalPages = Math.max(1, Math.ceil(list.length / pageSize));
    if (page >= totalPages) page = totalPages - 1;
    const pageRows = list.slice(page * pageSize, (page + 1) * pageSize);
    if (!pageRows.length) {
      const colspan = columns.length + (selectable ? 1 : 0);
      tbody.innerHTML = `<tr><td colspan="${colspan}"><div class="empty-state">${esc(emptyText)}</div></td></tr>`;
      return;
    }
    rowsByKey = new Map(currentRows.map((r) => [String(getKey(r)), r]));
    tbody.innerHTML = pageRows
      .map((row) => {
        const key = String(getKey(row));
        const check = selectable
          ? `<td class="check-col"><input type="checkbox" data-select="${esc(key)}" aria-label="Select row"${selected.has(key) ? ' checked' : ''}></td>`
          : '';
        const cells = columns
          .map((col) => {
            const cls = col.className ? ` class="${col.className}"` : '';
            const content = col.render ? col.render(row) : esc(valueOf(col, row) ?? '');
            return `<td${cls}>${content}</td>`;
          })
          .join('');
        return `<tr>${check}${cells}</tr>`;
      })
      .join('');
  };

  const renderBulk = () => {
    if (!onBulkDelete || !selectable || selected.size === 0) {
      bulkBar.hidden = true;
      bulkBar.innerHTML = '';
      return;
    }
    bulkBar.hidden = false;
    bulkBar.innerHTML = `<span>${selected.size} selected</span>
      <button type="button" class="btn btn-danger btn-sm" data-bulk="delete">${esc(bulkLabel)}</button>
      <button type="button" class="btn btn-sm" data-bulk="clear">Clear selection</button>`;
  };

  const renderFooter = (list) => {
    const totalPages = Math.max(1, Math.ceil(list.length / pageSize));
    const start = list.length ? page * pageSize + 1 : 0;
    const end = Math.min(list.length, (page + 1) * pageSize);
    footer.innerHTML = `<span>Showing ${start}–${end} of ${list.length}</span>
      <div class="pager">
        <button type="button" class="btn btn-sm" data-page="prev"${page === 0 ? ' disabled' : ''}>Prev</button>
        <span>Page ${page + 1} of ${totalPages}</span>
        <button type="button" class="btn btn-sm" data-page="next"${page + 1 >= totalPages ? ' disabled' : ''}>Next</button>
      </div>`;
  };

  const render = () => {
    const list = filteredSorted();
    renderHead(list);
    renderBody(list);
    renderFooter(list);
    renderBulk();
  };

  searchInput.addEventListener('input', () => {
    query = searchInput.value;
    page = 0;
    render();
  });

  table.addEventListener('click', (e) => {
    const sortBtn = e.target.closest('[data-sort]');
    if (sortBtn) {
      const key = sortBtn.getAttribute('data-sort');
      if (sortKey === key) sortDir = -sortDir;
      else {
        sortKey = key;
        sortDir = 1;
      }
      render();
      return;
    }
    const actionBtn = e.target.closest('[data-action]');
    if (actionBtn && onAction) {
      const key = actionBtn.getAttribute('data-key');
      const row = rowsByKey.get(String(key));
      if (row) onAction(actionBtn.getAttribute('data-action'), row, api);
    }
  });

  table.addEventListener('change', (e) => {
    const cb = e.target.closest('input[data-select]');
    if (!cb) return;
    const key = cb.getAttribute('data-select');
    if (cb.checked) selected.add(key);
    else selected.delete(key);
    render();
  });

  bulkBar.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-bulk]');
    if (!btn) return;
    if (btn.getAttribute('data-bulk') === 'clear') {
      selected.clear();
      render();
    } else if (onBulkDelete) {
      onBulkDelete(Array.from(selected), tableApi);
    }
  });

  footer.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-page]');
    if (!btn) return;
    const list = filteredSorted();
    const totalPages = Math.max(1, Math.ceil(list.length / pageSize));
    if (btn.getAttribute('data-page') === 'prev') page = Math.max(0, page - 1);
    else page = Math.min(totalPages - 1, page + 1);
    render();
  });

  const tableApi = {
    el,
    setRows(newRows) {
      currentRows = newRows || [];
      const validKeys = new Set(currentRows.map((r) => String(getKey(r))));
      for (const k of Array.from(selected)) if (!validKeys.has(k)) selected.delete(k);
      render();
    },
    clearSelection() {
      selected.clear();
      render();
    },
    getSelected() {
      return Array.from(selected);
    },
  };

  render();
  return tableApi;
}
