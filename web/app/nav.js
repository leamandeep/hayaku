import { ADMIN } from './api.js';
import { $ } from './utils.js';
import { esc } from './utils.js';

/* ---------- navigation model ---------- */

export const NAV = [
  {
    section: 'About & Status',
    items: [
      { label: 'Welcome', path: '/' },
      { label: 'Server Status', path: '/status' },
      { label: 'Logs', path: '/logs' },
      { label: 'About Hayaku', path: '/about' },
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
      { label: 'WMS', path: '/services/wms', phase: 4, desc: 'Web Map Service settings.' },
      { label: 'WFS', path: '/services/wfs', phase: 4, desc: 'Web Feature Service settings.' },
      { label: 'WCS', path: '/services/wcs', phase: 4, desc: 'Web Coverage Service settings.' },
      { label: 'WMTS', path: '/services/wmts', phase: 4, desc: 'Web Map Tile Service settings.' },
      { label: 'WPS', path: '/services/wps', phase: 4, desc: 'Web Processing Service settings.' },
      { label: 'CSW', path: '/services/csw', phase: 4, desc: 'Catalogue Service for the Web settings.' },
      { label: 'OGC API - Features', path: '/services/ogcapi', phase: 4, desc: 'OGC API Features settings.' },
    ],
  },
  {
    section: 'Settings',
    items: [
      { label: 'Global', path: '/settings/global', phase: 4, desc: 'Server-wide global settings.' },
      { label: 'Image Processing', path: '/settings/image-processing', phase: 4, desc: 'Raster image processing defaults.' },
      { label: 'Raster Access', path: '/settings/raster-access', phase: 4, desc: 'Raster reading and overview settings.' },
      { label: 'Contact', path: '/settings/contact', phase: 4, desc: 'Service contact information.' },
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
    section: 'Security',
    items: [
      { label: 'Settings', path: '/security/settings', phase: 5, desc: 'Security configuration.' },
      { label: 'Authentication', path: '/security/authentication', phase: 5, desc: 'Authentication providers.' },
      { label: 'Users & Groups', path: '/security/users', phase: 5, desc: 'Users, groups and roles.' },
      { label: 'Data Rules', path: '/security/data-rules', phase: 5, desc: 'Layer and workspace access rules.' },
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
  const html = NAV.map((group) => {
    const hasActive = group.items.some((i) => isActive(i, path));
    const open = hasActive || group.section === 'About & Status' || group.section === 'Data';
    const links = group.items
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
