/** Writes the landing page and the guides at build time, so they read without JavaScript. */
import { existsSync, readFileSync } from 'node:fs';
import type { Plugin } from 'vite';
import { FAQ, GUIDES, type Guide } from './guides';

type Lang = 'en' | 'zh';
type Span = [start: number, end: number, midi: number];
type Data = {
  ms: number;
  tokens: [string, number, number, string | null][];
  notes: Span[];
  hero: { ms: number; notes: Span[]; lines: [number, number][] };
  wave: Record<'original' | 'lead' | 'backing' | 'instrumental', number[]>;
};

const read = (p: string) => readFileSync(new URL(p, import.meta.url), 'utf8'),
  REPO = 'https://github.com/owenliu0924/KeyUp',
  SITE = process.env.SITE_URL ?? 'https://keyup.owen0924.com/',
  K =
    '<svg viewBox="16 11 67.01 74" aria-hidden="true"><path fill="currentColor" d="M16 34.6A3.6 3.6 0 0 1 19.6 31L30.8 31A3.6 3.6 0 0 1 34.4 34.6L34.4 81.4A3.6 3.6 0 0 1 30.8 85L19.6 85A3.6 3.6 0 0 1 16 81.4ZM53.58 73.38A3.6 3.6 0 0 1 54.06 68.88L62.16 60.78A3.6 3.6 0 0 1 67.73 61.37L80.78 81.56A2.23 2.23 0 0 1 78.91 85L63.06 85A3.6 3.6 0 0 1 60.03 83.36ZM40 50.49A3.6 3.6 0 0 1 41.05 47.95L74.19 14.81A2.23 2.23 0 0 1 78 16.39L78 35.53A3.6 3.6 0 0 1 76.95 38.08L43.81 71.21A2.23 2.23 0 0 1 40 69.63Z"/></svg>',
  LOGO = `<span class="logo" role="img" aria-label="KeyUp">${K}<span aria-hidden="true">eyUp</span></span>`,
  ICONS = {
    dl: '<path d="M12 15V3M7 10l5 5 5-5M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/>',
    link: '<path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.8 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/>',
    globe:
      '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20M2 12h20"/>',
    play: '<path class="on" d="M6 4l13 8-13 8Z"/><path class="off" d="M7 5v14M17 5v14"/>',
  },
  icon = (k: keyof typeof ICONS) =>
    `<svg class="i i-${k}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[k]}</svg>`,
  pct = (x: number) => `${+(x * 100).toFixed(2)}%`;

/** Everything drawn twice: dim, and white up to where the song has been sung. */
const sung = (html: string) => `${html}<span class="lit" aria-hidden="true">${html}</span>`;

function bars(notes: Span[], pad: number) {
  const m = notes.map((n) => n[2]),
    lo = Math.min(...m) - pad,
    hi = Math.max(...m) + pad;
  return notes
    .map(
      ([a, b, v]) =>
        `<i style="left:${pct(a)};width:calc(${pct(b - a)} - 3px);top:${pct((hi - v) / (hi - lo))}"></i>`,
    )
    .join('');
}
/** Where the ball is while each note is sung, as steps the script reads. */
const steps = (notes: Span[], pad: number) => {
  const m = notes.map((n) => n[2]),
    lo = Math.min(...m) - pad,
    hi = Math.max(...m) + pad;
  return JSON.stringify(notes.map(([a, b, v]) => [a, b, +((hi - v) / (hi - lo)).toFixed(4)]));
};
const wave = (d: number[]) =>
  `<svg class="wave" viewBox="0 0 ${d.length} 100" preserveAspectRatio="none" aria-hidden="true"><path d="${d
    .map((v, i) => {
      const h = Math.max(1.5, v * 50);
      return `M${i + 0.5} ${+(50 - h).toFixed(1)}V${+(50 + h).toFixed(1)}`;
    })
    .join('')}"/></svg>`;

export function landing(lang: Lang, d: Data, version: string): string {
  const zh = lang === 'zh',
    t = (z: string, e: string) => (zh ? z : e),
    root = zh ? '../' : './',
    img = (name: string, alt: string, cls = '', eager = false) =>
      `<img class="${cls}" src="/img/${name}-${lang}-1920.webp" srcset="/img/${name}-${lang}-960.webp 960w, /img/${name}-${lang}-1920.webp 1920w" sizes="(max-width: 760px) 240vw, 100vw" width="1920" height="1080" alt="${alt}"${eager ? '' : ' loading="lazy"'} decoding="async">`,
    file = (name: string) => `${REPO}/releases/download/v${version}/${name}`,
    guide = `${REPO}/blob/main/docs/${zh ? 'INSTALL.zh-TW.md' : 'INSTALL.md'}`,
    sing = `${root}sing/?lang=${zh ? 'zh-Hant' : 'en'}`,
    title = t('KeyUp：任何找得到的歌，都能變成卡拉OK', 'KeyUp: karaoke for any song you can find'),
    say = t(
      '貼上連結或放入檔案，KeyUp 會去除人聲、找出並核對歌詞、逐字對時、畫出音高，並在你唱的時候評分。',
      'Paste a link or drop in a file. KeyUp removes the vocals, finds and checks the lyrics, times every word and scores you as you sing.',
    ),
    // What people type into a search engine; the page itself says it more briefly.
    search = t(
      'KeyUp：免費開源的卡拉OK軟體，任何歌都能去人聲、評分',
      'KeyUp: free karaoke software that works with any song',
    ),
    about = t(
      '免費、開放原始碼的卡拉OK軟體，支援 Windows、macOS、Linux。貼上 YouTube 連結就能去除人聲、逐字對上歌詞並即時評分，也能用手機點歌、和朋友線上合唱。可以先在瀏覽器試唱。',
      'Free, open-source karaoke software for Windows, macOS and Linux. Removes vocals from any song, times the lyrics word by word and scores your singing. Try it online.',
    ),
    head = zh ? ['任何找得到的歌', '都能變成卡拉OK'] : ['Karaoke for any song', 'you can find'];

  const hero = `<header class="hero" id="top" data-ms="${d.hero.ms}" data-lines='${JSON.stringify(d.hero.lines)}'>
<img class="bg" src="/img/hero.webp" srcset="/img/hero-960.webp 960w, /img/hero.webp 1920w" sizes="(max-width: 760px) 390vw, 125vw" width="1920" height="1080" alt="" fetchpriority="high"><div class="shade"></div>
<nav aria-label="KeyUp"><a href="#top">${LOGO}</a><a class="hide" href="#features">${t('功能', 'Features')}</a><a class="hide" href="${guide}">${t('安裝說明', 'Install guide')}</a><a href="${REPO}">GitHub</a><span class="sp"></span><a class="lang-link" href="${zh ? '../' : './zh/'}" hreflang="${zh ? 'en' : 'zh-Hant'}" lang="${zh ? 'en' : 'zh-Hant'}" data-lang="${zh ? 'en' : 'zh'}">${icon('globe')}${zh ? 'English' : '繁體中文'}</a></nav>
<div class="pitch" aria-hidden="true" data-steps='${steps(d.hero.notes, 1)}'>${sung(bars(d.hero.notes, 1))}<b class="ball"></b></div>
<h1><span class="ly l1">${sung(head[0])}</span> <span class="ly l2">${sung(head[1])}</span></h1><p class="say">${say}</p>
<div class="bar"><a class="slot" href="${sing}"><img src="/media/cover.jpg" width="640" height="360" alt=""><span lang="ja">キスのひとつで<small>佐咲紗花　1:45</small></span></a>
<p class="priv">${t('用你的麥克風，直接在瀏覽器裡唱。聲音不會離開這台裝置。', 'Sing right here with your microphone. Your voice never leaves this device.')}</p>
<a class="btn get" href="#download">${icon('dl')}<span data-win="${t('下載 Windows 版', 'Download for Windows')}" data-mac="${t('下載 macOS 版', 'Download for macOS')}" data-linux="${t('下載 Linux 版', 'Download for Linux')}">${t('下載 KeyUp', 'Get KeyUp')}</span></a></div>
<a class="k" href="${sing}">${K}<span>${t('開始試唱', 'Try singing')}</span></a></header>`;

  const film = `<section class="film"><div class="w"><div class="screen"><video src="/media/film-${lang}.mp4" poster="/img/stage-${lang}-1920.webp" width="1280" height="720" preload="none" playsinline></video><button type="button" class="play" aria-label="${t('播放介紹影片', 'Play the introduction film')}">${icon('play')}</button></div>
<div class="cap"><b>${t('介紹影片', 'Introduction film')}</b><span>${t('從安裝、匯入到演唱，1 分 46 秒', 'From installing to importing and singing, 1 min 46 sec')}</span></div></div></section>`;

  const track = (k: keyof Data['wave'], name: string) =>
      `<button type="button" class="trk trk-${k}" data-clip="${k}" aria-pressed="false"><span class="nm">${icon('play')}${name}</span><span class="scroll">${sung(wave(d.wave[k]))}</span></button>`,
    words = d.tokens
      .map(
        ([s, a, b, r]) =>
          `<span class="tok" lang="ja" style="left:${pct(a)}">${r ? `<i>${r}</i>` : ''}${s}</span><u style="left:${pct(a)};width:calc(${pct(b - a)} - 4px)"></u>`,
      )
      .join(''),
    step = (name: string, text: string) => `<div class="t"><h3>${name}</h3><p>${text}</p></div>`;
  const build = `<section class="w" id="features"><h2>${t('從一個連結，到一首可以唱的歌', 'From a link to a song you can sing')}</h2><p class="lead">${t('人聲分離完成就能開始唱，逐字時間和音高完成後會自動補上。點一下波形，聽聽看分得多乾淨。', 'A song can be sung as soon as the vocals are separated. Word timing and the pitch guide are added when they are ready. Click a waveform to hear how clean the separation is.')}</p>
<div class="bl" data-ms="${d.ms}">
${step(t('貼上連結', 'Paste a link'), t('YouTube、Bilibili 或電腦裡的檔案', 'YouTube, Bilibili or a file on your computer'))}<div class="r"><p class="url">${icon('link')}<span>https://www.youtube.com/watch?v=…</span></p>${track('original', t('原曲', 'Original'))}</div>
${step(t('分開主唱、和聲與伴奏', 'Separate the voices'), t('音高只看主唱，不會被和聲影響。和聲可以留著一起放。', 'Lead, backing vocals and music are split, so the pitch guide follows the lead.'))}<div class="r">${track('lead', t('主唱', 'Lead'))}${track('backing', t('和聲', 'Backing'))}${track('instrumental', t('伴奏', 'Music'))}</div>
${step(t('核對歌詞，逐字對時', 'Check and time the lyrics'), t('上網找歌詞，再和實際唱的內容比對。對不上就聽寫。', 'Lyrics from the web are checked against what is sung. If nothing matches, the song is transcribed.'))}<div class="r"><div class="scroll words">${sung(words)}</div></div>
${step(t('畫出音高', 'Write the pitch guide'), t('唱的時候即時比對，每一句都有判定和原因。', 'Your voice is compared as you sing, with a reason for every line.'))}<div class="r"><div class="scroll notes" aria-hidden="true">${sung(bars(d.notes, 0.4))}</div></div>
<span class="ph" aria-hidden="true"></span></div></section>`;

  const songs = `<section><div class="w"><h2>${t('選歌時就看得到難度、最佳成績和適合你的 Key', 'Difficulty, best scores and a key that suits you')}</h2><p class="lead">${t('曲庫裡沒有的歌也能直接搜尋 YouTube 和 Bilibili 點歌，先排進佇列，準備好就輪到它。', 'Songs you do not have yet can be searched on YouTube and Bilibili and take their place in the queue at once.')}</p></div><div class="fullw">${img('songs', t('選歌畫面：左邊是選中的歌，右邊是斜的歌曲列，每首都有難度與最佳成績', 'Song select: the chosen song on the left, and a slanted list with difficulty and best scores on the right'), 'full')}</div></section>`;

  const WAYS = [
    [
      'party',
      t('客廳與派對', 'Living room and party'),
      t(
        '掃 QR 碼就能用手機點歌、當遙控器或麥克風，不用安裝，也不用帳號。可以兩個人合唱，或讓八個人輪流接唱。',
        'Scan a code to request songs, control the stage or use the phone as a microphone. No app and no account. Sing in pairs, or let up to eight people take turns in one song.',
      ),
      t('四個人一起唱的舞台', 'Four people singing on one stage'),
    ],
    [
      'room',
      t('跟遠方的朋友', 'Friends far away'),
      t(
        '朋友用瀏覽器開啟邀請連結，就能同時唱同一首。有等候室、即時排名和一起看的成績，也可以只旁觀。',
        'Friends open a link in their browser and sing the same song at the same time, with a waiting room, a live ranking and shared results. Others can watch and listen.',
      ),
      t('線上房間的等候室，五個人準備中', 'The waiting room of an online room with five people'),
    ],
    [
      'result',
      t('自己唱', 'On your own'),
      t(
        '每一句都有分數和原因，唱不好的句子可以單獨循環、放慢練習。也能錄下來，匯出成附歌詞的影片。',
        'Every line gets a score and a reason, and the weak ones can be looped and slowed down. Record yourself and export a video with lyrics.',
      ),
      t(
        '成績畫面：總分、各項分數，以及可以練習的句子',
        'The result: total, breakdown and lines to practice',
      ),
    ],
  ];
  const ways = `<section><div class="w"><h2>${t('一個人、一屋子人，或在不同地方', 'Alone, in one room or in different places')}</h2></div><div class="ways"><div class="wl">${WAYS.map(
    ([k, n, p], i) =>
      `<div class="way${i === 1 ? ' on' : ''}" data-way="${k}"><h3><button type="button" aria-expanded="${i === 1}">${n}</button></h3><p>${p}</p></div>`,
  ).join(
    '',
  )}</div><div class="im">${WAYS.map(([k, , , alt], i) => img(k, alt, i === 1 ? 'on' : '')).join('')}</div></div></section>`;

  const lg = (col: string, name: string, cs: string[][], l: string) =>
    `<figure class="lg" style="grid-column:${col}"><div class="x" lang="${l}">${cs
      .map(
        ([c, up, dn]) =>
          `<span class="c">${up ? `<i class="up">${up}</i>` : ''}${c}${dn ? `<i class="dn">${dn}</i>` : ''}</span>`,
      )
      .join('')}</div><figcaption>${name}</figcaption></figure>`;
  const langs = `<section class="w"><h2>${t('六種語言，歌詞附上讀音', 'Six languages, with readings')}</h2><p class="lead">${t('日文的讀音會聽歌手實際怎麼唱來決定。台語的自動聽寫目前較弱。', 'Japanese readings are chosen by listening to the singer. Automatic transcription of Taiwanese is weaker.')}</p><div class="lang">
${lg(
  '1/5',
  t('日文：假名與羅馬音', 'Japanese: furigana and romaji'),
  [
    ['歌', 'うた', 'uta'],
    ['う', '', 'u'],
  ],
  'ja',
)}${lg(
    '5/9',
    t('華語：注音或拼音', 'Mandarin: pinyin or zhuyin'),
    [
      ['唱', 'chàng'],
      ['歌', 'gē'],
    ],
    'zh-Hant',
  )}${lg(
    '9/13',
    t('粵語：粵拼', 'Cantonese: jyutping'),
    [
      ['唱', 'coeng3'],
      ['歌', 'go1'],
    ],
    'zh-Hant',
  )}
${lg(
  '2/6',
  t('台語：台羅', 'Taiwanese: Tâi-lô'),
  [
    ['唱', 'tshiùnn'],
    ['歌', 'kua'],
  ],
  'zh-Hant',
)}${lg(
    '6/10',
    t('韓文：羅馬字', 'Korean: romanization'),
    [
      ['노', 'no'],
      ['래', 'rae'],
    ],
    'ko',
  )}${lg('10/13', t('英文', 'English'), [['sing']], 'en')}</div></section>`;

  const os = (k: string, n: string, s: string, f: string) =>
    `<div class="os" data-os="${k}"><div><h3>${n}</h3><p>${s}</p></div><a class="btn" href="${file(f)}" aria-label="${t('下載', 'Download')} ${n}">${icon('dl')}${t('下載', 'Download')}</a></div>`;
  const run = `<section class="w" id="download"><h2>${t('免費、開放原始碼，在你自己的電腦上執行', 'Free, open source, and on your own computer')}</h2><p class="lead">${t('歌曲和錄音都留在這台電腦。只有搜尋歌曲與歌詞、下載，以及檢查更新時才會連上網路，沒有遙測。', 'Everything stays on your computer. It goes online only to search, to download and to check for updates. There is no telemetry.')}</p>
<div class="run"><div>${os('win', 'Windows', t('Windows 10 21H2 以上', 'Windows 10 21H2 or later'), `karaoke-${version}-windows-x64-setup.exe`)}${os('mac', 'macOS', t('macOS 12 以上，Apple 晶片，尚未實機測試', 'macOS 12 or later, Apple silicon, untested'), `karaoke-${version}-macos-arm64.dmg`)}${os('linux', 'Linux', t('AppImage，另有 Debian 套件，Arch 可自行建置', 'AppImage. Also a Debian package, or build for Arch'), `karaoke-${version}-linux-x64.AppImage`)}
<p class="more"><a href="${REPO}/releases/tag/v${version}">${t(`版本 ${version} 的所有檔案`, `All files of version ${version}`)}</a><a href="${guide}">${t('安裝說明', 'Install guide')}</a></p></div>
<div><table><thead><tr><td></td><th scope="col">${t('最低', 'Minimum')}</th><th scope="col">${t('建議', 'Recommended')}</th></tr></thead><tbody><tr><th scope="row">${t('記憶體', 'Memory')}</th><td>8 GB</td><td>16 GB</td></tr><tr><th scope="row">${t('顯示卡', 'GPU')}</th><td>${t('不需要，匯入較慢', 'None, slow import')}</td><td>${t('NVIDIA，8 GB 以上', 'NVIDIA, 8 GB+')}</td></tr><tr><th scope="row">${t('硬碟', 'Disk')}</th><td>30 GB</td><td>${t('60 GB 以上，SSD', '60 GB+, SSD')}</td></tr></tbody></table>
<p class="note">${t('目前仍在早期階段，只在一台 Windows 電腦和一台 Arch Linux 筆電上唱過。設定和歌曲格式之後還可能變動。', 'Early stage: it has only been sung with on one Windows PC and one Arch Linux laptop. Settings and the song format can still change.')}</p></div></div></section>`;

  const more = `<section class="w" id="faq"><h2>${t('常見問題', 'Common questions')}</h2><div class="faq"><div>${FAQ[
    lang
  ]
    .map(([q, a]) => `<details><summary>${q}</summary><p>${a}</p></details>`)
    .join('')}</div>${guideList(lang, root)}</div></section>`;

  const foot = `<footer><div class="w"><div class="f">${LOGO}<a href="${REPO}">GitHub</a><a href="${guide}">${t('安裝說明', 'Install guide')}</a><a href="${REPO}/blob/main/CHANGELOG.md">${t('版本紀錄', 'Changelog')}</a><a href="${REPO}/blob/main/docs/SKINS.md">${t('製作 skin', 'Making a skin')}</a></div><p>${t('程式碼採用 MIT 或 Apache-2.0 授權。模型各有自己的授權，部分不能商用。畫面中的歌名、歌詞、封面與影片屬於各自的權利人。', 'The code is MIT or Apache-2.0. The models have their own licenses, and some do not allow commercial use. Titles, lyrics, covers and video frames belong to their owners.')}</p></div></footer>`;

  const page = `${SITE}${zh ? 'zh/' : ''}`,
    facts = {
      '@context': 'https://schema.org',
      '@graph': [
        { '@type': 'WebSite', name: 'KeyUp', alternateName: 'KeyUp Karaoke', url: SITE },
        {
          '@type': 'SoftwareApplication',
          name: 'KeyUp',
          alternateName: 'KeyUp Karaoke',
          description: about,
          url: page,
          image: `${SITE}img/share-${lang}.jpg`,
          screenshot: `${SITE}img/stage-${lang}-1920.webp`,
          applicationCategory: 'MultimediaApplication',
          operatingSystem: 'Windows 10, Windows 11, macOS 12+, Linux',
          softwareVersion: version,
          downloadUrl: `${REPO}/releases/latest`,
          releaseNotes: `${REPO}/blob/main/CHANGELOG.md`,
          license: `${REPO}#license`,
          isAccessibleForFree: true,
          offers: { '@type': 'Offer', price: 0, priceCurrency: 'USD' },
          sameAs: REPO,
        },
        {
          '@type': 'VideoObject',
          name: t('KeyUp 介紹影片', 'KeyUp introduction film'),
          description: t(
            '從安裝、匯入到演唱，看看 KeyUp 怎麼把一首歌變成卡拉OK。',
            'From installing to importing and singing: how KeyUp turns a song into karaoke.',
          ),
          thumbnailUrl: `${SITE}img/stage-${lang}-1920.webp`,
          contentUrl: `${SITE}media/film-${lang}.mp4`,
          uploadDate: '2026-12-28T00:00:00+08:00',
          duration: 'PT1M46S',
          inLanguage: zh ? 'zh-Hant' : 'en',
        },
      ],
    };
  return `<!doctype html>
<html lang="${zh ? 'zh-Hant' : 'en'}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>${search}</title><meta name="description" content="${about}"><meta name="theme-color" content="#0a0a0a">
<link rel="icon" href="/icon.svg" type="image/svg+xml"><link rel="canonical" href="${SITE}${zh ? 'zh/' : ''}"><link rel="alternate" hreflang="en" href="${SITE}"><link rel="alternate" hreflang="zh-Hant" href="${SITE}zh/"><link rel="alternate" hreflang="x-default" href="${SITE}">
<meta property="og:type" content="website"><meta property="og:site_name" content="KeyUp"><meta property="og:title" content="${title}"><meta property="og:description" content="${say}"><meta property="og:url" content="${SITE}${zh ? 'zh/' : ''}"><meta property="og:image" content="${SITE}img/share-${lang}.jpg"><meta property="og:image:width" content="1200"><meta property="og:image:height" content="675"><meta property="og:locale" content="${zh ? 'zh_TW' : 'en_US'}"><meta property="og:locale:alternate" content="${zh ? 'en_US' : 'zh_TW'}"><meta property="og:image:alt" content="${title}"><meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">${JSON.stringify(facts)}</script>
<script>document.documentElement.classList.add('js');${zh ? '' : "try{if(!localStorage.getItem('keyup_lang')&&/^zh/i.test(navigator.language)&&!location.hash)location.replace('./zh/')}catch(e){}"}</script>
<script type="module" src="/landing.ts"></script></head>
<body data-root="${root}">${hero}<main>${film}${build}${songs}${ways}${langs}${run}${more}</main>${foot}</body></html>`;
}

/** Links to the guides; `skip` leaves out the one being read. */
const guideList = (lang: Lang, root: string, skip = '') =>
  `<nav class="guides" aria-labelledby="guides"><h3 id="guides">${lang === 'zh' ? '教學與比較' : 'Guides'}</h3>${GUIDES.filter(
    (g) => g.slug !== skip,
  )
    .map((g) => `<a href="${root}guide/${g.slug}/">${g[lang].short}</a>`)
    .join('')}</nav>`;

function guidePage(lang: Lang, g: Guide): string {
  const zh = lang === 'zh',
    t = (z: string, e: string) => (zh ? z : e),
    x = g[lang],
    home = '../../',
    en = `${SITE}guide/${g.slug}/`,
    tw = `${SITE}zh/guide/${g.slug}/`,
    page = zh ? tw : en,
    other = zh ? `../../../guide/${g.slug}/` : `../../zh/guide/${g.slug}/`,
    facts = {
      '@context': 'https://schema.org',
      '@graph': [
        {
          '@type': 'Article',
          headline: x.title,
          description: x.about,
          image: `${SITE}img/share-${lang}.jpg`,
          datePublished: g.date,
          dateModified: g.date,
          inLanguage: zh ? 'zh-Hant' : 'en',
          mainEntityOfPage: page,
          author: { '@type': 'Person', name: 'owenliu0924', url: 'https://github.com/owenliu0924' },
        },
        {
          '@type': 'BreadcrumbList',
          itemListElement: [
            {
              '@type': 'ListItem',
              position: 1,
              name: 'KeyUp',
              item: `${SITE}${zh ? 'zh/' : ''}`,
            },
            { '@type': 'ListItem', position: 2, name: x.title },
          ],
        },
      ],
    };
  return `<!doctype html>
<html lang="${zh ? 'zh-Hant' : 'en'}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>${x.search}</title><meta name="description" content="${x.about}"><meta name="theme-color" content="#0a0a0a">
<link rel="icon" href="/icon.svg" type="image/svg+xml"><link rel="canonical" href="${page}"><link rel="alternate" hreflang="en" href="${en}"><link rel="alternate" hreflang="zh-Hant" href="${tw}"><link rel="alternate" hreflang="x-default" href="${en}">
<meta property="og:type" content="article"><meta property="og:site_name" content="KeyUp"><meta property="og:title" content="${x.title}"><meta property="og:description" content="${x.about}"><meta property="og:url" content="${page}"><meta property="og:image" content="${SITE}img/share-${lang}.jpg"><meta property="og:image:width" content="1200"><meta property="og:image:height" content="675"><meta property="og:locale" content="${zh ? 'zh_TW' : 'en_US'}"><meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">${JSON.stringify(facts)}</script>
<link rel="stylesheet" href="/landing.css"></head>
<body class="read"><header class="w top"><nav aria-label="KeyUp"><a href="${home}">${LOGO}</a><a class="hide" href="${home}#features">${t('功能', 'Features')}</a><a class="hide" href="${home}#download">${t('下載', 'Download')}</a><a href="${REPO}">GitHub</a><span class="sp"></span><a href="${other}" hreflang="${zh ? 'en' : 'zh-Hant'}" lang="${zh ? 'en' : 'zh-Hant'}">${icon('globe')}${zh ? 'English' : '繁體中文'}</a></nav></header>
<main class="w"><article><h1>${x.title}</h1><p class="lead">${x.lead}</p>${x.body}</article>
<aside><p>${t('KeyUp 是免費、開放原始碼的卡拉OK軟體。可以先在瀏覽器試唱一首，不用安裝。', 'KeyUp is free, open-source karaoke software. Sing one song in the browser first, nothing to install.')}</p><p class="go"><a class="btn p" href="${home}${zh ? '../' : ''}sing/?lang=${zh ? 'zh-Hant' : 'en'}">${t('開始試唱', 'Try singing')}</a><a class="btn" href="${home}#download">${icon('dl')}${t('下載 KeyUp', 'Get KeyUp')}</a></p></aside>
${guideList(lang, home, g.slug)}</main>
<footer><div class="w"><div class="f">${LOGO}<a href="${home}">${t('首頁', 'Home')}</a><a href="${REPO}">GitHub</a></div><p>${t(`更新日期：${g.date}`, `Updated ${g.date}`)}</p></div></footer></body></html>`;
}

export function pages(): Plugin {
  const data = new URL('./public/media/landing.json', import.meta.url);
  return {
    name: 'keyup-pages',
    transformIndexHtml: {
      order: 'pre',
      handler(html, { path }) {
        if (path.includes('/sing/')) return html;
        if (!existsSync(data))
          throw new Error('web/site/public/media is missing; see web/site/README.md');
        const slug = /\/guide\/([^/]+)\//.exec(path)?.[1];
        if (slug)
          return guidePage(
            path.includes('/zh/') ? 'zh' : 'en',
            GUIDES.find((g) => g.slug === slug)!,
          );
        return landing(
          path.includes('/zh/') ? 'zh' : 'en',
          JSON.parse(readFileSync(data, 'utf8')) as Data,
          (JSON.parse(read('../package.json')) as { version: string }).version,
        );
      },
    },
    generateBundle() {
      const today = new Date().toISOString().slice(0, 10),
        entries = [
          { path: '', date: today },
          ...GUIDES.map((g) => ({ path: `guide/${g.slug}/`, date: g.date })),
        ].flatMap(({ path, date }) => {
          const en = SITE + path,
            zh = `${SITE}zh/${path}`,
            also = Object.entries({ en, 'zh-Hant': zh, 'x-default': en })
              .map(([l, u]) => `<xhtml:link rel="alternate" hreflang="${l}" href="${u}"/>`)
              .join('');
          return [en, zh].map((u) => `<url><loc>${u}</loc><lastmod>${date}</lastmod>${also}</url>`);
        });
      this.emitFile({
        type: 'asset',
        fileName: 'sitemap.xml',
        source: `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">${entries.join('')}</urlset>\n`,
      });
      this.emitFile({
        type: 'asset',
        fileName: 'robots.txt',
        source: `User-agent: *\nAllow: /\n\nSitemap: ${SITE}sitemap.xml\n`,
      });
    },
  };
}
