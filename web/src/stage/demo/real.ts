/**
 * 用曲庫裡的一首真歌看舞台：`/stage?real=<資料夾網址>`，資料夾有 song.json、chart.json 與影片、封面、音軌。只在 mock 模式使用。
 * 時間與音高照原來的，歌詞換成自編、字數相同的句子，截圖裡不會出現原本的歌詞。
 */
import type { Chart, F0Track, Song } from '@/lib/api/types';

/** 自編的句子，`漢(かん)` 是讀音；後面是翻譯。 */
const LINES = [
  '灯(とも)る窓(まど)辺(べ)|亮著燈的窗邊',
  '夜(よる)をほどく|解開夜色',
  '雨(あま)上(あ)がりの道(みち)|雨後的路',
  '青(あお)い自(じ)転(てん)車(しゃ)の影(かげ)|藍色腳踏車的影子',
  '明(あ)日(した)の天(てん)気(き)予(よ)報(ほう)|明天的天氣預報',
  '海(うみ)辺(べ)の駅(えき)で待(ま)つね|我在海邊的車站等你',
  '階(かい)段(だん)の先(さき)に風(かぜ)が吹(ふ)く|樓梯盡頭有風吹來',
  '屋(おく)上(じょう)で数(かぞ)えた雲(くも)のかたち|在屋頂數過的雲',
  '白(しろ)い坂(さか)道(みち)をゆっくり下(くだ)る|慢慢走下白色的坡道',
  '手(て)紙(がみ)の隅(すみ)に小(ちい)さな星(ほし)ひとつ|信紙角落的一顆小星星',
  '傘(かさ)をたたんで海(うみ)を見(み)ていた|收起雨傘看著海',
  '古(ふる)いラジオがまだ歌(うた)っている|舊收音機還在唱歌',
  '夕(ゆう)焼(や)けのバスに揺(ゆ)られながら|在夕陽裡的公車上搖晃',
  '帰(かえ)り道(みち)は少(すこ)しだけ遠(とお)回(まわ)りしようね|回家的路稍微繞遠一點吧',
].map((s) => {
  const [a, zh] = s.split('|');
  return {
    zh,
    chars: [...a.matchAll(/(.)(?:\(([^)]+)\))?/gu)].map((m) => ({
      text: m[1],
      ruby: m[2] ?? null,
    })),
  };
});

/** 示範用的簡單羅馬字；真歌的羅馬字由伺服器產生。 */
const ROWS: [string, string][] = [
  ['あいうえお', ' '],
  ['かきくけこ', 'k'],
  ['さしすせそ', 's'],
  ['たちつてと', 't'],
  ['なにぬねの', 'n'],
  ['はひふへほ', 'h'],
  ['まみむめも', 'm'],
  ['らりるれろ', 'r'],
  ['がぎぐげご', 'g'],
  ['ざじずぜぞ', 'z'],
  ['だぢづでど', 'd'],
  ['ばびぶべぼ', 'b'],
  ['ぱぴぷぺぽ', 'p'],
];
const KANA = new Map<string, string>([
  ...ROWS.flatMap(([k, c]) => [...k].map((x, i) => [x, c.trim() + 'aiueo'[i]] as [string, string])),
  ...Object.entries({
    し: 'shi',
    ち: 'chi',
    つ: 'tsu',
    ふ: 'fu',
    じ: 'ji',
    や: 'ya',
    ゆ: 'yu',
    よ: 'yo',
    わ: 'wa',
    を: 'o',
    ん: 'n',
    っ: 't',
    しゃ: 'sha',
    しゅ: 'shu',
    しょ: 'sho',
    じょ: 'jo',
    ちょ: 'cho',
  }),
]);
const romaji = (s: string) =>
  (
    s.replace(/[ァ-ヶ]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 96)).match(/.[ゃゅょ]?/gu) ??
    []
  )
    .map((x) => KANA.get(x) ?? '')
    .join('');

/** 每一句換成同樣字數的自編句子；沒有剛好的長度時接兩句再裁切。相鄰的句子不重複。 */
export function invent(chart: Chart): Chart {
  const used = new Map<number, number>();
  return {
    ...chart,
    lines: chart.lines.map((l) => {
      const size = l.tokens.map((k) => [...k.text].length),
        n = size.reduce((a, b) => a + b, 0),
        same = LINES.filter((x) => x.chars.length === n),
        k = used.get(n) ?? 0;
      used.set(n, k + 1);
      const pick = same.length
        ? same[k % same.length]
        : {
            chars: Array.from({ length: n }, (_, i) => LINES[(k + i) % LINES.length].chars)
              .flat()
              .slice(0, n),
            zh: LINES[k % LINES.length].zh,
          };
      let at = 0;
      const translations: Record<string, string> = Object.keys(l.translations ?? {}).length
        ? { 'zh-Hant': pick.zh }
        : {};
      return {
        ...l,
        translations,
        tokens: l.tokens.map((x, i) => {
          const c = pick.chars.slice(at, (at += size[i]));
          return {
            ...x,
            text: c.map((y) => y.text).join(''),
            ruby: c.some((y) => y.ruby) ? c.map((y) => y.ruby ?? y.text).join('') : null,
            roman: x.roman ? romaji(c.map((y) => y.ruby ?? y.text).join('')) || null : null,
          };
        }),
      };
    }),
  };
}

/** 模擬伺服器要在畫面載入前就有資料，所以用同步請求；只有開發時會執行。 */
const read = <T>(url: string): T | null => {
  try {
    const x = new XMLHttpRequest();
    x.open('GET', url, false);
    x.send();
    return x.status === 200 ? (JSON.parse(x.responseText) as T) : null;
  } catch {
    return null;
  }
};
export function realSong(base: string): { song: Song; chart: Chart; f0: F0Track | null } | null {
  const dir = new URL(base.replace(/\/?$/, '/'), location.href).href,
    song = read<Song>(`${dir}song.json`),
    chart = read<Chart>(`${dir}chart.json`);
  if (!song || !chart) return null;
  const at = <T extends { path: string } | null | undefined>(m: T): T =>
    m ? { ...m, path: dir + m.path } : m;
  return {
    song: {
      ...song,
      id: 'demo',
      title: song.title.replace(/ Full$/, ''),
      video: at(song.video),
      cover: at(song.cover),
      stems: Object.fromEntries(
        Object.entries(song.stems).map(([k, v]) => [k, at(v)]),
      ) as Song['stems'],
    },
    chart: { ...invent(chart), song_id: 'demo' },
    f0: read<F0Track>(`${dir}f0.json`),
  };
}
