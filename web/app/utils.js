// Shared formatting and DOM helpers.
export const esc = (value) =>
  String(value ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');

export const $ = (sel, root = document) => root.querySelector(sel);

export function formatDuration(seconds) {
  const s = Math.max(0, Math.floor(seconds || 0));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${s % 60}s`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h ${m % 60}m`;
  const d = Math.floor(h / 24);
  return `${d}d ${h % 24}h`;
}

export function formatBounds(b) {
  if (!b || !Array.isArray(b) || b.length !== 4) return '—';
  return b.map((v) => Number(v).toFixed(4)).join(', ');
}

export function formatBytes(n) {
  if (n == null) return '—';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

export function kindBadge(kind) {
  const k = String(kind || 'unknown');
  const cls = ['raster', 'vector', 'group'].includes(k) ? k : 'unknown';
  return `<span class="badge badge-${cls}">${esc(k)}</span>`;
}

export function storeType(source) {
  const s = String(source || '').toLowerCase();
  if (s.startsWith('http://') || s.startsWith('https://')) {
    return s.includes('.tif') ? 'Remote GeoTIFF / COG' : 'Remote file';
  }
  if (s.endsWith('.tif') || s.endsWith('.tiff')) return 'GeoTIFF / COG';
  if (s.endsWith('.gpkg')) return 'GeoPackage';
  if (s.endsWith('.geojson') || s.endsWith('.json')) return 'GeoJSON';
  if (s.endsWith('.shp')) return 'Shapefile';
  return 'File';
}
