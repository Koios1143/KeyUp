/** 歌曲列的兩個設計方向，等使用者選定後留下一個。a：封面鋪滿的斜切列；b：封面在左的平靜清單。只有開發時可以用 `?row=b` 切換。 */
export type Look = 'a' | 'b';
export const look: Look = (import.meta.env.MODE === 'mock' || import.meta.env.DEV) && new URLSearchParams(location.search).get('row') === 'b' ? 'b' : 'a';
