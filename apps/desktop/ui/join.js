const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const HINT = {
  blocked: t(
    "Windows Firewall is blocking this app, so phones can’t connect. Allow it on private networks in the firewall settings.",
  ),
  undecided: t(
    "The phone must be on the same Wi-Fi as this computer. If Windows asks about network access, choose Allow.",
  ),
};
// Reading the rules needs administrator rights, so the commands are only attached when one of these
// two firewalls is on.
const OPEN = {
  ufw: (p) => p.map((x) => `sudo ufw allow ${x}/tcp`),
  firewalld: (p) =>
    p
      .map((x) => `sudo firewall-cmd --permanent --add-port=${x}/tcp`)
      .concat("sudo firewall-cmd --reload"),
};
const port = (u) => {
  const x = new URL(u);
  return x.port || (x.protocol === "https:" ? "443" : "80");
};
let last = "";
async function load() {
  try {
    const i = await call("join_info");
    const key = JSON.stringify(i);
    if (key !== last) {
      last = key;
      $("on").hidden = !i.lan;
      $("off").hidden = i.lan;
      if (i.lan) {
        $("qr").src =
          `data:image/svg+xml;charset=utf-8,${encodeURIComponent(i.qr)}`;
        $("url").textContent = i.url.replace(/^https?:\/\//, "");
        $("code").textContent = i.code;
        $("hint").textContent =
          HINT[i.firewall] ??
          t(
            "The phone must be on the same Wi-Fi as this computer. If it can’t connect, check that the router isn’t isolating devices.",
          );
        const open = OPEN[i.firewall]?.(
          [i.url, i.secure_url].filter(Boolean).map(port),
        );
        if (open)
          $("hint").textContent = t(
            "The phone must be on the same Wi-Fi as this computer. A firewall is on. If the phone can’t connect, run this in a terminal:",
          );
        $("open").hidden = !open;
        $("open").textContent = open?.join("\n") ?? "";
        $("firewall").hidden = i.firewall !== "blocked";
      }
    }
  } catch {
    last = "";
    $("on").hidden = true;
    $("off").hidden = false;
    $("off-title").textContent = t("Couldn’t get the join address");
    $("off-body").textContent = t("The server isn’t responding. Retrying.");
    $("settings").hidden = true;
  }
  setTimeout(load, 3000);
}
$("settings").onclick = () => call("open_settings");
$("firewall").onclick = () => call("open_firewall_settings");
load();
