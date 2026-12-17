/*
 * Injected into the local page (src/index.html) via initialization_script.
 * Pure front-end: NO Tauri IPC is available here (by design, see DESIGN.md §5.7).
 * Rust drives it through window.eval(): __snOverlay.setOpacity(v) / setMode(m).
 */
(() => {
  if (window.__snOverlay) return;

  const initial = window.__SN_INITIAL__ || { opacity: 1, mode: 'view' };
  const state = { opacity: initial.opacity, mode: initial.mode };

  const root = () => document.documentElement;

  const ensureBadge = () => {
    if (!document.body || document.getElementById('__sn-badge')) return;
    const b = document.createElement('div');
    b.id = '__sn-badge';
    b.textContent = '操作模式 · 再按热键返回查看模式';
    document.body.appendChild(b);
  };

  const apply = () => {
    const el = root();
    if (!el) return;
    el.style.opacity = String(state.opacity);
    el.classList.toggle('sn-mode-interact', state.mode === 'interact');
    ensureBadge();
  };

  window.__snOverlay = {
    setOpacity(v) {
      const n = Number(v);
      if (!Number.isFinite(n)) return;
      state.opacity = Math.min(1, Math.max(0.1, n));
      apply();
    },
    setMode(m) {
      state.mode = m === 'interact' ? 'interact' : 'view';
      apply();
    },
    get state() {
      return { ...state };
    },
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', apply);
  } else {
    apply();
  }
})();
