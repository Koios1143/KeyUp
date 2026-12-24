共用元件。頁面優先使用這些，不要另做同樣的東西；缺少的先加在自己的頁面資料夾。
Button（primary/soft/ghost/danger）、IconButton、Slider、Segmented、Stepper、Toggle、Field、Sheet（右側/底部面板或置中對話框）、Toasts、Empty、Avatar、Cover、Rank。格式化函式在 format.ts。

ProfileCard（名片）：`{ profile, layout?, size?: sm|md|lg|stage, color?, score?: {total, rank} }`。寬度由 `size` 決定，要填滿容器時用 `:global(.card) { width: 100% }`；字級隨卡片寬度縮放。底圖、裁切、徽章與色階的函式在 `card/`，都是純函式，分享圖也用同一套。
