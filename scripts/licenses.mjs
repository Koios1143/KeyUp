// 產生 web/public/licenses.txt：程式裡實際包含的第三方套件與授權全文。
// 用法：node scripts/licenses.mjs [--check | --update-python]
//   --check          只檢查，不寫檔
//   --update-python  workers/ml/uv.lock 改變後執行：向 PyPI 查詢授權，更新 python-licenses.json
// 出現清單以外的授權（例如 GPL、AGPL）時會失敗。
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..'), out = join(root, 'web/public/licenses.txt');
// 順序就是有多種授權可選時的優先順序。
const ALLOWED = ['MIT', 'MIT-0', 'Apache-2.0', 'Apache-2.0 WITH LLVM-exception', 'BSD-3-Clause', 'BSD-2-Clause', 'ISC', 'Zlib', '0BSD', 'BSL-1.0', 'Unicode-3.0', 'Unicode-DFS-2016', 'CC0-1.0', 'Unlicense', 'OFL-1.1', 'NCSA', 'bzip2-1.0.6', 'CDLA-Permissive-2.0', 'MPL-2.0'];
const rank = (id) => ALLOWED.indexOf(id);

/** SPDX 運算式 → 選用的授權（陣列）；沒有允許的選擇時回 null。 */
export function choose(expr) {
  const tokens = expr.replaceAll('/', ' OR ').match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const atom = () => {
    if (tokens[i] === '(') { i++; const r = or(); i++; return r; }
    let id = tokens[i++] ?? '';
    if (tokens[i] === 'WITH') { id += ` WITH ${tokens[i + 1]}`; i += 2; }
    return rank(id) < 0 ? null : [id];
  };
  const and = () => { let r = atom(); while (tokens[i] === 'AND') { i++; const x = atom(); r = r && x && [...new Set([...r, ...x])]; } return r; };
  const cost = (r) => Math.max(...r.map(rank)) + r.length * 100;
  const or = () => { let r = and(); while (tokens[i] === 'OR') { i++; const x = and(); if (x && (!r || cost(x) < cost(r))) r = x; } return r; };
  return or();
}

const MATCH = /^(licen[cs]e|copying|copyright|unlicense|notice|authors-licen)/i;
const HINT = { MIT: /mit/i, 'Apache-2.0': /apache/i, 'BSD-3-Clause': /bsd/i, 'BSD-2-Clause': /bsd/i, Zlib: /zlib/i, 'BSL-1.0': /boost|bsl/i, Unlicense: /unlicense/i, 'CC0-1.0': /cc0/i, 'MPL-2.0': /mpl/i, 'Unicode-3.0': /unicode/i };
/** 選用的授權檔，加上所有 NOTICE。 */
function texts(dir, chosen, extra) {
  const all = readdirSync(dir, { withFileTypes: true }).filter((e) => e.isFile() && MATCH.test(e.name) && !/\.(rs|js|ts|json|toml)$/.test(e.name)).map((e) => e.name);
  if (extra && existsSync(join(dir, extra)) && !all.includes(extra)) all.push(extra);
  const notices = all.filter((n) => /^notice/i.test(n)), files = all.filter((n) => !notices.includes(n));
  const named = files.filter((n) => chosen.some((id) => HINT[id.split(' ')[0]]?.test(n)));
  return [...(named.length ? named : files), ...notices].map((n) => readFileSync(join(dir, n), 'utf8').replace(/^\uFEFF/, '').replaceAll('\r\n', '\n').trimEnd());
}

const quiet = { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'inherit'] };
function crates(manifest, start, host) {
  const m = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--filter-platform', host, '--manifest-path', join(root, manifest), ...(process.argv.includes('--check') ? ['--locked'] : [])], quiet));
  const pkgs = new Map(m.packages.map((p) => [p.id, p])), nodes = new Map(m.resolve.nodes.map((n) => [n.id, n])), seen = new Set();
  const visit = (id) => { if (seen.has(id)) return; seen.add(id); for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) visit(d.pkg); };
  visit(m.packages.find((p) => p.name === start && !p.source).id);
  // proc-macro 只在編譯時執行，不在成品裡，但一起列出不會有壞處。
  return [...seen].map((id) => pkgs.get(id)).filter((p) => p.source).map((p) => ({ name: p.name, version: p.version, license: p.license ?? '', url: p.repository ?? `https://crates.io/crates/${p.name}`, dir: dirname(p.manifest_path), file: p.license_file, authors: p.authors }));
}
/** 網頁實際引用的套件與它們的相依。 */
function npm() {
  const web = join(root, 'web'), used = new Set(), found = new Map();
  const scan = (d) => { for (const e of readdirSync(d, { withFileTypes: true })) { const p = join(d, e.name); if (e.isDirectory()) scan(p); else if (/\.(ts|svelte|css|js)$/.test(e.name) && !/\.test\.ts$/.test(e.name)) for (const x of readFileSync(p, 'utf8').matchAll(/(?:from|import|import\()\s*['"]((?:@[a-z][\w-]*\/)?[a-z][\w.-]*)/g)) used.add(x[1]); } };
  scan(join(web, 'src'));
  const direct = JSON.parse(readFileSync(join(web, 'package.json'), 'utf8'));
  const visit = (name, from) => {
    let d = from; while (!existsSync(join(d, 'node_modules', name, 'package.json'))) { const up = dirname(d); if (up === d) return; d = up; }
    const dir = realpathSync(join(d, 'node_modules', name)), p = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')), key = `${p.name}@${p.version}`;
    if (found.has(key)) return;
    found.set(key, { name: p.name, version: p.version, license: typeof p.license === 'string' ? p.license : (p.license?.type ?? ''), url: (typeof p.repository === 'string' ? p.repository : p.repository?.url)?.replace(/^git\+/, '').replace(/\.git$/, '') ?? `https://www.npmjs.com/package/${p.name}`, dir, authors: [] });
    for (const n of Object.keys(p.dependencies ?? {})) visit(n, dir);
  };
  for (const n of new Set([...Object.keys(direct.dependencies ?? {}), ...[...used].filter((n) => n in (direct.devDependencies ?? {}))])) if (!/^(vite|vitest|playwright)/.test(n)) visit(n, web);
  return [...found.values()];
}

// Python 套件不在成品裡，由使用者的電腦在第一次使用模型時下載。這裡只列出授權，不套用允許清單。
const TABLE = join(root, 'scripts/python-licenses.json');
/** PyPI 沒有寫或寫得不完整的授權，依套件裡的授權檔補上。 */
const KNOWN = { tojyutping: { license: 'BSD-2-Clause', url: 'https://github.com/CanCLID/ToJyutping' }, 'unidic-lite': { license: 'MIT AND BSD-3-Clause' }, soundfile: { license: 'BSD-3-Clause，內含 LGPL 的 libsndfile' } };
/** 獨立執行的工具，使用時才下載。 */
const TOOLS = [
  ['yt-dlp', '執行檔 GPL-3.0-or-later（原始碼 Unlicense）', 'https://github.com/yt-dlp/yt-dlp'],
  ['FFmpeg', 'Windows、Linux：LGPL-2.1-or-later；macOS：GPL-2.0-or-later', 'https://ffmpeg.org'],
  ['Deno', 'MIT', 'https://github.com/denoland/deno'],
  ['cloudflared', 'Apache-2.0', 'https://github.com/cloudflare/cloudflared'],
  ['uv', 'Apache-2.0 OR MIT', 'https://github.com/astral-sh/uv'],
];
/** uv.lock 裡執行時需要的套件，不含開發工具。 */
function python() {
  const packs = readFileSync(join(root, 'workers/ml/uv.lock'), 'utf8').replaceAll('\r\n', '\n').split('\n[[package]]\n').slice(1).map((b) => {
    const main = b.split(/\n\[package\.(?!optional)/)[0];
    return { name: /^name = "(.+)"/m.exec(b)[1], version: /^version = "(.+)"/m.exec(b)?.[1] ?? '', deps: [...main.matchAll(/^ {4}\{ name = "([^"]+)"/gm)].map((m) => m[1]) };
  });
  const seen = new Set(), visit = (n) => { if (seen.has(n)) return; seen.add(n); for (const p of packs) if (p.name === n) p.deps.forEach(visit); };
  visit('kara-worker'); seen.delete('kara-worker');
  return packs.filter((p) => seen.has(p.name)).map(({ name, version }) => ({ name, version }));
}
async function updatePython() {
  const table = {};
  for (const p of python()) {
    const v = p.version.split('+')[0], r = await fetch(`https://pypi.org/pypi/${p.name}/${v}/json`);
    if (!r.ok) throw new Error(`${p.name} ${v}: PyPI ${r.status}`);
    const i = (await r.json()).info, kinds = (i.classifiers ?? []).filter((c) => c.startsWith('License ::')).map((c) => c.split(' :: ').at(-1)).filter((c) => c !== 'OSI Approved');
    // 有些套件把整份授權放在 license 欄位。
    const short = i.license && i.license.length < 80 && !i.license.includes('\n') ? i.license.trim() : '';
    const links = i.project_urls ?? {}, key = Object.keys(links).find((k) => /source|repo|github|home/i.test(k));
    table[`${p.name} ${p.version}`] = { license: i.license_expression || short || kinds.join(', ') || '未標示', url: key ? links[key] : `https://pypi.org/project/${p.name}/`, ...KNOWN[p.name] };
  }
  writeFileSync(TABLE, `${JSON.stringify(table, null, 1)}\n`);
  console.log(`${relative(root, TABLE)}：${Object.keys(table).length} 個套件`);
}
function downloads() {
  const table = JSON.parse(readFileSync(TABLE, 'utf8')), py = python(), missing = py.filter((p) => !table[`${p.name} ${p.version}`]);
  if (missing.length) { console.error(`python-licenses.json 與 uv.lock 不一致，請執行 node scripts/licenses.mjs --update-python：\n  ${missing.map((p) => `${p.name} ${p.version}`).join('\n  ')}`); process.exit(1); }
  const read = (f) => JSON.parse(readFileSync(join(root, f), 'utf8')), m = read('workers/ml/models.json'), native = read('crates/kara-ml/assets/native_models.json').models;
  // 輕量只用 native_models.json 的模型，所以 models.json 只看標準與最佳。
  const personal = new Set([...['max', 'standard'].flatMap((t) => Object.values(m.defaults[t])), ...Object.values(m.second_opinions).flat(), ...native.map((x) => x.id)]);
  const models = [...native, ...m.models].map((x) => `${x.name}\n    ${x.license === 'unspecified' ? '作者未標示授權 / no licence stated' : x.license}    ${x.commercial_use ? '可商用 / commercial use allowed' : '不在可商用組合內 / not in the commercial set'}${personal.has(x.id) ? '    預設 / default' : ''}\n    ${x.homepage}`);
  return { py, text: [
    part('Microsoft Visual C++ 執行階段（只在 Windows 版）/ Microsoft Visual C++ Runtime (Windows only)', `msvcp140*.dll、vcruntime140*.dll，放在程式旁邊，供 ONNX Runtime、llama.cpp 與 PyTorch 使用。\n檔案未經修改，來自建置所用的 Visual Studio 的 VC\\Redist 資料夾，依 Microsoft Visual Studio 授權條款的可轉散發程式碼規定隨附。著作權屬於 Microsoft Corporation。\n\nmsvcp140*.dll and vcruntime140*.dll are placed next to the program for ONNX Runtime, llama.cpp and PyTorch.\nUnmodified files from the VC\\Redist folder of the Visual Studio used for the build, distributed as Distributable Code under the Microsoft Visual Studio licence terms. Copyright (c) Microsoft Corporation. All rights reserved.\n\n    https://learn.microsoft.com/visualstudio/releases/2026/redistribution\n    https://visualstudio.microsoft.com/license-terms/`),
    part('工具（不包含在成品裡）/ Tools (not included)', `獨立的程式，使用時從官方來源下載。\nSeparate programs, downloaded from their publishers when needed.\n\n${TOOLS.map(([n, l, u]) => `${n}\n    ${l}    ${u}`).join('\n')}`),
    part('模型（不包含在成品裡）/ Models (not included)', `由使用者選擇後，從原作者的網站下載。預設組合供個人使用；全部可商用的組合是 models.json 的 defaults.commercial。\nDownloaded from the original publishers on request. The default set is for personal use; defaults.commercial in models.json is the set for commercial use.\n\n${models.join('\n')}`),
    part('Python 套件（不包含在成品裡）/ Python packages (not included)', `第一次使用模型時由 uv 從 PyPI 與 PyTorch 官方網站下載，授權全文在各套件裡。不同系統只會安裝其中一部分。\n\n${py.map((p) => { const t = table[`${p.name} ${p.version}`]; return `${p.name} ${p.version}\n    ${t.license}    ${t.url}`; }).join('\n')}`),
  ] };
}

const line = '='.repeat(80), part = (title, body) => `${line}\n${title}\n${line}\n\n${body}\n`;

function main() {
  const desktop = 'apps/desktop/src-tauri/Cargo.toml'; // Docker 映像檔只有伺服器，建置時沒有這個資料夾
  const host = /^host: (.+)$/m.exec(execFileSync('rustc', ['-vV'], quiet))[1];
  const list = new Map();
  for (const p of [...crates('Cargo.toml', 'kara-server', host), ...(existsSync(join(root, desktop)) ? crates(desktop, 'karaoke-desktop', host) : []), ...crates('Cargo.toml', 'kara-wasm', 'wasm32-unknown-unknown'), ...npm()]) list.set(`${p.name} ${p.version}`, p);
  const bad = [], bare = [], groups = new Map();
  const rows = [...list.values()].sort((a, b) => a.name.localeCompare(b.name, 'en') || a.version.localeCompare(b.version));
  for (const p of rows) {
    p.chosen = choose(p.license);
    if (!p.chosen) { bad.push(`${p.name} ${p.version}: ${p.license || '沒有標示'}`); continue; }
    const t = texts(p.dir, p.chosen, p.file);
    if (!t.length) bare.push(p);
    for (const x of t) { const k = x.replace(/\s+/g, ' '); if (!groups.has(k)) groups.set(k, { text: x, by: [] }); groups.get(k).by.push(`${p.name} ${p.version}`); }
  }
  if (bad.length) { console.error(`不允許的授權：\n  ${bad.join('\n  ')}`); process.exit(1); }
  const later = downloads();
  if (process.argv.includes('--check')) { console.log(`${rows.length} 個套件，授權都在允許清單內。`); return; }

  // 直接放在原始碼裡的第三方程式碼與資料，沒有套件資訊可以讀。
  const own = [];
  for (const c of [...readdirSync(join(root, 'crates')).sort().map((x) => join('crates', x)), 'workers/ml']) {
    const walk = (d) => { for (const e of readdirSync(d, { withFileTypes: true })) { const p = join(d, e.name); if (e.isDirectory()) { if (e.name !== 'target' && e.name !== 'node_modules') walk(p); } else if (/^(licen[cs]e|notice)[^/]*(\.txt|\.md)?$/i.test(e.name) && !/\.(rs|ts)$/.test(e.name)) own.push(part(relative(root, p).replaceAll('\\', '/'), readFileSync(p, 'utf8').replaceAll('\r\n', '\n').trimEnd())); } };
    walk(join(root, c));
  }
  const doc = [
    '第三方軟體授權\nThird-party software licences\n\n本程式碼採用 MIT 或 Apache-2.0。以下是成品裡包含的第三方套件與授權全文。\nyt-dlp、FFmpeg、Deno、uv、cloudflared、Python 套件與模型不包含在成品裡，使用時才從原作者的網站下載。它們的授權列在最後面。\nMPL-2.0 套件的原始碼可從列出的網址取得，本程式沒有修改。\n',
    part('套件清單 / Packages', rows.map((p) => `${p.name} ${p.version}\n    ${p.chosen.join(' AND ')}    ${p.url}`).join('\n')),
    part('動態表情圖案 / Animated emoji (web/src/lib/rtc/emoji)', 'Animated Noto Emoji, Copyright Google LLC, CC BY 4.0\nhttps://googlefonts.github.io/noto-emoji-animation/\nhttps://creativecommons.org/licenses/by/4.0/legalcode\n\n縮小成 224 像素並降低影格率，另各取一格當靜止圖。\nResized to 224 pixels with fewer frames; one frame of each is used as a still image.'),
    ...own,
    ...(bare.length ? [part('套件裡沒有附授權全文 / No licence text in the package', bare.map((p) => `${p.name} ${p.version}: ${p.chosen.join(' AND ')}${p.authors.length ? `, Copyright (c) ${p.authors.map((x) => x.replace(/ *<.*>/, '')).join(', ')}` : ''}`).join('\n') + '\n\n授權全文與下方其他採用相同授權的套件相同。\nThe licence texts are the same as those of the other packages under the same licence below.')] : []),
    ...[...groups.values()].sort((a, b) => b.by.length - a.by.length).map((g) => part(g.by.join(', '), g.text)),
    ...later.text,
  ].join('\n');
  writeFileSync(out, doc);
  console.log(`${relative(root, out)}：${rows.length} 個套件，另列 ${later.py.length} 個 Python 套件，${groups.size} 份授權全文，${Math.round(Buffer.byteLength(doc) / 1024)} KB`);
}
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) { if (process.argv.includes('--update-python')) await updatePython(); else main(); }
