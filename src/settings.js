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
  const playerTrackingInput = $('setting-player-tracking');
  const bridgeControls = $('bridge-controls');
  const bridgeFeedback = $('bridge-feedback');
  const bridgeScanBtn = $('bridge-scan');
  const bridgeStatusText = $('bridge-status-text');
  const bridgeUe4ssLink = $('bridge-ue4ss-link');
  const bridgeInstallBtn = $('bridge-install');
  const bridgeInstallUe4ssBtn = $('bridge-install-ue4ss');
  const macAppsGroup = $('setting-mac-apps-group');
  const macAppsInput = $('setting-mac-apps');
  const statusEl = $('settings-status');
  const resetBtn = $('settings-reset');
  const saveBtn = $('settings-save');

  let savedOpacity = 1;
  let defaultConfig = null;
  let dirtyOpacity = false;
  let selectedInteract = true;
  let gameDir = '';
  let bridgeStatus = null;
  let platform = '';
  let busy = false;
  let settingsSession = 0;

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

  function setBridgeFeedback(message = '', isError = false, needsUe4ss = false) {
    bridgeStatusText.textContent = message;
    bridgeFeedback.classList.toggle('is-error', isError);
    bridgeFeedback.hidden = !message;
    bridgeUe4ssLink.hidden = !needsUe4ss;
  }

  function trackingReadyToSave() {
    return platform !== 'windows' || !playerTrackingInput.checked || Boolean(bridgeStatus?.modUpToDate);
  }

  function updateBridgeActions() {
    const tracking = playerTrackingInput.checked;
    bridgeScanBtn.disabled = busy || !tracking;
    bridgeInstallUe4ssBtn.disabled = busy || !tracking || !bridgeStatus?.binariesDir;
    bridgeInstallBtn.disabled = busy || !tracking || !bridgeStatus?.binariesDir || !bridgeStatus.ue4ssInstalled;
    saveBtn.disabled = busy || !trackingReadyToSave();
  }

  function setBusy(value) {
    busy = value;
    playerTrackingInput.disabled = value;
    resetBtn.disabled = value;
    updateBridgeActions();
  }

  function updateTrackingUI() {
    bridgeControls.hidden = !playerTrackingInput.checked;
    bridgeStatus = null;
    setBridgeFeedback();
    updateBridgeActions();
  }

  async function scanBridgeStatus() {
    // The status command also scans Steam and the last observed game executable.
    let status = await invoke('get_bridge_status', { gameDir });
    if (!status.binariesDir && status.detectedGameDir && status.detectedGameDir !== gameDir) {
      status = await invoke('get_bridge_status', { gameDir: status.detectedGameDir });
    }
    return status;
  }

  async function prepareBridge(action) {
    if (busy || !playerTrackingInput.checked) return;
    const session = settingsSession;
    setBusy(true);
    bridgeStatus = null;
    setBridgeFeedback('正在扫描游戏安装目录…');
    try {
      const status = await scanBridgeStatus();
      if (session !== settingsSession) return;
      bridgeStatus = status;
      if (!status.binariesDir) {
        setBridgeFeedback('未找到游戏，请启动游戏后重新扫描。', true);
        return;
      }

      gameDir = status.gameDir || status.detectedGameDir || gameDir;
      if (action === 'install-ue4ss') {
        setBridgeFeedback('请选择 UE4SS_v4.0.0.zip，选择后将自动解压安装…');
        const installed = await invoke('install_ue4ss_archive', { gameDir });
        if (session !== settingsSession) return;
        if (!installed) {
          setBridgeFeedback('已取消 UE4SS 安装。', false, !status.ue4ssInstalled);
          return;
        }
        gameDir = installed.gameDir || gameDir;
        bridgeStatus = installed;
        setBridgeFeedback('UE4SS 安装完成，已关闭 GUI 调试窗口并写入定位脚本。请保存设置，若游戏已运行请重启。');
        return;
      }
      if (!status.ue4ssInstalled) {
        setBridgeFeedback('已找到游戏。请先「自动解压安装 UE4SS」，安装成功后会自动写入定位脚本。', false, true);
        return;
      }

      if (action === 'scan') {
        setBridgeFeedback(status.modUpToDate
          ? 'UE4SS 和定位脚本均已就绪，可以保存设置。'
          : 'UE4SS 已安装，请点击「写入定位脚本」后保存设置。');
        return;
      }

      setBridgeFeedback('正在写入定位脚本…');
      const installed = await invoke('install_position_bridge', { gameDir });
      if (session !== settingsSession) return;
      gameDir = installed.gameDir || gameDir;
      bridgeStatus = installed;
      setBridgeFeedback('定位脚本已写入，可以保存设置，若游戏已运行请重启。');
    } catch (error) {
      if (session !== settingsSession) return;
      // The archive may have installed successfully before the script write failed.
      bridgeStatus = await scanBridgeStatus().catch(() => null);
      if (session === settingsSession) setBridgeFeedback(String(error), true, Boolean(bridgeStatus?.binariesDir && !bridgeStatus.ue4ssInstalled));
    } finally {
      setBusy(false);
    }
  }

  function fillForm(cfg, preview = false) {
    updateOpacityUI((cfg.opacity ?? 1) * 100, preview);
    toggleKeyInput.value = cfg.toggleKey ?? 'M';
    interactKeyInput.value = cfg.interactKey ?? 'F9';
    swallowKeyInput.checked = Boolean(cfg.swallowToggleKey);
    gameExeInput.value = (cfg.gameExe ?? []).join('\n');
    playerTrackingInput.checked = Boolean(cfg.playerTracking);
    gameDir = cfg.gameDir ?? '';
    updateTrackingUI();
    macAppsInput.value = (cfg.macGameApps ?? []).join('\n');
  }

  async function openSettings() {
    if (!modal.hidden || busy) return;
    window.dispatchEvent(new Event('sn:settings-opening'));
    setStatus('');
    await invoke('set_settings_open', { open: true }).catch(() => {});
    try {
      const payload = await invoke('get_settings');
      platform = payload.platform;
      savedOpacity = payload.config.opacity ?? 1;
      defaultConfig = payload.defaults;
      dirtyOpacity = false;

      const showDevMacApps = payload.isDev && payload.platform === 'macos';
      macAppsGroup.hidden = !showDevMacApps;

      fillForm(payload.config, false);
      updateModeUI(payload.interact ?? true);
      pausedInput.checked = Boolean(payload.paused);
      modal.hidden = false;
      toggleBtn.setAttribute('aria-expanded', 'true');
      if (playerTrackingInput.checked) prepareBridge('scan');
    } catch (error) {
      setStatus(`读取设置失败：${error}`, true);
      modal.hidden = false;
    }
  }

  function closeSettings(restoreOpacity = true) {
    if (modal.hidden || (restoreOpacity && busy)) return;
    settingsSession++;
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

  playerTrackingInput.addEventListener('change', () => {
    updateTrackingUI();
    if (playerTrackingInput.checked) prepareBridge('install-script');
  });

  bridgeScanBtn.addEventListener('click', () => prepareBridge('scan'));
  bridgeInstallBtn.addEventListener('click', () => prepareBridge('install-script'));
  bridgeInstallUe4ssBtn.addEventListener('click', () => prepareBridge('install-ue4ss'));
  bridgeUe4ssLink.addEventListener('click', async (event) => {
    event.preventDefault();
    try {
      await invoke('plugin:opener|open_url', { url: bridgeUe4ssLink.href });
    } catch (error) {
      setStatus(`打开 UE4SS 下载页面失败：${error}`, true);
    }
  });

  resetBtn.addEventListener('click', () => {
    if (!defaultConfig) return;
    fillForm(defaultConfig, true);
    updateModeUI(true);
    pausedInput.checked = false;
    setStatus('已填入默认设置，点击「保存」生效');
  });

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (busy || !trackingReadyToSave()) return;
    setStatus('');
    setBusy(true);

    const nextConfig = {
      toggleKey: toggleKeyInput.value.trim(),
      interactKey: interactKeyInput.value.trim(),
      swallowToggleKey: swallowKeyInput.checked,
      opacity: Number(opacityInput.value) / 100,
      gameExe: linesToList(gameExeInput.value),
      macGameApps: linesToList(macAppsInput.value),
      playerTracking: playerTrackingInput.checked,
      gameDir,
    };

    try {
      const saved = await invoke('save_settings', {
        config: nextConfig,
        interact: selectedInteract,
        paused: pausedInput.checked,
      });
      savedOpacity = saved.opacity ?? nextConfig.opacity;
      dirtyOpacity = false;
      window.dispatchEvent(new CustomEvent('sn:tracking-changed', {
        detail: { enabled: Boolean(saved.playerTracking) },
      }));
      closeSettings(false);
    } catch (error) {
      setStatus(String(error), true);
    } finally {
      setBusy(false);
    }
  });

  window.__snOpenSettings = openSettings;
}
