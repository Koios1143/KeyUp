/** Articles for people who search for a problem rather than for KeyUp. Same address in both languages. */
export type Text = {
  /** Title in search results. */
  search: string;
  about: string;
  title: string;
  lead: string;
  /** Name in lists of links. */
  short: string;
  body: string;
};
export type Guide = { slug: string; date: string; en: Text; zh: Text };

const REPO = 'https://github.com/owenliu0924/KeyUp',
  table = (head: string[], rows: string[][]) =>
    `<div class="${head.length > 3 ? 'wide' : 'few'}"${head.length > 3 ? ' tabindex="0"' : ''}><table><thead><tr>${head.map((h) => `<th scope="col">${h}</th>`).join('')}</tr></thead><tbody>${rows
      .map(
        ([a, ...r]) =>
          `<tr><th scope="row">${a}</th>${r.map((x) => `<td>${x}</td>`).join('')}</tr>`,
      )
      .join('')}</tbody></table></div>`,
  link = (url: string, name: string) => `<a href="${url}">${name}</a>`;

const NIGHTINGALE = link('https://github.com/rzru/nightingale', 'Nightingale'),
  ULTRASTAR = link('https://usdx.eu/', 'UltraStar Deluxe'),
  PIKARAOKE = link('https://github.com/vicwomg/pikaraoke', 'PiKaraoke'),
  OPENKJ = link('https://openkj.org/', 'OpenKJ');

export const GUIDES: Guide[] = [
  {
    slug: 'make-karaoke',
    date: '2026-12-28',
    en: {
      search: 'How to turn any song into karaoke for free - KeyUp',
      about:
        'Make a karaoke version of any song: remove the vocals, time the lyrics and add a pitch guide. Three ways compared, and a step by step guide with free software.',
      title: 'How to turn any song into karaoke',
      lead: 'A karaoke version needs music without the singer, and lyrics that move with it. To be scored, it also needs the melody. You can make all of that from an ordinary recording.',
      short: 'Turn any song into karaoke',
      body: `<h2>Three ways to get there</h2>
${table(
  ['Way', 'Good for', 'What to expect'],
  [
    [
      'Find a ready-made version',
      'Well-known songs',
      'Fastest. Less known songs often have none, and the key and arrangement may differ from the original.',
    ],
    [
      'Audio editor, such as Audacity',
      'Removing vocals from one song',
      'The classic vocal reduction effect removes what sits in the middle of the stereo picture, so bass and drums can suffer. Lyrics are a separate job.',
    ],
    [
      'Separation with a machine learning model',
      'Any song you have',
      'Cleanest result. Websites do it after you upload the song; programs such as KeyUp do it on your own computer and handle the lyrics too.',
    ],
  ],
)}
<h2>Step by step with KeyUp</h2>
<ol>
<li><b>Install it.</b> ${link(`${REPO}/releases/latest`, 'Download KeyUp')} for Windows, macOS or Linux. It is free and open source. The first start shows every model it will download, with its size.</li>
<li><b>Add a song.</b> Paste a link or choose an audio or video file from your computer.</li>
<li><b>Wait for the vocals to be removed.</b> KeyUp separates the lead voice, the backing vocals and the music. You can sing as soon as this is done.</li>
<li><b>Let it find the lyrics.</b> Lyrics from the web are compared with what is really sung. If nothing matches, the song is transcribed instead. Then every word is timed.</li>
<li><b>Sing.</b> The pitch guide follows the lead voice, and every line gets a score with a reason.</li>
</ol>
<p>A computer without a graphics card works, but it is slow: removing the vocals takes about three times the length of the song on eight cores. An NVIDIA card with 8 GB or more is recommended.</p>
<h2>When the result is not right</h2>
<ul>
<li><b>The lyrics are from another version.</b> Choose a different match from the queue or from the stage, or paste your own.</li>
<li><b>One line comes too early or too late.</b> Move it in the editor. Words and notes can be corrected there as well.</li>
<li><b>You still hear a little of the singer.</b> Songs with many stacked voices, live recordings and heavy effects are hard for every model. Use the best preset your graphics card can run.</li>
<li><b>The key is too high.</b> Change the key on the stage. The scoring follows it.</li>
</ul>
<h2>Is it legal?</h2>
<p>That depends on where you live and what you do with it. You need the right to use the song and its lyrics, and singing in public usually needs a license. The terms of video sites may also forbid downloading. This is not legal advice.</p>`,
    },
    zh: {
      search: '怎麼把任何歌變成卡拉OK：免費去人聲、對歌詞 - KeyUp',
      about:
        '把一首歌做成卡拉OK伴唱：去除人聲、歌詞逐字對時、加上音高線。比較三種做法，並用免費軟體一步一步完成。',
      title: '怎麼把任何一首歌變成卡拉OK',
      lead: '卡拉OK需要沒有歌手聲音的伴奏，和跟著音樂走的歌詞；想評分的話，還需要旋律的音高。這些都能從一般的歌曲錄音做出來。',
      short: '把任何歌變成卡拉OK',
      body: `<h2>三種做法</h2>
${table(
  ['做法', '適合', '結果'],
  [
    ['找現成的伴唱版', '熱門歌曲', '最快。比較冷門的歌常常找不到，Key 和編曲也可能和原曲不同。'],
    [
      '用 Audacity 這類音訊編輯軟體',
      '只想去掉一首歌的人聲',
      '傳統的去人聲效果會消掉左右聲道中間的聲音，貝斯和鼓也可能一起變弱。歌詞要另外處理。',
    ],
    [
      '用機器學習模型分離',
      '手上的任何一首歌',
      '最乾淨。有些網站可以上傳歌曲處理；KeyUp 這類軟體則在自己的電腦上完成，連歌詞一起做好。',
    ],
  ],
)}
<h2>用 KeyUp 一步一步做</h2>
<ol>
<li><b>安裝。</b>${link(`${REPO}/releases/latest`, '下載 KeyUp')}，支援 Windows、macOS 和 Linux，免費且開放原始碼。第一次啟動會先列出要下載的模型和大小。</li>
<li><b>加入歌曲。</b>貼上連結，或選擇電腦裡的音檔、影片檔。</li>
<li><b>等待去除人聲。</b>KeyUp 會分開主唱、和聲與伴奏。這一步完成就能開始唱。</li>
<li><b>自動找歌詞。</b>網路上找到的歌詞會和實際唱的內容比對，都對不上時改用聽寫，接著逐字對時。</li>
<li><b>開始唱。</b>音高線跟著主唱走，每一句都有分數和原因。</li>
</ol>
<p>沒有顯示卡也能用，只是比較慢：八核心的處理器去除人聲，大約要歌曲長度的三倍時間。建議使用 8 GB 以上的 NVIDIA 顯示卡。</p>
<h2>結果不對時怎麼辦</h2>
<ul>
<li><b>歌詞是別的版本。</b>在佇列或舞台上換成另一份，也可以自己貼上。</li>
<li><b>某一句太早或太晚。</b>在編輯器裡移動那一句，字和音高也能在這裡修正。</li>
<li><b>還聽得到一點歌手的聲音。</b>和聲很多、現場錄音或效果很重的歌，對任何模型都比較難。請用顯示卡跑得動的最好等級。</li>
<li><b>Key 太高。</b>在舞台上直接調整，評分會跟著改。</li>
</ul>
<h2>這樣合法嗎？</h2>
<p>要看你所在的地方和用途。你需要有使用歌曲和歌詞的權利，公開演唱通常也要取得授權，影音網站的條款也可能禁止下載。以上不是法律建議。</p>`,
    },
  },
  {
    slug: 'open-source-karaoke-software',
    date: '2026-12-28',
    en: {
      search: 'Free and open-source karaoke software compared (2026)',
      about:
        'KeyUp, Nightingale, UltraStar Deluxe, PiKaraoke and OpenKJ side by side: where the songs come from, scoring, phones, systems and licenses.',
      title: 'Free and open-source karaoke software compared',
      lead: 'These five programs do quite different things. The first question is where your songs come from. This page is written by the maker of KeyUp, so check the other projects for yourself as well.',
      short: 'Open-source karaoke software compared',
      body: `${table(
        ['Program', 'Songs', 'Scoring', 'Phones', 'Systems', 'Latest release', 'License'],
        [
          [
            'KeyUp',
            'Any song, from a link, a file, Jellyfin, Navidrome or Plex. Removes vocals, finds and times lyrics',
            'Pitch, for every line',
            'Request songs, control the stage, use as a microphone',
            'Windows, Linux, Docker; macOS is untested',
            '0.3.4<br>December 2026',
            'MIT or Apache-2.0',
          ],
          [
            NIGHTINGALE,
            'Your own library: folders, Plex, Jellyfin, Navidrome. Removes vocals, finds and times lyrics',
            'Pitch, two to four players in one room',
            'Queue and playback, on the same network',
            'Windows, macOS, Linux, Docker',
            '1.5.0<br>December 2026',
            'GPL-3.0',
          ],
          [
            ULTRASTAR,
            'Song files prepared for UltraStar',
            'Pitch and rhythm, up to six players',
            'Not mentioned',
            'Windows, macOS, Linux',
            '2026.12.1<br>December 2026',
            'GPL-2.0',
          ],
          [
            PIKARAOKE,
            'YouTube and your own files, played as they are',
            'Random, for fun',
            'Search and queue songs',
            'Windows, macOS, Linux, Raspberry Pi',
            '1.23.0<br>August 2026',
            'No license file found',
          ],
          [
            OPENKJ,
            'MP3+G and video files you already have',
            'None',
            'Requests, through a separate server',
            'Windows, macOS, Linux',
            '2.0.8<br>September 2021',
            'GPL-3.0',
          ],
        ],
      )}
<p class="note">Checked on 28 December 2026 in the documentation of each project.</p>
<h2>Which one to choose</h2>
<ul>
<li><b>You want to sing songs that have no karaoke version:</b> KeyUp or Nightingale. Both remove the vocals on your own computer.</li>
<li><b>Your music is already on Plex, Jellyfin or Navidrome:</b> both Nightingale and KeyUp can import from them. Nightingale is older and more widely used, and KeyUp has not been tried with a real Plex server yet.</li>
<li><b>You want to sing with friends in other places:</b> KeyUp has online rooms where everyone sings the same song at the same time with a live ranking.</li>
<li><b>You sing in Mandarin, Cantonese, Taiwanese, Japanese or Korean:</b> KeyUp shows readings such as pinyin, jyutping, Tâi-lô and furigana.</li>
<li><b>You like a game with hand-made songs:</b> UltraStar Deluxe, which has a large community around its song format.</li>
<li><b>You have a Raspberry Pi and karaoke videos are enough:</b> PiKaraoke is light and quick to set up.</li>
<li><b>You host karaoke nights in a bar with a CD+G collection:</b> OpenKJ keeps the rotation of singers.</li>
</ul>
<h2>What KeyUp is not good at yet</h2>
<p>KeyUp was first released in December 2026. It has only been sung with on one Windows PC and one Arch Linux laptop. Nobody has tried it on a real Mac, on a NAS or with a real Plex server yet. Preparing songs is slow without an NVIDIA graphics card or a Mac with Apple silicon.</p>`,
    },
    zh: {
      search: '免費開源卡拉OK軟體比較（2026）：五套怎麼選 - KeyUp',
      about:
        '比較 KeyUp、Nightingale、UltraStar Deluxe、PiKaraoke 和 OpenKJ：歌曲從哪裡來、會不會評分、手機點歌、支援的系統與授權。',
      title: '免費開源的卡拉OK軟體比較',
      lead: '這五套軟體做的事差很多，先看你的歌從哪裡來。這一頁由 KeyUp 的作者撰寫，其他軟體也請自己看過再決定。',
      short: '開源卡拉OK軟體比較',
      body: `${table(
        ['軟體', '歌曲來源', '評分', '手機', '系統', '最新版本', '授權'],
        [
          [
            'KeyUp',
            '任何歌，用連結、檔案，或 Jellyfin、Navidrome、Plex。會去人聲、找歌詞並對時',
            '依音高，逐句評分',
            '點歌、控制舞台、當麥克風',
            'Windows、Linux、Docker；macOS 尚未測試',
            '0.3.4<br>2026 年 12 月',
            'MIT 或 Apache-2.0',
          ],
          [
            NIGHTINGALE,
            '自己的音樂庫：資料夾、Plex、Jellyfin、Navidrome。會去人聲、找歌詞並對時',
            '依音高，現場二到四人',
            '同一個網路內可管理佇列與播放',
            'Windows、macOS、Linux、Docker',
            '1.5.0<br>2026 年 12 月',
            'GPL-3.0',
          ],
          [
            ULTRASTAR,
            '為 UltraStar 製作的歌曲檔',
            '依音高與節奏，最多六人',
            '說明中沒有提到',
            'Windows、macOS、Linux',
            '2026.12.1<br>2026 年 12 月',
            'GPL-2.0',
          ],
          [
            PIKARAOKE,
            'YouTube 和自己的檔案，直接播放',
            '隨機，純娛樂',
            '搜尋與點歌',
            'Windows、macOS、Linux、樹莓派',
            '1.23.0<br>2026 年 8 月',
            '找不到授權檔',
          ],
          [
            OPENKJ,
            '已經有的 MP3+G 與影片檔',
            '無',
            '點歌，需要另外的伺服器',
            'Windows、macOS、Linux',
            '2.0.8<br>2021 年 9 月',
            'GPL-3.0',
          ],
        ],
      )}
<p class="note">2026 年 12 月 28 日依各專案的說明整理。</p>
<h2>怎麼選</h2>
<ul>
<li><b>想唱的歌沒有伴唱版：</b>選 KeyUp 或 Nightingale，兩套都在自己的電腦上去除人聲。</li>
<li><b>音樂已經放在 Plex、Jellyfin 或 Navidrome：</b>Nightingale 和 KeyUp 都可以從裡面匯入。Nightingale 比較早推出、使用的人更多；KeyUp 還沒有在真實的 Plex 伺服器上試過。</li>
<li><b>想和不在現場的朋友一起唱：</b>KeyUp 有線上房間，大家同時唱同一首，並顯示即時排名。</li>
<li><b>唱華語、粵語、台語、日文或韓文：</b>KeyUp 會標注音、拼音、粵拼、台羅或假名。</li>
<li><b>喜歡玩家手工製作的歌曲和遊戲感：</b>選 UltraStar Deluxe，它的歌曲格式有很大的社群。</li>
<li><b>有樹莓派，播放伴唱影片就夠：</b>PiKaraoke 很輕巧，架設也快。</li>
<li><b>在店裡主持卡拉OK，手上有 CD+G 收藏：</b>OpenKJ 可以管理歌手的輪唱順序。</li>
</ul>
<h2>KeyUp 目前的不足</h2>
<p>KeyUp 在 2026 年 12 月才推出，只在一台 Windows 電腦和一台 Arch Linux 筆電上唱過，還沒有在真實的 Mac、NAS 和 Plex 伺服器上試過。沒有 NVIDIA 顯示卡或 Apple 晶片的 Mac 時，準備歌曲會很慢。</p>`,
    },
  },
  {
    slug: 'karaoke-at-home',
    date: '2026-12-28',
    en: {
      search: 'Karaoke at home with a PC, a TV and your phone - KeyUp',
      about:
        'How to set up karaoke at home: connect the TV, speakers and microphones, get rid of delay and howling, and let guests request songs from their phones.',
      title: 'Set up karaoke at home with a computer, a TV and phones',
      lead: 'You do not need a karaoke machine. A computer, a screen, speakers and one microphone are enough. Most trouble comes from delay and howling, and both can be avoided.',
      short: 'Karaoke at home with a TV and phones',
      body: `<h2>What you need</h2>
<ul>
<li><b>A computer.</b> For KeyUp, 8 GB of memory is the minimum and 16 GB is recommended.</li>
<li><b>A TV or projector,</b> connected with HDMI.</li>
<li><b>Speakers with a cable.</b> The TV's own speakers work for a start.</li>
<li><b>A wired microphone.</b> A USB microphone is the simplest. Two people who want separate scores need two microphones.</li>
</ul>
<h2>Connect it</h2>
<ol>
<li>Connect the TV and the speakers to the computer, then start the karaoke program in full screen on the TV.</li>
<li>Choose the speakers and the microphone in the program, not only in the system settings.</li>
<li>Set the volume of the TV and of the system once, then leave them. Change the balance of music and voice in one place only.</li>
</ol>
<h2>Get rid of delay</h2>
<p>Bluetooth headphones and speakers are too late for singing, so use cables. Many TVs also delay the picture or the sound; a game mode, if yours has one, makes this shorter. In KeyUp, choose "Calibrate" under Settings, "Audio". Lyrics and scoring then follow the measured time.</p>
<h2>Stop the howling</h2>
<p>Howling starts when the microphone hears itself from the speakers. Stand behind the speakers, point the microphone away from them, and turn the voice down before you turn the music down. KeyUp also suppresses howling and removes the music that the microphone picks up.</p>
<h2>Let guests request songs from their phones</h2>
<p>In KeyUp, guests scan the QR code on the screen. They need no app and no account, and the phone also works as a remote control. The phone has to be in the same Wi-Fi as the computer, not in the guest network of the router.</p>
<h2>If you already have a karaoke amplifier</h2>
<p>Let the amplifier play the voices and let the computer play only music and video.</p>
${table(
  ['Connection', 'Scoring'],
  [
    ['Every microphone goes to the computer on its own channel', 'Each singer gets a score'],
    [
      'The amplifier sends all microphones to the computer as one signal',
      'Fine for one singer; two or more share a score',
    ],
    ['Only HDMI or a cable to the amplifier', 'None, but everything else works'],
  ],
)}
<p class="note">KeyUp's sound processing was measured with recordings and simulated rooms. It has not been tested with real amplifiers yet. The ${link(`${REPO}/blob/main/docs/INSTALL.md#amplifiers-and-karaoke-rooms`, 'install guide')} has the details.</p>`,
    },
    zh: {
      search: '在家唱卡拉OK：電腦接電視、麥克風、手機點歌 - KeyUp',
      about:
        '在家唱卡拉OK的完整設定：電腦怎麼接電視、喇叭和麥克風，怎麼解決聲音延遲和嘯叫，以及怎麼讓朋友用手機點歌。',
      title: '在家唱卡拉OK：電腦、電視、麥克風和手機點歌',
      lead: '不用買點歌機。一台電腦、一個螢幕、喇叭和一支麥克風就夠了。最常遇到的是延遲和嘯叫，這兩個都能避免。',
      short: '用電腦、電視和手機在家唱',
      body: `<h2>需要準備什麼</h2>
<ul>
<li><b>電腦。</b>使用 KeyUp 至少要 8 GB 記憶體，建議 16 GB。</li>
<li><b>電視或投影機，</b>用 HDMI 連接。</li>
<li><b>有線喇叭。</b>一開始用電視本身的喇叭也可以。</li>
<li><b>有線麥克風。</b>USB 麥克風最簡單。兩個人想要各自的分數，就需要兩支。</li>
</ul>
<h2>怎麼接</h2>
<ol>
<li>把電視和喇叭接上電腦，再讓卡拉OK軟體在電視上全螢幕顯示。</li>
<li>在軟體裡選好喇叭和麥克風，不要只改系統設定。</li>
<li>電視和系統的音量調好一次就固定，音樂和人聲的比例只在一個地方調整。</li>
</ol>
<h2>解決延遲</h2>
<p>藍牙耳機和藍牙喇叭的延遲太高，不適合唱歌，請用線連接。很多電視也會讓畫面或聲音變慢，有遊戲模式的話開啟會改善。在 KeyUp 的設定 →「音訊」按「自動校正」，歌詞和評分就會跟著測到的時間調整。</p>
<h2>避免嘯叫</h2>
<p>麥克風收到自己從喇叭出來的聲音，就會嘯叫。人站在喇叭後方，麥克風不要對著喇叭；還是會叫時，先降低人聲，再降低音樂。KeyUp 也會抑制嘯叫，並消除麥克風收到的伴奏。</p>
<h2>讓朋友用手機點歌</h2>
<p>在 KeyUp 掃描畫面上的 QR 碼就能點歌，不用安裝也不用帳號，手機還能當遙控器。手機要和電腦在同一個 Wi-Fi，不能連到路由器的訪客網路。</p>
<h2>已經有卡拉OK擴大機</h2>
<p>人聲交給擴大機播放，電腦只負責音樂和影片。</p>
${table(
  ['接法', '評分'],
  [
    ['每支麥克風各用一個聲道進電腦', '每個人有自己的分數'],
    ['擴大機把所有麥克風混成一路送進電腦', '一個人唱沒問題，兩人以上是同一個分數'],
    ['電腦只用 HDMI 或音源線接到擴大機', '沒有評分，其他功能都能用'],
  ],
)}
<p class="note">KeyUp 的音訊處理是用錄音和模擬的空間測量，還沒有接過真的擴大機。細節請看${link(`${REPO}/blob/main/docs/INSTALL.zh-TW.md`, '安裝說明')}。</p>`,
    },
  },
];

/** Questions under the download, as [question, answer]. */
export const FAQ: Record<'en' | 'zh', [string, string][]> = {
  en: [
    [
      'Is KeyUp really free?',
      'Yes. The program is open source under MIT or Apache-2.0, with no ads and no subscription. The models are separate downloads with their own licenses, and some do not allow commercial use.',
    ],
    [
      'Can it make karaoke from any song?',
      'From any song you can find as a link or have as a file. Mandarin, Cantonese, Taiwanese, Japanese, Korean and English have word-by-word lyrics. Songs with many stacked voices and live recordings are harder to separate.',
    ],
    [
      'Do I need a graphics card?',
      'No. Without one, removing the vocals takes about three times the length of the song on eight cores. With an NVIDIA card it is much faster. Singing itself needs no graphics card.',
    ],
    [
      'Are my songs or my voice uploaded?',
      'No. Separation, lyrics timing, scoring and recording happen on your computer. KeyUp goes online to search, to download and to check for updates. Only an online room that you open yourself sends songs and voices to the people in it.',
    ],
    [
      'Can guests request songs from their phones?',
      'Yes. They scan the QR code on the screen and need no app and no account. The phone can also control the stage.',
    ],
    [
      'Can I sing with friends who live somewhere else?',
      'Yes. Send them an invite link. They open it in a browser and sing the same song at the same time, with a live ranking.',
    ],
  ],
  zh: [
    [
      'KeyUp 真的免費嗎？',
      '是。程式以 MIT 或 Apache-2.0 授權開放原始碼，沒有廣告，也沒有訂閱。模型要另外下載，各有自己的授權，部分不能商用。',
    ],
    [
      '任何歌都能做成卡拉OK嗎？',
      '只要找得到連結或手上有檔案就可以。華語、粵語、台語、日文、韓文和英文支援逐字歌詞。和聲很多的歌和現場錄音比較難分乾淨。',
    ],
    [
      '一定要有顯示卡嗎？',
      '不用。沒有顯示卡時，八核心的處理器去除人聲大約要歌曲長度的三倍時間；有 NVIDIA 顯示卡會快很多。演唱本身不需要顯示卡。',
    ],
    [
      '我的歌或聲音會被上傳嗎？',
      '不會。去人聲、歌詞對時、評分和錄音都在你的電腦上完成。KeyUp 只有在搜尋、下載和檢查更新時才會連上網路。只有你自己開啟線上房間時，歌曲和歌聲才會傳給房間裡的人。',
    ],
    [
      '朋友可以用手機點歌嗎？',
      '可以。掃描畫面上的 QR 碼就能點歌，不用安裝也不用帳號，手機也能當遙控器。',
    ],
    [
      '可以和住在別的地方的朋友一起唱嗎？',
      '可以。傳送邀請連結，朋友用瀏覽器開啟，就能同時唱同一首歌，並看到即時排名。',
    ],
  ],
};
