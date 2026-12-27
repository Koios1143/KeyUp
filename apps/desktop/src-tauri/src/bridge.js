// Injected into the UI pages. Provides window.karaDesktop and hooks desktop-only behavior into the
// existing web UI. See apps/desktop/README.md. %LABEL% and %SEPARATE% are filled in by Rust.
(() => {
  if (window.top !== window || !['127.0.0.1', 'localhost'].includes(location.hostname) || window.karaDesktop) return;
  const label = '%LABEL%';
  const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
  const quiet = (p) => { p.catch((e) => console.warn('[desktop]', e)); };
  let separate = %SEPARATE%;

  const push = history.pushState.bind(history), replace = history.replaceState.bind(history);
  const report = () => quiet(call('route_changed', { path: location.pathname }));
  // With a second screen attached, "Open stage" opens a separate window and the main window stays
  // for requesting songs.
  const redirect = (url) => {
    if (label !== 'main' || !separate || url == null || new URL(url, location.href).pathname !== '/stage' || location.pathname === '/stage') return false;
    quiet(call('open_stage'));
    return true;
  };
  history.pushState = (data, unused, url) => { if (redirect(url)) return; push(data, unused, url); report(); };
  history.replaceState = (data, unused, url) => { replace(data, unused, url); report(); };
  addEventListener('popstate', report);
  report();

  const go = (path) => { history.pushState(null, '', path); dispatchEvent(new PopStateEvent('popstate')); };

  async function importFiles(paths) {
    let token = null;
    try { token = localStorage.getItem('kara_token'); } catch { /* no storage */ }
    const headers = { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) };
    const failed = []; let code = '', done = 0;
    for (const path of paths) {
      try {
        const r = await fetch('/api/v1/imports', { method: 'POST', credentials: 'same-origin', headers, body: JSON.stringify({ source: { type: 'file', path } }) });
        if (r.ok) { done++; continue; }
        code = (await r.json().catch(() => null))?.code ?? 'internal';
      } catch { code = 'offline'; }
      failed.push(path);
    }
    if (done) go('/import');
    if (failed.length) quiet(call('import_failed', { code, paths: failed }));
    return { done, failed, code };
  }
  // Files dropped outside the import page: switch to the import page and hand them over, with the
  // same result as dropping them there.
  const hasFiles = (e) => e.isTrusted && !e.defaultPrevented && !!e.dataTransfer?.types.includes('Files');
  // The import page does not accept files before sign-in, so keep them; they arrive when the import
  // page is opened after signing in.
  let waiting = [], timer = 0;
  function deliver(files) {
    if (!files.length) return;
    waiting.push(...files);
    if (location.pathname !== '/import') go('/import');
    if (!timer) timer = setInterval(offer, 150);
  }
  function offer() {
    // The import page accepts dragover once it has loaded.
    if (location.pathname !== '/import' || dispatchEvent(new DragEvent('dragover', { cancelable: true }))) return;
    clearInterval(timer); timer = 0;
    const dt = new DataTransfer();
    for (const f of waiting.splice(0)) dt.items.add(f);
    dispatchEvent(new DragEvent('drop', { cancelable: true, dataTransfer: dt }));
  }
  addEventListener('dragover', (e) => { if (hasFiles(e)) e.preventDefault(); });
  addEventListener('drop', (e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    if (location.pathname === '/import') return;
    deliver([...e.dataTransfer.files]);
  });
  // Double-clicking a .kara file in Explorer: the desktop app passes a read-only handle to the
  // file.
  window.chrome?.webview?.addEventListener('message', async (e) => {
    if (!e.data?.karaFiles || !e.additionalObjects) return;
    try { deliver(await Promise.all([...e.additionalObjects].map((h) => h.getFile()))); } catch (x) { console.warn('[desktop]', x); }
  });
  // Linux does not have the feature above: the page asks to choose a file and the desktop app
  // answers.
  function choose() {
    const i = document.createElement('input');
    i.type = 'file'; i.multiple = true;
    i.onchange = () => deliver([...i.files]);
    i.click();
  }
  Object.defineProperty(window, '__karaHost', { value: Object.freeze({ files: importFiles, choose, go, separate: (on) => { separate = on; } }) });

  // The tray and the dialogs follow the language of the main window.
  if (label === 'main') addEventListener('DOMContentLoaded', () => {
    let last = window.__lang;
    new MutationObserver(() => { const l = document.documentElement.lang; if (l !== last) { last = l; quiet(call('desktop_set', { patch: { language: l } })); } }).observe(document.documentElement, { attributes: true, attributeFilter: ['lang'] });
  });

  // Video decoders on Linux are separately installed packages; without them the stage only has a
  // black background.
  if (label === 'main' && navigator.userAgent.includes('Linux') && !document.createElement('video').canPlayType('video/mp4; codecs="avc1.640028"')) quiet(call('no_decoder'));

  // Fullscreen in a web page only fills the window, so switch the window itself along with it.
  document.addEventListener('fullscreenchange', () => quiet(call('set_fullscreen', { on: !!document.fullscreenElement })));
  addEventListener('keydown', (e) => { if (e.key === 'F11' && !e.repeat) { e.preventDefault(); quiet(call('toggle_fullscreen')); } }, true);
  // Ctrl+, means settings in most programs.
  addEventListener('keydown', (e) => { if (e.key === ',' && (e.ctrlKey || e.metaKey) && !e.repeat) { e.preventDefault(); quiet(call('show_options')); } });

  Object.defineProperty(window, 'karaDesktop', { enumerable: true, value: Object.freeze({
    window: label,
    state: () => call('desktop_state'),
    set: (patch) => call('desktop_set', { patch }),
    openStage: () => call('open_stage'),
    closeStage: () => call('close_stage'),
    setFullscreen: (on) => call('set_fullscreen', { on }),
    showJoin: () => call('show_join'),
    showOptions: () => call('show_options'),
    pickFolder: (start) => call('pick_folder', { start: start ?? null }),
    pickFiles: () => call('pick_files'),
    importFiles,
    openFolder: (which) => call('open_folder', { which }),
    changeDataFolder: () => call('choose_data_dir'),
    firewallSettings: () => call('open_firewall_settings'),
    restart: () => call('restart_app'),
    update: Object.freeze({ state: () => call('update_state'), check: () => call('update_check'), install: () => call('update_install'), page: () => call('update_page') }),
  }) });
})();
