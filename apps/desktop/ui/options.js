const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const boxes = [...document.querySelectorAll("input[data-key]")];
let shown = "";

function fail(text) {
  $("error").textContent = text;
  $("error").hidden = false;
}
async function load() {
  const s = await call("desktop_state");
  for (const b of boxes) b.checked = s[b.dataset.key];
  const key = JSON.stringify([s.displays, s.stage_display]);
  if (key !== shown) {
    shown = key;
    const option = (value, label) =>
      Object.assign(document.createElement("option"), {
        value,
        textContent: label,
      });
    $("display").replaceChildren(
      option("auto", t("Automatic")),
      ...s.displays.map((d, i) =>
        option(
          d.id,
          t("Display {n} ({w}×{h})", { n: i + 1, w: d.width, h: d.height }),
        ),
      ),
    );
    $("display").value = s.stage_display ?? "auto";
  }
  $("display-row").hidden = s.displays.length < 2;
  $("data").textContent = s.data_dir;
  // The location cannot be changed here when it is decided by the command line, an environment
  // variable or the portable edition.
  $("move").hidden = s.data_dir_fixed;
}
async function set(patch) {
  $("error").hidden = true;
  try {
    await call("desktop_set", { patch });
  } catch {
    fail(t("Couldn’t save."));
  }
  // The system may block launch at startup, so read the actual state again.
  await load();
}
for (const b of boxes) b.onchange = () => set({ [b.dataset.key]: b.checked });
$("display").onchange = () => set({ stage_display: $("display").value });
$("open").onclick = () => call("open_folder", { which: "data" });
$("logs").onclick = () => call("open_folder", { which: "logs" });
$("move").onclick = () =>
  call("choose_data_dir").catch(() =>
    fail(t("Can’t write to this folder. Choose another location.")),
  );
addEventListener("focus", () => load().catch(console.warn));
load().catch(() => fail(t("Couldn’t read the current options.")));
