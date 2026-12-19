/*
 * Injected into the map page via initialization_script.
 * Pure front-end: NO Tauri IPC is available here (by design, see DESIGN.md §5.7).
 * Rust drives it through window.eval(): __snOverlay.setOpacity(v) / setMode(m).
 */
(() => {
  if (window.__snOverlay) return;

  const initial = window.__SN_INITIAL__ || { opacity: 1, mode: 'interact' };
  const state = { opacity: initial.opacity, mode: initial.mode };
  let transitionFrame = null;
  let transitionTimer = null;

  const root = () => document.documentElement;

  const ensureBadge = () => {
    if (!document.body || document.getElementById('__sn-badge')) return;
    const b = document.createElement('div');
    b.id = '__sn-badge';
    b.textContent = '操作模式';
    document.body.appendChild(b);
  };

  const apply = () => {
    const el = root();
    if (!el) return;
    el.style.opacity = String(state.opacity);
    el.classList.toggle('sn-mode-interact', state.mode === 'interact');
    el.classList.toggle('sn-mode-view', state.mode === 'view');
    ensureBadge();
  };

  function endModeTransition() {
    cancelAnimationFrame(transitionFrame);
    clearTimeout(transitionTimer);
    transitionFrame = null;
    transitionTimer = null;
    root()?.classList.remove('sn-mode-loading');
  }

  function beginModeTransition() {
    const alreadyLoading = root()?.classList.contains('sn-mode-loading');
    if (!alreadyLoading) window.dispatchEvent(new Event('sn:mode-transition-start'));
    endModeTransition();
    root()?.classList.add('sn-mode-loading');
    // Recover if the follow-up script cannot be delivered during navigation.
    transitionTimer = setTimeout(endModeTransition, 2000);
  }

  function settleMode(viewport) {
    const startedAt = performance.now();
    let stableAt = startedAt;
    let width = window.innerWidth;
    let height = window.innerHeight;

    function check(now) {
      if (width !== window.innerWidth || height !== window.innerHeight) {
        width = window.innerWidth;
        height = window.innerHeight;
        stableAt = now;
      }
      const matchesViewport = !viewport ||
        (Math.abs(width - viewport.width) <= 2 && Math.abs(height - viewport.height) <= 2);
      if ((matchesViewport || now - startedAt >= 1000) && now - stableAt >= 120) {
        window.dispatchEvent(new Event('resize'));
        window.dispatchEvent(new Event('sn:layout-settled'));
        // Let Leaflet and deferred point labels paint the final size before uncovering it.
        transitionFrame = requestAnimationFrame(() => {
          transitionFrame = requestAnimationFrame(endModeTransition);
        });
      } else {
        transitionFrame = requestAnimationFrame(check);
      }
    }

    transitionFrame = requestAnimationFrame(check);
  }

  window.__snOverlay = {
    setOpacity(v) {
      const n = Number(v);
      if (!Number.isFinite(n)) return;
      state.opacity = Math.min(1, Math.max(0.1, n));
      apply();
    },
    beginModeTransition,
    setMode(m, viewport = null) {
      const next = m === 'interact' ? 'interact' : 'view';
      const changed = state.mode !== next;
      const transitioning = changed || root()?.classList.contains('sn-mode-loading');
      if (transitioning) beginModeTransition();
      state.mode = next;
      apply();
      if (changed) {
        window.dispatchEvent(new CustomEvent('sn:mode-changed', { detail: { mode: next } }));
        requestAnimationFrame(() => window.dispatchEvent(new Event('resize')));
      }
      if (transitioning) settleMode(viewport);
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
