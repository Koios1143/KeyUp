/** 畫面跟不上時依序降低效果：1 關閉毛玻璃，2 歌詞與音高的解析度降低，3 再降低。影片與文字內容不變。 */
export const MAX_LEVEL = 3;
export const canvasScale = (level: number) => (level >= 3 ? 0.5 : level === 2 ? 0.72 : 1);
/** 目標是 60，螢幕較慢時以螢幕為準；還不知道螢幕多快時只處理明顯的卡頓。 */
const UNKNOWN = 46,
  WINDOW_MS = 2000,
  SKIP_MS = 400;

/** 只看實際的畫面間隔。降低效果沒有幫助時（例如 30 Hz 螢幕、瀏覽器限速）恢復原狀並停止嘗試。 */
export class Governor {
  level = 0;
  private hz = 0;
  private all: number[] = [];
  private sum = 0;
  private bad = 0;
  private first = 0;
  private settle = 0;
  private stop = false;
  private floor = 0;
  private tried = new Set<number>();
  get enough() {
    return Math.max(UNKNOWN, Math.min(60, this.hz) * 0.92);
  }
  /** 每個畫面呼叫一次；等級改變時回傳 true。`active` 為假（待機、準備）時只觀察螢幕的更新率。 */
  frame(ms: number, active = true): boolean {
    if (this.stop || ms <= 0) return false;
    if (ms > SKIP_MS) {
      this.reset();
      return false;
    } // 分頁在背景或正在載入
    if (this.settle > 0) {
      this.settle -= ms;
      return false;
    }
    this.all.push(ms);
    this.sum += ms;
    if (this.sum < WINDOW_MS) return false;
    const l = this.all.sort((a, b) => a - b),
      fps = (l.length * 1000) / this.sum;
    this.hz = Math.max(this.hz, 1000 / l[Math.floor(l.length * 0.2)]);
    this.all = [];
    this.sum = 0;
    if (!active || fps >= this.enough) {
      this.bad = 0;
      return false;
    }
    if (++this.bad < 2) return false;
    this.bad = 0;
    if (this.level === 0) this.first = fps;
    if (this.level < MAX_LEVEL) {
      this.level++;
      if (this.tried.has(this.level - 1)) this.floor = this.level;
      this.settle = 500;
      return true;
    }
    this.stop = true;
    if (fps > this.first * 1.12) return false;
    this.level = 0;
    return true;
  }
  /** 換歌時試著恢復一級，因為變慢可能只是暫時的；恢復後又變慢就不再試。 */
  relax(): boolean {
    this.reset();
    if (this.stop || this.level <= this.floor) return false;
    this.level--;
    this.tried.add(this.level);
    return true;
  }
  reset() {
    this.all = [];
    this.sum = this.bad = 0;
    this.settle = 500;
  }
}
