import { ADMIN, api, setSessionToken, state } from './api.js';
import { $, esc } from './utils.js';
import { ALL_NAV_ITEMS, renderNav } from './nav.js';
import { confirmDialog, pageHeader } from './ui.js';
import { renderWelcome } from './pages/welcome.js';
import { renderStatus } from './pages/status.js';
import { renderAbout } from './pages/about.js';
import { placeholderFor } from './pages/placeholders.js';
import { renderWorkspaces } from './pages/workspaces.js';
import { renderWorkspaceEdit } from './pages/workspace-edit.js';
import { renderLayers } from './pages/layers.js';
import { renderLayerEdit } from './pages/layer-edit.js';
import { renderLayerGroups } from './pages/layer-groups.js';
import { renderStores } from './pages/stores.js';
import { renderPreview } from './pages/preview.js';
import { renderLogs } from './pages/logs.js';
import { servicePage } from './pages/services.js';
import { renderSettings, applySignedInUser } from './pages/settings.js';
import { renderLogin } from './pages/login.js';

function applyTheme(dark) {
  document.documentElement.dataset.theme = dark ? 'dark' : '';
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', dark ? '#0b1210' : '#ffffff');
  const btn = $('#theme-toggle');
  if (btn) {
    btn.setAttribute('aria-label', dark ? 'Switch to light mode' : 'Switch to dark mode');
  }
}

function initTheme() {
  const dark = localStorage.getItem('hayaku-theme') === 'dark';
  applyTheme(dark);
  const btn = $('#theme-toggle');
  if (btn) {
    btn.addEventListener('click', () => {
      const next = !document.documentElement.dataset.theme;
      localStorage.setItem('hayaku-theme', next ? 'dark' : 'light');
      applyTheme(next);
    });
  }
}

export function refreshHealth() {
  api('/status')
    .then((status) => {
      state.status = status;
    })
    .catch(() => {});
}

let searchIndex = [];

export async function refreshSearchIndex() {
  const isAdmin = state.me?.role === 'admin';
  const staticEntries = [
    { label: 'Welcome dashboard', path: '/' },
    { label: 'Server Status', path: '/status' },
    { label: 'Logs', path: '/logs', adminOnly: true },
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
    { label: 'Settings', path: '/settings', adminOnly: true },
  ].filter((e) => !e.adminOnly || isAdmin);
  const entries = staticEntries.map((e) => ({ value: e.label, path: e.path }));
  try {
    const [wsRes, layers] = await Promise.all([api('/workspaces'), api('/layers')]);
    for (const ws of wsRes.workspaces || []) {
      entries.push({ value: `Workspace: ${ws}`, path: `/data/workspaces/${encodeURIComponent(ws)}` });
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
  const logout = $('#logout-btn');
  if (logout) {
    logout.addEventListener('click', async () => {
      try {
        await api('/accounts/logout', { method: 'POST' });
      } finally {
        setSessionToken('');
        location.href = `${ADMIN}/`;
      }
    });
  }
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

  const isAdmin = state.me?.role === 'admin';
  if (!isAdmin && (path === '/logs' || path.startsWith('/settings') || path.startsWith('/security'))) {
    root.innerHTML =
      pageHeader({ title: 'Administrator access required', crumbs: [{ label: 'Home', href: '/' }, { label: 'Restricted' }] }) +
      `<section class="panel"><p class="muted">This page is only available to administrators.</p><p><a href="${ADMIN}/" data-link>Back to Welcome</a></p></section>`;
    return;
  }

  const workspaceMatch = path.match(/^\/data\/workspaces\/([^/]+)$/);
  const detailMatch = path.match(/^\/data\/layers\/([^/]+)\/([^/]+)$/);
  try {
    if (workspaceMatch) {
      await renderWorkspaceEdit(root, decodeURIComponent(workspaceMatch[1]));
      return;
    }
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

async function checkForUpdate() {
  try {
    const update = await api('/update');
    if (!update.available) return;
    const slot = $('#update-slot');
    if (!slot) return;
    slot.innerHTML = `<div class="alert alert-warning update-alert">
      <span>A new Hayaku release is available: <strong>v${esc(update.latest)}</strong> (you have v${esc(update.current)}). <a href="${esc(update.url)}" target="_blank" rel="noopener">View release</a></span>
      <button class="close" type="button" aria-label="Dismiss">×</button>
    </div>`;
    slot.querySelector('.close').addEventListener('click', () => {
      slot.innerHTML = '';
    });
  } catch {
    // Update check is best-effort; offline or rate-limited servers stay quiet.
  }
}

async function boot() {
  try {
    state.me = await api('/auth/me');
  } catch {
    renderLogin($('#login-screen'));
    return;
  }
  applySignedInUser(state.me.username);
  $('#login-screen').hidden = true;
  $('#shell').hidden = false;
  setupTopbar();
  refreshHealth();
  refreshSearchIndex();
  checkForUpdate();
  renderRoute();
}

initTheme();
boot();
