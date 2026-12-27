import { ADMIN, api, state } from './api.js';
import { $ } from './utils.js';
import { ALL_NAV_ITEMS, renderNav } from './nav.js';
import { confirmDialog, pageHeader } from './ui.js';
import { renderWelcome } from './pages/welcome.js';
import { renderStatus } from './pages/status.js';
import { renderAbout } from './pages/about.js';
import { placeholderFor } from './pages/placeholders.js';
import { renderWorkspaces } from './pages/workspaces.js';
import { renderLayers } from './pages/layers.js';
import { renderLayerEdit } from './pages/layer-edit.js';
import { renderLayerGroups } from './pages/layer-groups.js';
import { renderStores } from './pages/stores.js';
import { renderPreview } from './pages/preview.js';
import { renderLogs } from './pages/logs.js';
import { servicePage } from './pages/services.js';
import { renderSettings, signedInUser, applySignedInUser } from './pages/settings.js';

export function refreshHealth() {
  api('/status')
    .then((status) => {
      state.status = status;
      const pill = $('#health-pill');
      pill.classList.remove('offline');
      $('#health-text').textContent = `Online · :${status.port}`;
    })
    .catch(() => {
      const pill = $('#health-pill');
      pill.classList.add('offline');
      $('#health-text').textContent = 'Offline';
    });
}

let searchIndex = [];

export async function refreshSearchIndex() {
  const staticEntries = [
    { label: 'Welcome dashboard', path: '/' },
    { label: 'Server Status', path: '/status' },
    { label: 'Logs', path: '/logs' },
    { label: 'Layer Preview', path: '/data/preview' },
    { label: 'Workspaces', path: '/data/workspaces' },
    { label: 'Stores', path: '/data/stores' },
    { label: 'Layers', path: '/data/layers' },
    { label: 'Layer Groups', path: '/data/layer-groups' },
    { label: 'WMS', path: '/services/wms' },
    { label: 'WMTS', path: '/services/wmts' },
    { label: 'WFS', path: '/services/wfs' },
    { label: 'WCS', path: '/services/wcs' },
    { label: 'OGC API - Features', path: '/services/ogcapi' },
    { label: 'About Hayaku', path: '/about' },
  ];
  const entries = staticEntries.map((e) => ({ value: e.label, path: e.path }));
  try {
    const [wsRes, layers] = await Promise.all([api('/workspaces'), api('/layers')]);
    for (const ws of wsRes.workspaces || []) {
      entries.push({ value: `Workspace: ${ws}`, path: '/data/workspaces' });
    }
    for (const layer of layers || []) {
      entries.push({
        value: `Layer: ${layer.workspace}/${layer.name}`,
        path: layer.group
          ? '/data/layer-groups'
          : `/data/layers/${encodeURIComponent(layer.workspace)}/${encodeURIComponent(layer.name)}`,
      });
    }
  } catch {
    // Search still works for static pages when the API is unavailable.
  }
  searchIndex = entries;
  const datalist = $('#search-options');
  datalist.innerHTML = entries
    .map((e) => `<option value="${e.value.replaceAll('"', '&quot;')}"></option>`)
    .join('');
}

export function parseLocation() {
  let path = location.pathname;
  if (path.startsWith(ADMIN)) path = path.slice(ADMIN.length);
  if (!path) path = '/';
  return { path, query: new URLSearchParams(location.search) };
}

export function navigate(path, { replace = false } = {}) {
  if (!path.startsWith('/')) path = '/' + path;
  const url = ADMIN + (path === '/' ? '/' : path);
  if (replace) history.replaceState({}, '', url);
  else history.pushState({}, '', url);
  renderRoute();
}

export async function guardedNavigate(path) {
  if (state.dirty) {
    const ok = await confirmDialog({
      title: 'Discard unsaved changes?',
      message: 'You have unsaved changes on this page. Leaving will discard them.',
      okText: 'Discard changes',
    });
    if (!ok) return false;
    state.dirty = false;
  }
  navigate(path);
  return true;
}

document.addEventListener('click', async (e) => {
  const link = e.target.closest('a[data-link]');
  if (!link) return;
  if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
  e.preventDefault();
  const href = link.getAttribute('href');
  if (!href || !href.startsWith(ADMIN)) return;
  await guardedNavigate(href.slice(ADMIN.length) || '/');
});

window.addEventListener('popstate', () => {
  renderRoute();
});

window.addEventListener('beforeunload', (e) => {
  if (state.dirty) {
    e.preventDefault();
    e.returnValue = '';
  }
});

function setupTopbar() {
  $('#nav-toggle').addEventListener('click', () => {
    const shell = $('#shell');
    const open = !shell.classList.contains('nav-open');
    shell.classList.toggle('nav-open', open);
    $('#nav-toggle').setAttribute('aria-expanded', String(open));
  });

  const search = $('#global-search');
  const go = () => {
    const value = search.value.trim().toLowerCase();
    if (!value) return;
    const match =
      searchIndex.find((e) => e.value.toLowerCase() === value) ||
      searchIndex.find((e) => e.value.toLowerCase().includes(value));
    if (match) {
      search.value = '';
      guardedNavigate(match.path);
    }
  };
  search.addEventListener('change', go);
  search.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      go();
    }
  });
  document.addEventListener('keydown', (e) => {
    if (e.key !== '/' || e.ctrlKey || e.metaKey || e.altKey) return;
    const tag = (e.target.tagName || '').toLowerCase();
    if (tag === 'input' || tag === 'textarea' || tag === 'select' || e.target.isContentEditable) return;
    e.preventDefault();
    search.focus();
    search.select();
  });
}

const PAGES = {
  '/': renderWelcome,
  '/status': renderStatus,
  '/logs': renderLogs,
  '/about': renderAbout,
  '/data/workspaces': renderWorkspaces,
  '/data/stores': renderStores,
  '/data/layers': renderLayers,
  '/data/layer-groups': renderLayerGroups,
  '/data/preview': renderPreview,
  '/services/wms': servicePage('wms'),
  '/services/wmts': servicePage('wmts'),
  '/services/wfs': servicePage('wfs'),
  '/services/wcs': servicePage('wcs'),
  '/services/ogcapi': servicePage('ogcapi'),
  '/settings': renderSettings,
  '/settings/global': (root, query) => renderSettings(root, query ?? new URLSearchParams('tab=server')),
  '/security/settings': (root) => renderSettings(root, new URLSearchParams('tab=security')),
  '/security/authentication': (root) => renderSettings(root, new URLSearchParams('tab=security')),
  '/security/users': (root) => renderSettings(root, new URLSearchParams('tab=accounts')),
};

async function renderRoute() {
  if (typeof state.pageCleanup === 'function') {
    state.pageCleanup();
  }
  state.pageCleanup = null;
  state.dirty = false;
  const { path, query } = parseLocation();
  renderNav(path);
  const root = $('#page-root');
  const content = $('#content');
  if (content) content.scrollTop = 0;

  const detailMatch = path.match(/^\/data\/layers\/([^/]+)\/([^/]+)$/);
  try {
    if (detailMatch) {
      await renderLayerEdit(root, decodeURIComponent(detailMatch[1]), decodeURIComponent(detailMatch[2]), query);
      return;
    }
    const page = PAGES[path];
    if (page) {
      await page(root, query);
      return;
    }
    const navItem = ALL_NAV_ITEMS.find((i) => i.path === path);
    if (navItem) {
      await placeholderFor(navItem)(root);
      return;
    }
    root.innerHTML =
      pageHeader({ title: 'Page not found', crumbs: [{ label: 'Home', href: '/' }, { label: 'Not found' }] }) +
      `<section class="panel"><p class="muted">No page at <code>${path}</code>.</p><p><a href="${ADMIN}/" data-link>Back to Welcome</a></p></section>`;
  } catch (err) {
    root.innerHTML =
      pageHeader({ title: 'Something went wrong', crumbs: [{ label: 'Home', href: '/' }] }) +
      `<section class="panel"><p class="form-error">${String(err.message || err)}</p><p><a href="${ADMIN}/" data-link>Back to Welcome</a></p></section>`;
  }
}

setupTopbar();
applySignedInUser(signedInUser());
refreshHealth();
refreshSearchIndex();
renderRoute();
