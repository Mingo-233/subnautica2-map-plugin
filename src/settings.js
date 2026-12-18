const $ = (id) => document.getElementById(id);

function captureKeyName(event) {
  if (event.ctrlKey || event.metaKey || event.altKey) return null;
  const { key } = event;
  if (/^F([1-9]|1[0-9]|2[0-4])$/i.test(key)) return key.toUpperCase();
  if (/^[a-z0-9]$/i.test(key)) return key.toUpperCase();
  if (key === '`' || key === '~') return '`';
  return null;
}

function linesToList(text) {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

export function initSettings() {
  const invoke = window.__TAURI__?.core?.invoke;
  const toggleBtn = $('settings-toggle');
  const modal = $('settings-modal');
  if (!invoke || !toggleBtn || !modal) return;

  toggleBtn.hidden = false;

  const form = $('settings-form');
  const modeButtons = [...modal.querySelectorAll('.mode-option')];
  const opacityInput = $('setting-opacity');
  const opacityValue = $('setting-opacity-value');
  const presetButtons = [...modal.querySelectorAll('.preset-chip')];
  const toggleKeyInput = $('setting-toggle-key');
  const interactKeyInput = $('setting-interact-key');
  const pausedInput = $('setting-paused');
  const swallowKeyInput = $('setting-swallow-key');
  const gameExeInput = $('setting-game-exe');
  const macAppsGroup = $('setting-mac-apps-group');
  const macAppsInput = $('setting-mac-apps');
  const statusEl = $('settings-status');
  const saveBtn = $('settings-save');

  let savedOpacity = 1;
  let defaultConfig = null;
  let dirtyOpacity = false;
  let selectedInteract = true;

  function updateModeUI(interact) {
    selectedInteract = Boolean(interact);
    for (const btn of modeButtons) {
      const active = (btn.dataset.mode === 'interact') === selectedInteract;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-pressed', String(active));
    }
  }

  function setStatus(message, isError = false) {
    if (!message) {
      statusEl.hidden = true;
      statusEl.textContent = '';
      statusEl.classList.remove('is-error');
      return;
    }
    statusEl.textContent = message;
    statusEl.classList.toggle('is-error', isError);
    statusEl.hidden = false;
  }

  function updateOpacityUI(percent, preview = false) {
    const clamped = Math.min(100, Math.max(10, Math.round(percent)));
    opacityInput.value = String(clamped);
    opacityValue.textContent = `${clamped}%`;
    for (const btn of modeButtons) {
    btn.addEventListener('click', () => {
      updateModeUI(btn.dataset.mode === 'interact');
    });
  }

  for (const btn of presetButtons) {
      btn.classList.toggle('is-active', Number(btn.dataset.opacity) === clamped);
    }
    if (preview) {
      dirtyOpacity = true;
      invoke('preview_opacity', { opacity: clamped / 100 }).catch(() => {});
    }
  }

  function fillForm(cfg, preview = false) {
    updateOpacityUI((cfg.opacity ?? 1) * 100, preview);
    toggleKeyInput.value = cfg.toggleKey ?? 'M';
    interactKeyInput.value = cfg.interactKey ?? 'F9';
    swallowKeyInput.checked = Boolean(cfg.swallowToggleKey);
    gameExeInput.value = (cfg.gameExe ?? []).join('\n');
    macAppsInput.value = (cfg.macGameApps ?? []).join('\n');
  }

  async function openSettings() {
    setStatus('');
    await invoke('set_settings_open', { open: true }).catch(() => {});
    try {
      const payload = await invoke('get_settings');
      savedOpacity = payload.config.opacity ?? 1;
      defaultConfig = payload.defaults;
      dirtyOpacity = false;

      const showDevMacApps = Boolean(payload.isDev) && payload.platform === 'macos';
      macAppsGroup.hidden = !showDevMacApps;

      fillForm(payload.config, false);
      updateModeUI(payload.interact ?? true);
      pausedInput.checked = Boolean(payload.paused);
      modal.hidden = false;
      toggleBtn.setAttribute('aria-expanded', 'true');
    } catch (error) {
      setStatus(`读取设置失败：${error}`, true);
      modal.hidden = false;
    }
  }

  function closeSettings(restoreOpacity = true) {
    if (modal.hidden) return;
    if (restoreOpacity && dirtyOpacity) {
      invoke('preview_opacity', { opacity: savedOpacity }).catch(() => {});
    }
    invoke('set_settings_open', { open: false }).catch(() => {});
    dirtyOpacity = false;
    modal.hidden = true;
    toggleBtn.setAttribute('aria-expanded', 'false');
    setStatus('');
  }

  toggleBtn.addEventListener('click', () => {
    if (modal.hidden) openSettings();
    else closeSettings(true);
  });

  $('settings-close').addEventListener('click', () => closeSettings(true));
  $('settings-cancel').addEventListener('click', () => closeSettings(true));
  modal.addEventListener('click', (event) => {
    if (event.target === modal) closeSettings(true);
  });

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !modal.hidden) {
      event.preventDefault();
      closeSettings(true);
    }
  });

  opacityInput.addEventListener('input', () => {
    updateOpacityUI(Number(opacityInput.value), true);
  });

  for (const btn of modeButtons) {
    btn.addEventListener('click', () => {
      updateModeUI(btn.dataset.mode === 'interact');
    });
  }

  for (const btn of presetButtons) {
    btn.addEventListener('click', () => {
      updateOpacityUI(Number(btn.dataset.opacity), true);
    });
  }

  for (const input of [toggleKeyInput, interactKeyInput]) {
    input.addEventListener('keydown', (event) => {
      if (['Tab', 'Backspace', 'Delete', 'Escape', 'Enter', 'ArrowLeft', 'ArrowRight'].includes(event.key)) {
        return;
      }
      const captured = captureKeyName(event);
      if (captured) {
        event.preventDefault();
        input.value = captured;
        setStatus('');
      }
    });
  }

  $('settings-reset').addEventListener('click', () => {
    if (!defaultConfig) return;
    fillForm(defaultConfig, true);
    updateModeUI(true);
    pausedInput.checked = false;
    setStatus('已填入默认设置，点击「保存」生效');
  });

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    setStatus('');
    saveBtn.disabled = true;

    const nextConfig = {
      toggleKey: toggleKeyInput.value.trim(),
      interactKey: interactKeyInput.value.trim(),
      swallowToggleKey: swallowKeyInput.checked,
      opacity: Number(opacityInput.value) / 100,
      gameExe: linesToList(gameExeInput.value),
      macGameApps: linesToList(macAppsInput.value),
    };

    try {
      const saved = await invoke('save_settings', {
        config: nextConfig,
        interact: selectedInteract,
        paused: pausedInput.checked,
      });
      savedOpacity = saved.opacity ?? nextConfig.opacity;
      dirtyOpacity = false;
      closeSettings(false);
    } catch (error) {
      setStatus(String(error), true);
    } finally {
      saveBtn.disabled = false;
    }
  });

  window.__snOpenSettings = openSettings;
}
