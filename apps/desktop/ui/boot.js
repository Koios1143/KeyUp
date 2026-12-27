const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
const $ = (id) => document.getElementById(id);

function show(s) {
  const bad = s.state === "failed" || s.state === "data_missing";
  $("problem").hidden = !bad;
  $("starting").hidden = bad;
  if (!bad) return;
  const missing = s.state === "data_missing";
  $("title").textContent = missing
    ? t("Folder not found")
    : t("Couldn’t start");
  $("body").textContent = missing
    ? t(
        "Songs and settings are stored in {path}, which can’t be opened right now. If it’s on an external drive, connect the drive and retry.",
        { path: s.path },
      )
    : t(
        "The server didn’t start. Retry, and check the logs if it still fails.",
      );
  $("folder").hidden = !missing;
  $("more").hidden = missing;
  $("detail").textContent = s.detail ?? "";
}
async function poll() {
  try {
    show(await call("boot_state"));
  } catch (e) {
    console.warn(e);
  }
  setTimeout(poll, 500);
}
$("retry").onclick = () => {
  show({ state: "starting" });
  call("retry_start").catch(console.warn);
};
$("folder").onclick = () =>
  call("choose_data_dir").catch(() => {
    $("body").textContent = t(
      "Can’t write to this folder. Choose another location.",
    );
  });
$("logs").onclick = () => call("open_folder", { which: "logs" });
poll();
