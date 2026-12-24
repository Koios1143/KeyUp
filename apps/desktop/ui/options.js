const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const boxes = [...document.querySelectorAll('input[data-key]')];
let shown = '';

function fail(text) { $('error').textContent = text; $('error').hidden = false; }
async function load() {
  const s = await call('desktop_state');
  for (const b of boxes) b.checked = s[b.dataset.key];
  const key = JSON.stringify([s.displays, s.stage_display]);
  if (key !== shown) {
    shown = key;
    const option = (value, label) => Object.assign(document.createElement('option'), { value, textContent: label });
    $('display').replaceChildren(option('auto', t('自動選擇')), ...s.displays.map((d, i) => option(d.id, t('螢幕 {n}（{w}×{h}）', { n: i + 1, w: d.width, h: d.height }))));
    $('display').value = s.stage_display ?? 'auto';
  }
  $('display-row').hidden = s.displays.length < 2;
  $('data').textContent = s.data_dir;
  // 位置由命令列、環境變數或免安裝版決定時不能在這裡改。
  $('move').hidden = s.data_dir_fixed;
}
async function set(patch) {
  $('error').hidden = true;
  try { await call('desktop_set', { patch }); } catch { fail(t('無法儲存。')); }
  // 開機啟動可能被系統擋下，所以重新讀取實際狀態。
  await load();
}
for (const b of boxes) b.onchange = () => set({ [b.dataset.key]: b.checked });
$('display').onchange = () => set({ stage_display: $('display').value });
$('open').onclick = () => call('open_folder', { which: 'data' });
$('logs').onclick = () => call('open_folder', { which: 'logs' });
$('move').onclick = () => call('choose_data_dir').catch(() => fail(t('無法寫入這個資料夾，請選擇其他位置。')));
addEventListener('focus', () => load().catch(console.warn));
load().catch(() => fail(t('無法讀取目前的選項。')));
