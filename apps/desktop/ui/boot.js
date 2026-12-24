const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
const $ = (id) => document.getElementById(id);

function show(s) {
  const bad = s.state === 'failed' || s.state === 'data_missing';
  $('problem').hidden = !bad;
  $('starting').hidden = bad;
  if (!bad) return;
  const missing = s.state === 'data_missing';
  $('title').textContent = missing ? '找不到資料夾' : '無法啟動';
  $('body').textContent = missing ? `歌曲和設定放在 ${s.path}，目前無法開啟。如果在外接硬碟上，請接上後重試。` : '伺服器沒有啟動。請重試；如果仍然失敗，請查看記錄檔。';
  $('folder').hidden = !missing;
  $('more').hidden = missing;
  $('detail').textContent = s.detail ?? '';
}
async function poll() {
  try { show(await call('boot_state')); } catch (e) { console.warn(e); }
  setTimeout(poll, 500);
}
$('retry').onclick = () => { show({ state: 'starting' }); call('retry_start').catch(console.warn); };
$('folder').onclick = () => call('choose_data_dir').catch(() => { $('body').textContent = '無法寫入這個資料夾，請選擇其他位置。'; });
$('logs').onclick = () => call('open_folder', { which: 'logs' });
poll();
