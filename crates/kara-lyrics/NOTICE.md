# Third-party notices for kara-lyrics

## Code ported or used as reference

- **Unilyric / lyrics_helper_rs** (https://github.com/apoint123/Unilyric) – MIT, Copyright (c) 2025 UniLyric.
  Tables and structure of the QRC cipher in `src/providers/crypto.rs`. Its own credits: Brad Conte's
  DES implementation, SuJiKiNen/LyricDecoder, and the qmc-decode project.
- **Lyricify-Lyrics-Helper** (https://github.com/WXRIW/Lyricify-Lyrics-Helper) – Apache-2.0,
  Copyright WXRIW. Reference for the KRC key and endpoint parameters.

MIT license text for Unilyric:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
> associated documentation files (the "Software"), to deal in the Software without restriction,
> including without limitation the rights to use, copy, modify, merge, publish, distribute,
> sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions: The above copyright notice and this
> permission notice shall be included in all copies or substantial portions of the Software.
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
> NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
> DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
> OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

Apache-2.0 text: https://www.apache.org/licenses/LICENSE-2.0

## Embedded data (`data/*.bin`, built by `tools/build_data.py`)

| File | Source | License |
| --- | --- | --- |
| `zh.bin` | mozillazg/pinyin-data and phrase-pinyin-data | MIT, Copyright (c) mozillazg |
| `yue.bin` | rime-cantonese (CanCLID) – **attribution required** | CC BY 4.0; converted to a compact table |
| `nan.bin` | iTaigi word list via ChhoeTaigi | CC0 1.0 |
| `ja.bin`, readings of single characters | Unicode Unihan database | Unicode License v3 |

The Japanese analyser is lindera (MIT) with the IPADIC dictionary (NAIST IPADIC license, notice
required in distributions). The optional `embed-ja-unidic` feature uses lindera-unidic's
unidic-mecab 2.1.2 data; see `lindera-unidic/NOTICE.txt` for the UniDic Consortium notice.
Chinese script conversion is ferrous-opencc (Apache-2.0) with OpenCC data.

## Online sources

LRCLIB and the AMLL TTML database (CC0 1.0) are open services. NetEase, QQ Music and Kugou are
reached through undocumented public endpoints; the lyrics belong to their owners and are only
fetched on request.
