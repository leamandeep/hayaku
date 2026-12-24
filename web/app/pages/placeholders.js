import { esc } from '../utils.js';
import { pageHeader } from '../ui.js';

export function placeholderFor(item) {
  return async (root) => {
    root.innerHTML =
      pageHeader({
        title: item.label,
        crumbs: [{ label: 'Home', href: '/' }, { label: item.label }],
      }) +
      `<section class="panel">
        <h2>Planned for Phase ${item.phase || 'later'}</h2>
        <p class="muted">${esc(item.desc || 'This section is not implemented yet.')}</p>
        <p class="muted small">The shell and navigation entry are ready so the full control plane can be built out incrementally.</p>
      </section>`;
  };
}
