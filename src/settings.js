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
  const gameDirInput = $('setting-game-dir');
  const bridgeScanBtn = $('bridge-scan');
  const bridgeStatusText = $('bridge-status-text');
  const bridgeUe4ssLink = $('bridge-ue4ss-link');
  const bridgeFileHint = $('bridge-file-hint');
  const bridgeInstallBtn = $('bridge-install');
  const bridgeRemoveBtn = $('bridge-remove');
  const macAppsGroup = $('setting-mac-apps-group');
  const macAppsInput = $('setting-mac-apps');
  const statusEl = $('settings-status');
  const saveBtn = $('settings-save');

  let savedOpacity = 1;
  let defaultConfig = null;
  let dirtyOpacity = false;
  let selectedInteract = true;
  let isDevEnv = false;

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

  function renderBridgeStatus(status) {
    if (!status) return;
    if (!gameDirInput.value.trim() && status.detectedGameDir) {
      gameDirInput.value = status.detectedGameDir;
    }

    bridgeUe4ssLink.href = status.ue4ssUrl || 'https://github.com/UE4SS-RE/RE-UE4SS/releases';
    bridgeFileHint.hidden = !isDevEnv || !status.positionFile;
    if (isDevEnv && status.positionFile) {
      bridgeFileHint.textContent = `坐标文件：${status.positionFile}`;
    }

    if (!status.binariesDir) {
      bridgeStatusText.textContent = '未找到游戏 Binaries\\Win64 目录，请确认已安装游戏或手动填写路径。';
      bridgeUe4ssLink.hidden = true;
      bridgeInstallBtn.textContent = '写入联动脚本';
      bridgeInstallBtn.disabled = false;
      bridgeRemoveBtn.hidden = true;
      return;
    }

    if (!status.ue4ssInstalled) {
      bridgeStatusText.textContent = `已找到游戏目录，但未检测到 UE4SS。请先将 UE4SS 解压到 ${status.binariesDir} 后再写入脚本。`;
      bridgeUe4ssLink.hidden = false;
      bridgeInstallBtn.textContent = '写入联动脚本';
      bridgeInstallBtn.disabled = true;
      bridgeRemoveBtn.hidden = true;
      return;
    }

    bridgeUe4ssLink.hidden = true;
    bridgeInstallBtn.disabled = false;
    if (!status.modInstalled) {
      bridgeStatusText.textContent = '已检测到 UE4SS，尚未写入联动脚本。点击下方按钮写入，启动游戏后生效。';
      bridgeInstallBtn.textContent = '写入联动脚本';
      bridgeRemoveBtn.hidden = true;
    } else if (!status.modUpToDate) {
      bridgeStatusText.textContent = '已检测到旧版联动脚本，建议点击更新（重启游戏后生效）。';
      bridgeInstallBtn.textContent = '更新联动脚本';
      bridgeRemoveBtn.hidden = false;
    } else {
      bridgeStatusText.textContent = 'UE4SS 与联动脚本已就绪（若游戏正在运行，重启游戏后生效）。';
      bridgeInstallBtn.textContent = '重新写入脚本';
      bridgeRemoveBtn.hidden = false;
    }
  }

  async function refreshBridgeStatus(customDir) {
    try {
      const dir = customDir !== undefined ? customDir : gameDirInput.value.trim();
      const status = await invoke('get_bridge_status', { gameDir: dir });
      renderBridgeStatus(status);
    } catch (error) {
      bridgeStatusText.textContent = `检测状态失败：${error}`;
    }
  }

  function fillForm(cfg, preview = false) {
    updateOpacityUI((cfg.opacity ?? 1) * 100, preview);
    toggleKeyInput.value = cfg.toggleKey ?? 'M';
    interactKeyInput.value = cfg.interactKey ?? 'F9';
    swallowKeyInput.checked = Boolean(cfg.swallowToggleKey);
    gameExeInput.value = (cfg.gameExe ?? []).join('\n');
    playerTrackingInput.checked = Boolean(cfg.playerTracking);
    gameDirInput.value = cfg.gameDir ?? '';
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
      isDevEnv = Boolean(payload.isDev);

      const showDevMacApps = isDevEnv && payload.platform === 'macos';
      macAppsGroup.hidden = !showDevMacApps;

      fillForm(payload.config, false);
      updateModeUI(payload.interact ?? true);
      pausedInput.checked = Boolean(payload.paused);
      modal.hidden = false;
      toggleBtn.setAttribute('aria-expanded', 'true');
      refreshBridgeStatus();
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

  bridgeScanBtn.addEventListener('click', async () => {
    setStatus('');
    bridgeScanBtn.disabled = true;
    try {
      const detected = await invoke('detect_game_dir');
      if (detected) {
        gameDirInput.value = detected;
        setStatus('已自动检测到游戏目录。');
      } else {
        setStatus('未从 Steam 注册表检测到《深海迷航 2》，请手动填写路径。', true);
      }
      await refreshBridgeStatus();
    } catch (error) {
      setStatus(String(error), true);
    } finally {
      bridgeScanBtn.disabled = false;
    }
  });

  gameDirInput.addEventListener('change', () => {
    refreshBridgeStatus();
  });

  bridgeInstallBtn.addEventListener('click', async () => {
    setStatus('');
    bridgeInstallBtn.disabled = true;
    try {
      const status = await invoke('install_position_bridge', { gameDir: gameDirInput.value.trim() });
      renderBridgeStatus(status);
      playerTrackingInput.checked = true;
      setStatus('联动脚本已写入。点击「保存」启用定位；若游戏已在运行，重启游戏后生效。');
    } catch (error) {
      setStatus(String(error), true);
      await refreshBridgeStatus();
    } finally {
      bridgeInstallBtn.disabled = false;
    }
  });

  bridgeRemoveBtn.addEventListener('click', async () => {
    setStatus('');
    bridgeRemoveBtn.disabled = true;
    try {
      const status = await invoke('remove_position_bridge', { gameDir: gameDirInput.value.trim() });
      renderBridgeStatus(status);
      setStatus('已从游戏目录移除联动脚本。');
    } catch (error) {
      setStatus(String(error), true);
    } finally {
      bridgeRemoveBtn.disabled = false;
    }
  });

  $('settings-reset').addEventListener('click', () => {
    if (!defaultConfig) return;
    fillForm(defaultConfig, true);
    updateModeUI(true);
    pausedInput.checked = false;
    refreshBridgeStatus('');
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
      playerTracking: playerTrackingInput.checked,
      gameDir: gameDirInput.value.trim(),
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
      saveBtn.disabled = false;
    }
  });

  window.__snOpenSettings = openSettings;
}
