# Making a skin

A skin changes how KeyUp looks and sounds: rank marks, judgement pictures, backgrounds, the lyric font, sounds, colours, and any page through CSS. Whatever a skin leaves out stays built in, so a skin can be a single picture.

Skins live in **Settings > Appearance > Skin**. The owner adds them. The owner can use one for the stage of the host, which everybody sees, and each person can choose another one for their own account. Every part can be switched off, and nobody's own settings are ever changed.

The quickest start is **Create from the current look**, then **Edit**. Everything below can be done there, with a live preview. **Export** gives a `.kuskin` file to share.

## The file

A `.kuskin` file is a ZIP file:

```
skin.json              required
style.css              CSS
ranks/                 sss_plus sss ss s aaa aa a b c d
judges/                perfect great good
backgrounds/           songs = behind the song list, every other name = the stage
fonts/                 lyrics = the lyric font, every other name = for style.css
sounds/                select confirm countdown start result rank_up
images/                anything style.css needs
license.txt  readme.txt  credits.txt
```

| | Formats | Notes |
|---|---|---|
| Pictures | PNG, WebP, JPEG | Transparency is kept. Animated pictures show their first picture only. Ranks and judgements are drawn from 1024 px at most, `images/` from 2560 px, backgrounds from 3840 px |
| Fonts | WOFF2, TTF, OTF | Characters that the font lacks use the built-in one |
| Sounds | FLAC, WAV, MP3, M4A, Ogg Vorbis | 10 seconds at most |

- Free names use `a-z`, `0-9`, `-` and `_`, 60 characters at most. No folders inside the folders.
- Limits: 100 MB and 200 files per skin, 30 MB per picture or font, 10 MB per sound, 512 KB of CSS, 50 skins on one host.
- KeyUp recognises files by their content and stores pictures and sounds again in its own format. In CSS, keep writing the name you used; the ending does not matter.
- Share only pictures, fonts and sounds that you are allowed to share. `license.txt` and `credits.txt` stay in the file.

## skin.json

Only `format` and `name` are required. Leave out what the skin does not want to decide.

```json
{
  "format": 1,
  "name": "Sakura",
  "author": "Mika",
  "version": "1.0",
  "app": "0.3.0",
  "theme": {
    "colors": ["#ff9fc2", "#b9a6ff", "#ffd9a0", "#9fdcc8", "#ffd9e6"],
    "radius_px": 10,
    "glass_opacity": 0.6,
    "glass_blur_px": 30,
    "font": "noto-sans",
    "song_row": "number",
    "lyrics": { "layout": "karaoke", "scale": 1, "outline": 3, "outline_color": "#3a1026", "unsung": "#ffffff", "idle_opacity": 0.6, "sung": "#ff9fc2", "shadow": true },
    "pitch": { "style": "line", "note": "#ffe6ef", "note_width": 1, "trail": "#ff9fc2", "trail_width": 1, "glow": true, "perfect": "#ff9fc2", "great": "#b9a6ff", "good": "#9fdcc8" }
  }
}
```

- `colors`: singers A, B, C, D and everybody together. A is also the accent colour.
- `song_row`: `tinted`, `block`, `number`, `cover`. `lyrics.layout`: `karaoke`, `scroll`, `on_pitch`. `pitch.style`: `line`, `curve`, `dots`, `bars`, `off`.
- `sung` and `trail` apply while one person sings. With several singers, everybody keeps their own colour.
- `note_width` and `trail_width` are factors from 0.4 to 2.5.

Lyrics, the pitch lines and the judgements are drawn on a canvas, which CSS cannot reach. Use `theme`, `judges/` and `fonts/lyrics` for them. Exported videos follow these too.

## style.css

Class names inside KeyUp change with every version. Use these names, which stay the same:

```css
[data-skin="song-title"] { letter-spacing: .02em; }
```

| Where | `data-skin` |
|---|---|
| Everywhere | `nav` `tabs` (phones) `now-bar` `button` `icon-button` `profile-card` `rank` `score` |
| Song list | `search` `song-list` `song-row` `song-cover` `song-level` `song-title` `song-artist` `emblem` (the rank on a row) `song-info` (the chosen song on the left) `song-line` (songs in other lists) |
| Queue | `queue` `queue-item` |
| Stage | `stage` `ready` `stage-song` `singers` `next-song` `room-code` `progress` `dock` |
| Results | `result` `breakdown` |
| Online rooms | `lobby` `lobby-member` `board` `round-result` `round-row` |

Some carry more details:

- `button` has `data-variant` (`primary`, `soft`, `ghost`, `danger`), `rank` has `data-rank` (`sss_plus` to `d`), `song-row` has `data-look` and `aria-selected`.
- `stage` has `data-phase`: `idle`, `ready`, `singing`, `result`.
- `:root` has `data-page`: `songs`, `stage`, `queue`, `playlists`, `results`, `remote`, `room`, `me` and so on.

Variables to set on `:root`:

| | |
|---|---|
| `--bg` | Page background |
| `--ink` `--ink-2` `--ink-3` | Text, secondary text, faint text |
| `--fill` `--fill-2` `--fill-3` | Surfaces of controls: hover, normal, strong |
| `--line` | Thin lines |
| `--accent` `--on-accent` | Main button and what is written on it |
| `--a` `--b` `--c` `--d` `--all` | Singers. Prefer `theme.colors`, which also reaches the canvas |
| `--good` `--warn` `--bad` | States |
| `--glass` `--radius` `--radius-lg` | Panels and corners |
| `--font` | Font of the interface |

The CSS of a skin always wins over the CSS of KeyUp, so `!important` is not needed.

### What is not allowed

The CSS is checked when it is saved, and the editor shows the line of each problem.

- Files outside the skin. `url()`, `src()` and `image-set()` take only a file of the skin, such as `url(images/petal.png)`. No addresses, no `data:`, no `#id`.
- `@import`, `@layer`, `@scope`, `@namespace`, `@property`, `@page`. Allowed are `@media`, `@supports`, `@container`, `@starting-style`, `@keyframes` and `@font-face`, the last two only outside other blocks.
- `attr()`, `image()`, `element()`, `paint()`, `cross-fade()` and functions KeyUp does not know.
- `@font-face` names must start with `skin-`, for example `font-family: "skin-title"`.
- Variables that start with `--safe-` or `--toast-`.

### Where it applies

Never on settings, sign-in, setup and joining a room, nor in dialogs, menus and notifications. They always use each person's own colours, so a skin can always be switched off.

If a skin makes a page unusable: press **Ctrl + F9** to switch it off in this tab and again to switch it on, or add `?skin=off` to the address, or open `/settings/skins`.

## An example

```css
@font-face { font-family: "skin-title"; src: url(fonts/title.woff2); }

:root { --bg: #140c14; --ink-2: rgb(255 226 238 / .8); --fill-2: rgb(255 170 205 / .18); }

[data-skin="song-title"], [data-skin="stage-song"] b { font-family: "skin-title", serif; }
[data-skin="button"][data-variant="primary"] { background: linear-gradient(90deg, #ff9fc2, #ffc3d8); color: #3a0d22; }

/* One petal falls over the result. */
[data-skin="stage"][data-phase="result"]::after {
  content: ""; position: fixed; left: 62%; top: -8%; width: 40px; height: 40px; pointer-events: none;
  background: url(images/petal.png) center / contain no-repeat; animation: fall 11s linear infinite;
}
@keyframes fall { to { transform: translate(-46vw, 120vh) rotate(600deg); } }
@media (prefers-reduced-motion: reduce) { [data-skin="stage"]::after { display: none; } }
```

- Test at 1920 × 1080 and on a phone, and with long song titles.
- Keep text readable: dark backgrounds, light text. Big blurs and many moving things cost speed while people sing.
- Sounds never play while somebody sings, because the microphones would pick them up.
