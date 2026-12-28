import { ADMIN, state } from './api.js';
import { $ } from './utils.js';
import { esc } from './utils.js';

/* ---------- navigation model ---------- */

export const NAV = [
  {
    section: 'System',
    items: [
      { label: 'Welcome', path: '/' },
      { label: 'Server Status', path: '/status' },
      { label: 'Logs', path: '/logs', adminOnly: true },
      { label: 'About Hayaku', path: '/about' },
      { label: 'Settings', path: '/settings', desc: 'Server, cache, security and accounts.', adminOnly: true },
    ],
  },
  {
    section: 'Data',
    items: [
      { label: 'Layer Preview', path: '/data/preview' },
      { label: 'Workspaces', path: '/data/workspaces' },
      { label: 'Stores', path: '/data/stores' },
      { label: 'Layers', path: '/data/layers' },
      { label: 'Layer Groups', path: '/data/layer-groups' },
    ],
  },
  {
    section: 'Services',
    items: [
      { label: 'WMS', path: '/services/wms', desc: 'Web Map Service.' },
      { label: 'WFS', path: '/services/wfs', desc: 'Web Feature Service.' },
      { label: 'WCS', path: '/services/wcs', desc: 'Web Coverage Service.' },
      { label: 'WMTS', path: '/services/wmts', desc: 'Web Map Tile Service.' },
      { label: 'WPS', path: '/services/wps', phase: 4, desc: 'Web Processing Service settings.' },
      { label: 'CSW', path: '/services/csw', phase: 4, desc: 'Catalogue Service for the Web settings.' },
      { label: 'OGC API - Features', path: '/services/ogcapi', desc: 'OGC API Features.' },
    ],
  },
  {
    section: 'Tile Caching',
    items: [
      { label: 'Tile Layers', path: '/caching/tile-layers', phase: 4, desc: 'Seed and truncate tile caches.' },
      { label: 'Caching Defaults', path: '/caching/defaults', phase: 4, desc: 'Default caching behaviour.' },
      { label: 'Gridsets', path: '/caching/gridsets', phase: 4, desc: 'Custom tile gridsets.' },
      { label: 'Disk Quotas', path: '/caching/quotas', phase: 4, desc: 'Disk cache quotas and eviction.' },
    ],
  },
  {
    section: 'Tools & Demos',
    items: [
      { label: 'Resource Browser', path: '/tools/resources', phase: 5, desc: 'Browse workspace files.' },
      { label: 'Catalog Reload', path: '/tools/reload', phase: 2, desc: 'Reload workspaces and clear caches.' },
    ],
  },
];

export const ALL_NAV_ITEMS = NAV.flatMap((s) => s.items);

function isActive(item, path) {
  if (item.path === '/') return path === '/';
  return path === item.path || path.startsWith(item.path + '/');
}

export function renderNav(path) {
  const nav = $('#nav');
  const isAdmin = state.me?.role === 'admin';
  const html = NAV.map((group) => {
    const visible = group.items.filter((item) => !item.adminOnly || isAdmin);
    if (!visible.length) return '';
    const hasActive = visible.some((i) => isActive(i, path));
    const open = hasActive || group.section === 'System' || group.section === 'Data';
    const links = visible
      .map((item) => {
        const active = isActive(item, path);
        const phase = item.phase ? `<span class="nav-phase">P${item.phase}</span>` : '';
        return `<a class="nav-link${active ? ' active' : ''}" href="${ADMIN}${item.path}" data-link${active ? ' aria-current="page"' : ''}><span>${esc(item.label)}</span>${phase}</a>`;
      })
      .join('');
    return `<details${open ? ' open' : ''}><summary>${esc(group.section)}</summary><div class="nav-links">${links}</div></details>`;
  }).join('');
  nav.innerHTML = html;
}
