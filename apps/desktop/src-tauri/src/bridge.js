// 注入到介面頁面。提供 window.karaDesktop，並把桌面才有的行為接到既有的網頁介面。
// 說明見 apps/desktop/README.md。%LABEL% 與 %SEPARATE% 由 Rust 填入。
(() => {
  if (window.top !== window || !['127.0.0.1', 'localhost'].includes(location.hostname) || window.karaDesktop) return;
  const label = '%LABEL%';
  const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
  const quiet = (p) => { p.catch((e) => console.warn('[desktop]', e)); };
  let separate = %SEPARATE%;

  const push = history.pushState.bind(history), replace = history.replaceState.bind(history);
  const report = () => quiet(call('route_changed', { path: location.pathname }));
  // 接了第二個螢幕時，「開啟舞台」改為開在另一個視窗，主視窗留著點歌。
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
    try { token = localStorage.getItem('kara_token'); } catch { /* 沒有儲存空間 */ }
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
  // 在匯入頁以外的地方放下檔案時，先切到匯入頁再把檔案交給它，和在那一頁放下的結果相同。
  const hasFiles = (e) => e.isTrusted && !e.defaultPrevented && !!e.dataTransfer?.types.includes('Files');
  // 還沒登入時匯入頁不收檔案，所以留著，登入後打開匯入頁就會收到。
  let waiting = [], timer = 0;
  function deliver(files) {
    if (!files.length) return;
    waiting.push(...files);
    if (location.pathname !== '/import') go('/import');
    if (!timer) timer = setInterval(offer, 150);
  }
  function offer() {
    // 匯入頁載入完成後會接受 dragover。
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
  // 在檔案總管點兩下 .kara：桌面程式把檔案的唯讀代號傳進來。
  window.chrome?.webview?.addEventListener('message', async (e) => {
    if (!e.data?.karaFiles || !e.additionalObjects) return;
    try { deliver(await Promise.all([...e.additionalObjects].map((h) => h.getFile()))); } catch (x) { console.warn('[desktop]', x); }
  });
  // Linux 沒有上面的功能：網頁要求選檔，由桌面程式回答。
  function choose() {
    const i = document.createElement('input');
    i.type = 'file'; i.multiple = true;
    i.onchange = () => deliver([...i.files]);
    i.click();
  }
  Object.defineProperty(window, '__karaHost', { value: Object.freeze({ files: importFiles, choose, go, separate: (on) => { separate = on; } }) });

  // 系統匣與對話框跟著主視窗的語言。
  if (label === 'main') addEventListener('DOMContentLoaded', () => {
    let last = window.__lang;
    new MutationObserver(() => { const l = document.documentElement.lang; if (l !== last) { last = l; quiet(call('desktop_set', { patch: { language: l } })); } }).observe(document.documentElement, { attributes: true, attributeFilter: ['lang'] });
  });

  // Linux 的影片解碼器是另外安裝的套件，缺少時舞台只有黑色背景。
  if (label === 'main' && navigator.userAgent.includes('Linux') && !document.createElement('video').canPlayType('video/mp4; codecs="avc1.640028"')) quiet(call('no_decoder'));

  // 網頁全螢幕只會填滿視窗，讓視窗本身跟著切換。
  document.addEventListener('fullscreenchange', () => quiet(call('set_fullscreen', { on: !!document.fullscreenElement })));
  addEventListener('keydown', (e) => { if (e.key === 'F11' && !e.repeat) { e.preventDefault(); quiet(call('toggle_fullscreen')); } }, true);
  // Ctrl+, 在多數程式裡是設定。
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
