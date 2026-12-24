const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const HINT = {
  blocked: t('Windows 防火牆封鎖了這個程式，手機連不上。請在防火牆設定中允許它使用私人網路。'),
  undecided: t('手機要和這台電腦在同一個 Wi-Fi。如果 Windows 詢問是否允許連線，請選「允許」。'),
};
let last = '';
async function load() {
  try {
    const i = await call('join_info');
    const key = JSON.stringify(i);
    if (key !== last) {
      last = key;
      $('on').hidden = !i.lan; $('off').hidden = i.lan;
      if (i.lan) {
        $('qr').src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(i.qr)}`;
        $('url').textContent = i.url.replace(/^https?:\/\//, ''); $('code').textContent = i.code;
        $('hint').textContent = HINT[i.firewall] ?? t('手機要和這台電腦在同一個 Wi-Fi。連不上時，請確認路由器沒有開啟裝置隔離。');
        $('firewall').hidden = i.firewall !== 'blocked';
      }
    }
  } catch {
    last = ''; $('on').hidden = true; $('off').hidden = false;
    $('off-title').textContent = t('無法取得加入網址'); $('off-body').textContent = t('伺服器沒有回應，正在重試。'); $('settings').hidden = true;
  }
  setTimeout(load, 3000);
}
$('settings').onclick = () => call('open_settings');
$('firewall').onclick = () => call('open_firewall_settings');
load();
