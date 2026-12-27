# Design

## Direction
**The selected song is the whole screen.** Its video or cover fills the background and the content sits directly on it. Type size, spacing and alignment create the hierarchy. The page is never cut into floating panels.

What we learned from:
- **osu!lazer and maimai:** song select is one long, curved list. The selected item grows and moves forward, with the song's full details and your best score beside it. Selecting a song previews it, and typing at any time searches.
- **Spotify on mobile:** fixed navigation and a now playing bar at the bottom, pages that scroll as a whole, songs that open to a full screen page, and common actions within reach of the thumb.

## Rules
1. **Glass is only for things that float above content:** player controls, the bottom playback bar, top navigation, menus, dialogs and bottom sheets. Page content has no glass, borders or cards.
2. **Group with space.** The gap between sections is at least twice the gap inside them. Add a 1px line when space is not enough. Do not nest containers.
3. **One primary action per page,** as a solid button in the accent color. Other actions are transparent or have a faint fill.
4. **Color:** neutral black background, white text. The accent follows the user's theme and is only used for primary actions, the current selection and singer parts. The cover's main color may tint the background, never the controls.
5. **Type:** Noto Sans. Titles 28–40, emphasis 20, body 16, supporting text 14, which is also the minimum. Weights 500, 700 and 900 only. Numbers use `tabular-nums`.
6. **Shape:** buttons are fully rounded and 44 high, covers have a radius of 10, floating layers 24. All icons are Lucide with a stroke width of 2.
7. **Motion:** 150–250 ms for controls, 300–600 ms for page changes and entering or leaving the stage, all with ease-out-expo. Exits are faster than entrances. Follow `prefers-reduced-motion` and the user's setting: reduced motion only fades, and off switches instantly.
   - **Changing pages:** the old page fades out and the new one slides in from the direction of travel. The navigation and playback bars stay still.
   - **Entering the stage:** song details leave to the left, the list to the right and the filters upwards. The selected song and its title leave last and carry into the preparation screen. Preparation, singing and results cross-fade with a slight zoom.
   - **Song select:** selection responds at once. The background, details and preview change after it rests for 150 ms, or 300 ms while an arrow key is held. The background moves slightly with the pointer, never with the beat.
   - **Song rows:** users choose between four styles in Settings → Appearance. All four share one component and differ only in how the cover and the difficulty are drawn. After changing a row, run `web/scripts/rows.mjs`, which photographs every style and fails if anything overlaps. The phone list keeps its square covers and shows the difficulty as a colored number after the length.
   - **Sound:** when the song changes, the old preview fades out in 150 ms and the new one fades in over 220 ms, or 800 ms from silence. On the preparation screen the music is muffled and lowered but keeps playing, and hands over to the instrumental when singing starts. Leaving the stage fades out first, then the preview continues from where the singing stopped.
8. **Input:** everything works with a mouse, touch and a keyboard. Song select and the stage also support gamepads and the arrow keys of a TV remote. Focus is always visible.
9. **Three sizes:** phone 390, desktop 1280–1920, and TV 3840, which must be readable from 3 metres with the Large density. The phone layout is not a smaller desktop. It puts the remote control first.

## Copy
Professional, direct and short, in every language. **No poetic phrasing, cuteness, slogans or exclamation marks.**

| Avoid | Use |
|---|---|
| What do you feel like singing? | Search songs |
| Just sing! | Sing now |
| Take the stage | Open stage |
| You're all set, start singing | Mic is on |

Start button labels with a verb. Error messages give the reason and the next step. Use one word for one thing everywhere:

| English | Traditional Chinese |
|---|---|
| Add to queue | 點歌 |
| Play next | 插播 |
| Skip | 切歌 |
| Restart | 重唱 |
| Queue | 待唱清單 |
| Lead vocals | 原唱 |
| Instrumental | 伴奏 |
| Backing vocals | 和聲 |
| Key | Key |
| Speed | 速度 |
| Import | 匯入 |
| Room | 房間 |
| Score | 分數 |

## Avoid
Gradient text, neon glows, small labels above every heading, emoji as icons, walls of equal cards, decorative statistics, colored bars on the left edge and purple gradients.
