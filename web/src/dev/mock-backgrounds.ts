/** 輪播背景的示範資料：在瀏覽器內畫出的圖片與一段短片。網址加 ?nobg（清單是空的）、?bgbroken（第一個檔案壞掉）。上傳的檔名含「損壞」會被拒絕，含「空間」會回報空間不足。 */
import { ApiFail } from '@/lib/api/client';
import type { BackgroundItem, Backgrounds, ErrorCode } from '@/lib/api/types';
import { socket } from '@/lib/state/socket';
import { UNHANDLED } from './mock-profile';

const Q = new URLSearchParams(location.search);
export const backgrounds: BackgroundItem[] = [];
/** 與 `AppSettings.backgrounds` 相同；mock-system 改設定時一起更新。 */
export const backgroundState: { settings: Backgrounds['settings'] } = {
  settings: { enabled: true, when: 'no_artwork', seconds: 20, shuffle: true },
};
export const allBackgrounds = (): Backgrounds =>
  JSON.parse(
    JSON.stringify({ settings: backgroundState.settings, items: backgrounds }),
  ) as Backgrounds;
/** 像伺服器一樣，把改變通知所有畫面。 */
export function announceBackgrounds() {
  for (const f of (
    socket as unknown as { handlers: Map<string, Set<(m: unknown) => void>> }
  ).handlers.get('backgrounds_changed') ?? [])
    f({ type: 'backgrounds_changed', backgrounds: allBackgrounds() });
}

const SCENES: [string, number, number, string, string, string][] = [
  ['海邊的傍晚.jpg', 1920, 1080, '#ffb27a', '#3a4d8f', '#ffe9c4'],
  ['雪地白天.jpg', 1920, 1080, '#ffffff', '#dfe9f5', '#fffdf2'],
  ['夜晚的城市.png', 2560, 1080, '#1c2350', '#0a0c18', '#ffd98a'],
  ['直式照片.jpg', 1080, 1920, '#7fc9a8', '#1f5a52', '#f7ffe0'],
];
/** 圓形不能變形、四邊有框線，用來檢查裁切與比例。 */
function draw(g: CanvasRenderingContext2D, w: number, h: number, [a, b, c]: string[], t = 0) {
  const sky = g.createLinearGradient(0, 0, 0, h),
    r = Math.min(w, h) * 0.13;
  sky.addColorStop(0, a);
  sky.addColorStop(1, b);
  g.fillStyle = sky;
  g.fillRect(0, 0, w, h);
  g.fillStyle = c;
  g.beginPath();
  g.arc(w * (0.35 + t * 0.3), h * 0.36, r, 0, 7);
  g.fill();
  for (let k = 0; k < 4; k++) {
    g.globalAlpha = 0.28;
    g.fillStyle = b;
    g.beginPath();
    g.moveTo(0, h);
    for (let x = 0; x <= w; x += w / 80)
      g.lineTo(
        x,
        h * (0.56 + k * 0.1) + Math.sin((x / w) * (5 + k * 3) + k * 2 + t * 4) * h * 0.035,
      );
    g.lineTo(w, h);
    g.fill();
  }
  g.globalAlpha = 1;
}
/** 錄下畫布三秒。瀏覽器不支援或逾時就沒有影片。 */
function clip(): Promise<string | null> {
  return new Promise((done) => {
    try {
      const c = document.createElement('canvas');
      c.width = 640;
      c.height = 360;
      const g = c.getContext('2d')!,
        rec = new MediaRecorder(c.captureStream(24), { mimeType: 'video/webm' }),
        parts: Blob[] = [],
        t0 = performance.now();
      let id = 0;
      const paint = () => {
        const t = (performance.now() - t0) / 3000;
        draw(g, 640, 360, ['#c58bd8', '#2a1840', '#fff3b8'], t);
        if (t >= 1 && rec.state === 'recording') {
          clearInterval(id);
          rec.stop();
        }
      };
      rec.ondataavailable = (e) => parts.push(e.data);
      rec.onstop = () => done(URL.createObjectURL(new Blob(parts, { type: 'video/webm' })));
      rec.onerror = () => done(null);
      paint();
      rec.start();
      id = window.setInterval(paint, 40);
      setTimeout(() => done(null), 8000);
    } catch {
      done(null);
    }
  });
}
let made: Promise<void> | null = null;
const make = () =>
  (made ??= (async () => {
    if (Q.has('nobg')) return;
    if (Q.has('bgbroken'))
      backgrounds.push({
        id: 'bg-broken',
        kind: 'image',
        name: '損壞的檔案.jpg',
        url: 'data:image/jpeg;base64,AAAA',
        width: 800,
        height: 600,
        duration_ms: null,
        bytes: 3,
      });
    SCENES.forEach(([name, width, height, ...colors], i) => {
      const c = document.createElement('canvas');
      c.width = width;
      c.height = height;
      draw(c.getContext('2d')!, width, height, colors);
      const url = c.toDataURL('image/jpeg', 0.85);
      backgrounds.push({
        id: `bg${i + 1}`,
        kind: 'image',
        name,
        url,
        width,
        height,
        duration_ms: null,
        bytes: Math.round(url.length * 0.75),
      });
    });
    const url = await clip();
    if (url)
      backgrounds.push({
        id: 'bg-video',
        kind: 'video',
        name: '紫色的河.webm',
        url,
        width: 640,
        height: 360,
        duration_ms: 3000,
        bytes: 240_000,
      });
  })());

/** `/backgrounds` 開頭的要求都到這裡；其他路徑回傳 UNHANDLED。 */
export async function mockBackgrounds(
  method: string,
  path: string,
  body: unknown,
): Promise<unknown> {
  if (!path.startsWith('/backgrounds')) return UNHANDLED;
  await make();
  if (method === 'GET' && path === '/backgrounds') return allBackgrounds();
  const fail = (code: ErrorCode, status: number) =>
    new ApiFail({ code, message: 'mock', retryable: false }, status);
  if (method === 'POST' && path === '/backgrounds') {
    const f = (body as FormData).get('file') as File;
    if (f.name.includes('損壞')) throw fail('unsupported_format', 400);
    if (f.name.includes('空間')) throw fail('disk_full', 507);
    const url = URL.createObjectURL(f),
      video = f.type.startsWith('video/'),
      item: BackgroundItem = {
        id: `up${Date.now()}`,
        kind: video ? 'video' : 'image',
        name: f.name,
        url,
        width: 1920,
        height: 1080,
        duration_ms: null,
        bytes: f.size,
      };
    if (video)
      await new Promise<void>((ok) => {
        const v = document.createElement('video');
        v.onloadedmetadata = () => {
          item.duration_ms = Number.isFinite(v.duration) ? v.duration * 1000 : null;
          ok();
        };
        v.onerror = () => ok();
        v.src = url;
      });
    backgrounds.push(item);
    announceBackgrounds();
    return { ...item };
  }
  if (method === 'PATCH' && path === '/backgrounds') {
    const { order } = body as { order: string[] };
    if (order.length !== backgrounds.length || backgrounds.some((b) => !order.includes(b.id)))
      throw fail('conflict', 409);
    backgrounds.sort((a, b) => order.indexOf(a.id) - order.indexOf(b.id));
    announceBackgrounds();
    return allBackgrounds();
  }
  if (method === 'DELETE') {
    const i = backgrounds.findIndex((b) => b.id === path.split('/')[2]);
    if (i < 0) throw fail('not_found', 404);
    backgrounds.splice(i, 1);
    announceBackgrounds();
    return undefined;
  }
  return UNHANDLED;
}
