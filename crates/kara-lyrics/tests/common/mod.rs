//! Test songs and a fake speech recogniser. All lyrics here were written for this project;
//! none is taken from an existing song.
#![allow(dead_code)]

use kara_core::Lang;
use kara_lyrics::{HeardSegment, HeardToken, RawLine, RawLyrics, SyncLevel};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() >> 16) as usize % n.max(1)
    }
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn pick<'a, T: ?Sized>(&mut self, v: &[&'a T]) -> &'a T {
        v[self.below(v.len())]
    }
}

const ZH: &[&str] = &[
    "巷口的麵攤冒著白煙\n你騎著單車停在我面前\n書包裡藏著半塊橡皮\n說要還我去年的夏天\n\n車站廣播念錯了站名\n我們笑著錯過那班車\n鐵軌一直伸到看不見\n像誰沒說完的故事\n\n如果明天還有太陽\n就把今天折成紙船\n放進門前那條小河\n讓它替我們去遠方\n\n後來麵攤換了招牌\n單車生鏽靠在牆邊\n我在抽屜找到橡皮\n背面寫著你的名字\n\n如果明天還有太陽\n就把今天折成紙船\n放進門前那條小河\n讓它替我們去遠方",
    "凌晨三點冰箱嗡嗡作響\n一杯冷水照出兩種模樣\n樓上的鋼琴反覆同一段\n彈琴的人大概也在失眠\n\n我把鬧鐘往後撥了十分\n想騙過這個不肯停的城\n電梯停在沒有人的樓層\n門開了又關 沒有回聲\n\n別問我為什麼不關燈\n黑暗裡聲音會變得更沉\n我只是還沒準備好承認\n這房間少了一個人\n\n外送的袋子掛在門把上\n筷子總是習慣拿兩雙\n別問我為什麼不關燈\n黑暗裡聲音會變得更沉\n我只是還沒準備好承認\n這房間少了一個人",
    "爺爺的收音機只收得到一個台\n雜音裡唱著他年輕的時代\n他說那年港口停滿了船\n每一盞燈都有人在等待\n\n海風把帽子吹得好遠\n他追著跑過整條堤岸\n撿到帽子也撿到她的傘\n從此雨天不再難捱\n\n轉一轉 那個生鏽的旋鈕\n讓老歌再走一次碼頭\n轉一轉 把時間往回調\n他和她還在傘下漫遊\n\n我學會了那首歌的調\n卻忘了問歌詞寫的是誰\n轉一轉 那個生鏽的旋鈕\n讓老歌再走一次碼頭",
];
const YUE: &[&str] = &[
    "落雨嗰晚你冇帶遮\n企喺街角食緊魚蛋\n我行過去唔敢出聲\n淨係識得望住對鞋\n\n巴士遲咗成個鐘頭\n你話不如行路返去\n霓虹燈照到塊面紅\n原來唔係因為凍\n\n慢慢行 慢慢講\n條路愈長就愈好\n慢慢行 慢慢講\n聽日點樣都唔重要\n\n而家街角起咗商場\n魚蛋檔都搬咗去邊\n我仲記得嗰晚落雨\n同你一齊濕晒身\n慢慢行 慢慢講\n條路愈長就愈好",
    "阿媽喺廚房煲緊湯\n電視播住舊嘅劇集\n細佬又同我爭遙控\n屋企細到冇位轉身\n\n當時成日想搬出去\n搵間屋望到個海\n今日望住成個海港\n先知屋企嘅湯最暖\n\n幾時返嚟食飯呀\n電話嗰頭佢問我\n我話今個禮拜得閒\n其實每日都掛住佢\n\n個鑊用到甩晒漆\n佢都唔捨得換新\n幾時返嚟食飯呀\n電話嗰頭佢問我",
];
const JA: &[&str] = &[
    "始発の電車に揺られながら\n君にもらった手紙を開く\nインクの滲んだ最後の行だけ\n何度読んでもわからない\n\n窓の外には知らない街が\n朝の色に染まっていく\n言えなかった言葉たちが\nレールの音に消えてゆく\n\n走れ 走れ 海の見える駅まで\n間に合わなくても構わない\n走れ 走れ この胸が覚えている\n君の歩幅を追いかけて\n\n改札口で振り返っても\n誰もいないと知っているのに\n走れ 走れ 海の見える駅まで\n間に合わなくても構わない",
    "台所の隅で眠る猫が\n夢の中で魚を追いかける\n僕は冷めた珈琲を飲んで\n書きかけの歌を消していた\n\n屋根を叩く雨の音は\n下手な太鼓みたいで笑える\n君がいたら踊り出すかな\n靴下のまま床の上で\n\nくるくる回れ 小さな部屋で\n世界で一番狭い舞台だ\n拍手はいらない 猫が起きるから\n静かに静かに踊ろう\n\n傘を忘れた君がきっと\nずぶ濡れで帰ってくる頃\nくるくる回れ 小さな部屋で\n世界で一番狭い舞台だ",
    "屋上で見つけた古い望遠鏡\n錆びたネジを二人で回した\n土星の輪っかを見つけた夜は\n宿題のことも忘れていた\n\n大人になったら船を作って\nあの光まで行こうと言った\n指切りをした小指の先が\n今でも少し熱いんだ\n\n星屑ひとつ ポケットに入れて\n眠れない夜は取り出してみる\n星屑ひとつ 君も持っているなら\n同じ空で繋がっている",
];
const EN: &[&str] = &[
    "The kettle sings at half past five\nYour coat still hangs behind the door\nI count the buttons left on it\nThere used to be one more\n\nThe neighbor's radio plays too loud\nA weather man who's always wrong\nHe promised sunshine yesterday\nIt rained the whole day long\n\nSo leave the porch light burning low\nThe moths will keep it company\nAnd if you ever lose the road\nIt points from there to me\n\nI patched the roof with borrowed nails\nI taught the dog to sleep inside\nI told the postman you had gone\nI think he knew I lied\n\nSo leave the porch light burning low\nThe moths will keep it company\nAnd if you ever lose the road\nIt points from there to me",
    "We painted numbers on a cardboard box\nAnd called it a machine for time\nYou set the dial to ninety-three\nI set it back to nine\n\nThe carpet was an ocean then\nThe sofa was a sinking ship\nYou saved me with a wooden spoon\nAnd never lost your grip\n\nThree two one and here we go again\nThrough the closet to the moon\nThree two one don't let your mother in\nShe'll make us land too soon\n\nNow boxes hold the things you own\nAll taped and labeled by the stairs\nI climbed in one to say goodbye\nAnd found you waiting there\n\nThree two one and here we go again\nThrough the closet to the moon",
    "Captain of a paper fleet\nPuddles deep around my feet\nEvery gutter is a river\nEvery river finds the sea\n\nMama yells the soup is cold\nI have pirates to unfold\nSilver foil makes a cannon\nBottle caps are Spanish gold\n\nSail on little newspaper boat\nThe headlines keep you barely afloat\nSail on little newspaper boat\nTomorrow's news is all she wrote",
];
const KO: &[&str] = &[
    "골목 끝 작은 빵집에서\n너는 늘 같은 빵을 골랐지\n주머니 속 동전을 세며\n하나는 나에게 건네줬어\n\n비가 새는 버스 정류장\n우산 하나에 어깨 두 개\n젖은 운동화를 보면서\n우리는 한참을 웃었지\n\n돌아갈 수 있다면 그 골목으로\n식은 빵이라도 좋을 텐데\n돌아갈 수 있다면 그 버스를\n일부러 한 번 더 놓칠 텐데\n\n이제는 불 꺼진 빵집 앞에\n새로 생긴 카페의 음악\n돌아갈 수 있다면 그 골목으로\n식은 빵이라도 좋을 텐데",
    "할머니의 재봉틀 소리에\n낮잠이 들던 마루 위에서\n단추를 모아 별자리 만들고\n실로 은하수를 그렸었네\n\n바늘에 찔린 손가락 끝을\n호 하고 불어주던 그 입김\n아프지 않다고 거짓말하면\n사탕 하나를 쥐여주셨지\n\n드르륵 드르륵 기억을 꿰매면\n해진 하루도 새 옷이 되네\n드르륵 드르륵 멈추지 말아요\n아직 소매가 짧은 나예요",
];

/// Everyday words; generated songs draw on them, so unrelated songs share vocabulary.
const ZH_W: &str = "天空 大海 星星 月光 雨水 眼淚 微笑 回憶 時間 城市 街道 夜晚 清晨 春天 夏天 秋天 冬天 花朵 風景 故事 夢想 心跳 呼吸 擁抱 離開 回來 等待 尋找 忘記 想念 孤單 快樂 悲傷 溫柔 沉默 聲音 影子 窗邊 角落 遠方 腳步 路口 燈光 照片 信箋 翅膀 飛翔 墜落 燃燒 熄滅 相信 懷疑 承諾 謊言 永遠 瞬間 昨天 今天 明天 世界 我們 你們 他們 自己 朋友 陌生 熟悉 安靜 喧鬧 寒冷 溫暖 顏色 旋律 節奏 舞蹈 歌唱 旅行 船隻 島嶼 沙灘 森林 山谷 河流 橋樑 車站 月台 行李 地圖 方向 迷路 出口 入口 鑰匙 房間 鏡子 日記 咖啡 音樂 電影 結局 開始 繼續 停止 慢慢 輕輕 悄悄 突然 終於 還是 已經 不再 也許 如果 因為 所以 但是 只要 還有 沒有 不要 想要 需要 看見 聽見 走過 經過 留下 帶走 放開 握緊 勇敢 害怕";
const YUE_W: &str = "天空 個海 星星 落雨 眼淚 記得 時間 條街 夜晚 朝早 春天 夏天 花開 故事 個夢 心跳 攬住 離開 返嚟 等緊 搵你 唔記得 掛住 孤單 開心 傷心 溫柔 冇聲 個影 窗邊 街角 遠方 行過 路口 盞燈 張相 封信 飛走 相信 應承 呃人 永遠 一刻 尋日 今日 聽日 世界 我哋 你哋 佢哋 自己 朋友 安靜 好凍 好暖 首歌 跳舞 唱歌 坐船 個島 沙灘 座山 架車 月台 行李 地圖 迷路 門口 鎖匙 間房 塊鏡 杯茶 齣戲 結局 開始 繼續 停低 慢慢 靜靜 忽然 終於 仲係 已經 唔再 可能 如果 因為 所以 不過 只要 仲有 冇咗 唔好 想要 需要 睇見 聽到 留低 帶走 放手 捉緊 大膽 好驚";
const JA_W: &str = "空を 海が 星の 月に 雨は 涙を 笑顔が 記憶の 時間を 街で 夜が 朝に 春の 夏を 秋が 冬に 花を 景色が 物語 夢を 鼓動が 息を 抱いて 離れて 帰ろう 待っている 探して 忘れて 会いたい 寂しくて 嬉しくて 悲しみ 優しさ 沈黙の 声が 影を 窓辺で 遠くへ 足音 灯りが 写真を 手紙に 翼で 飛んで 落ちて 燃えて 信じて 約束を 嘘も 永遠に 瞬間を 昨日の 今日も 明日へ 世界が 僕らは 君と 誰かの 友達 静かに 冷たい 暖かい 色の 旋律 踊ろう 歌おう 旅に 船が 島へ 砂浜 森を 谷間 川を 橋の 駅で 荷物を 地図も 迷って 出口 鍵を 部屋の 鏡に 日記 音楽 終わり 始まり 続いて 止まった ゆっくり そっと 突然 まだ もう きっと もしも だから だけど 見つめて 聞こえる 歩いた 残した 強く 怖くて";
const EN_W: &str = "sky ocean stars moonlight rain tears smile memory time city street midnight morning spring summer autumn winter flower story dream heartbeat breathe hold leave return waiting searching forget missing lonely happy sorrow gentle silence voice shadow window corner distance footsteps crossroad candle picture letter wings flying falling burning fading believe wonder promise liar forever moment yesterday today tomorrow world we you they myself friend stranger quiet thunder frozen warmer colour melody rhythm dancing singing travel vessel island sand forest valley river bridge station platform luggage map compass wander exit doorway key room mirror diary coffee music movie ending beginning carry stopping slowly softly sudden finally still already never maybe if because so but only and the a my your in on under over with without want need see hear walked passed kept taken open closed brave afraid";
const KO_W: &str = "하늘 바다 별빛 달빛 빗물 눈물 미소 기억 시간 도시 거리 한밤 아침 봄날 여름 가을 겨울 꽃잎 풍경 이야기 꿈을 심장 숨결 안아 떠나 돌아와 기다려 찾아 잊어 보고파 외로운 행복한 슬픔 다정한 침묵 목소리 그림자 창가 모퉁이 저멀리 발소리 갈림길 불빛 사진 편지 날개 날아 떨어져 타올라 믿어 약속 거짓말 영원히 순간 어제 오늘 내일 세상 우리 너와 누구 친구 조용히 차가운 따뜻한 색깔 멜로디 리듬 춤추며 노래해 여행 배를 섬으로 모래 숲속 골짜기 강물 다리 정거장 짐을 지도 헤매다 출구 열쇠 방안 거울 일기 커피 음악 영화 결말 시작 계속 멈춰 천천히 살며시 갑자기 마침내 아직 벌써 다시 아마 만약 그래서 하지만 오직 보여 들려 걸었던 지나친 남겨진 가져간 용감한 두려워";
/// Phrases found in thousands of songs.
const CLICHE: [&[&str]; 5] = [
    &["我愛你", "不要離開我", "我們在一起", "我好想你", "為什麼", "在我身邊"],
    &["我愛你", "唔好離開我", "我哋一齊", "我好掛住你", "點解", "喺我身邊"],
    &["愛してる", "ずっと一緒に", "君がいるから", "抱きしめたい", "忘れないで", "どうして"],
    &[
        "i love you",
        "baby don't go",
        "you and me",
        "all night long",
        "oh my baby",
        "never let you go",
    ],
    &["사랑해", "떠나지 마", "너와 나", "보고 싶어", "내 곁에 있어줘", "왜 그래"],
];

pub const LANGS: [Lang; 5] = [Lang::Zh, Lang::Yue, Lang::Ja, Lang::En, Lang::Ko];

fn index(lang: Lang) -> usize {
    LANGS.iter().position(|&l| l == lang).unwrap()
}
fn vocabulary(lang: Lang) -> Vec<&'static str> {
    [ZH_W, YUE_W, JA_W, EN_W, KO_W][index(lang)].split(' ').collect()
}

/// Lines per song, hand-written first, then generated ones.
pub fn texts(lang: Lang, generated: usize, seed: u64) -> Vec<Vec<String>> {
    let own: &[&str] = [ZH, YUE, JA, EN, KO][index(lang)];
    let mut out: Vec<Vec<String>> = own
        .iter()
        .map(|s| s.lines().filter(|l| !l.is_empty()).map(str::to_string).collect())
        .collect();
    let words = vocabulary(lang);
    let space = matches!(lang, Lang::En | Lang::Ko);
    for g in 0..generated {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15
            ^ (g as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03)
            ^ index(lang) as u64
            ^ seed.wrapping_mul(0xA24B_AED4_963E_E407));
        for _ in 0..8 {
            rng.next();
        }
        let line = |rng: &mut Rng| {
            let n = if lang == Lang::En { 5 + rng.below(4) } else { 3 + rng.below(3) };
            (0..n).map(|_| rng.pick(&words)).collect::<Vec<_>>().join(if space { " " } else { "" })
        };
        let mut chorus: Vec<String> = (0..4).map(|_| line(&mut rng)).collect();
        chorus[1] = rng.pick(CLICHE[index(lang)]).to_string();
        let mut song = Vec::new();
        for v in 0..3 {
            for _ in 0..6 {
                song.push(line(&mut rng));
            }
            if v == 1 {
                song.push(rng.pick(CLICHE[index(lang)]).to_string());
            }
            song.extend(chorus.iter().cloned());
        }
        out.push(song);
    }
    out
}

/// Units the way a singer spends time on them.
fn units(line: &str, lang: Lang) -> Vec<String> {
    if lang == Lang::En {
        line.split_whitespace().map(str::to_string).collect()
    } else {
        line.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_string()).collect()
    }
}

/// Gives a text line timing: 8 s intro, instrumental breaks, uneven syllables.
pub fn timed(lines: &[String], lang: Lang, seed: u64) -> RawLyrics {
    let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
    let mut t = 8000u32;
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let n = units(l, lang).len() as u32;
        let per = if lang == Lang::En { 330 } else { 260 } + rng.below(120) as u32;
        let end = t + n * per;
        out.push(RawLine::timed(l.clone(), t, Some(end)));
        t = end + 300 + rng.below(900) as u32 + if i % 8 == 7 { 7000 } else { 0 };
    }
    RawLyrics { lines: out, sync: SyncLevel::Line, lang: Some(lang), ..Default::default() }
}

#[derive(Clone, Copy)]
pub struct Asr {
    /// Unit error rate: half substitutions, a third deletions, the rest insertions.
    pub noise: f32,
    /// Chance that a whole line is not heard.
    pub lost_lines: f32,
    /// Add invented sentences in instrumental parts.
    pub phantoms: bool,
    /// Give no token timing, only segments.
    pub no_tokens: bool,
}
impl Asr {
    pub fn noisy(noise: f32) -> Self {
        Self { noise, lost_lines: 0.05, phantoms: true, no_tokens: false }
    }
}

/// Characters that sound the same or nearly so, the usual kind of recognition error.
const SOUNDALIKE: &[&str] = &[
    "在再",
    "他她它",
    "的得地",
    "是事式市",
    "心新星興",
    "燈登等",
    "聲生升",
    "情晴清輕",
    "夜葉頁",
    "風封瘋",
    "路錄陸",
    "想像向",
    "愛礙",
    "遠院願",
    "時十石",
    "見件建",
    "手首守",
    "期其奇",
    "雨語與",
    "分份紛",
];

/// What a speech model might write for this performance.
pub fn hear(song: &RawLyrics, lang: Lang, asr: Asr, seed: u64) -> Vec<HeardSegment> {
    let run: u64 = std::env::var("KARA_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut rng = Rng((seed + run * 1000).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for _ in 0..5 {
        rng.next();
    }
    let pool: Vec<String> = vocabulary(lang).iter().flat_map(|w| units(w, lang)).collect();
    let mut out = Vec::new();
    if asr.phantoms {
        let p = match lang {
            Lang::En => "Thank you for watching!",
            Lang::Ja => "ご視聴ありがとうございました",
            Lang::Ko => "시청해주셔서 감사합니다",
            _ => "請不吝點贊訂閱轉發打賞支持明鏡與點點欄目",
        };
        out.push(HeardSegment {
            start_ms: 500,
            end_ms: 4000,
            text: p.into(),
            tokens: vec![],
            lang,
        });
    }
    for l in &song.lines {
        if rng.unit() < asr.lost_lines {
            continue;
        }
        let us = units(&l.text, lang);
        let (s, e) = (l.start_ms.unwrap(), l.end_ms.unwrap());
        let per = (e - s) / us.len().max(1) as u32;
        let mut tokens: Vec<HeardToken> = Vec::new();
        for (i, u) in us.iter().enumerate() {
            let at = s + per * i as u32 + rng.below(60) as u32;
            let mut put = |t: String, c: f32| {
                tokens.push(HeardToken {
                    text: t,
                    start_ms: at,
                    end_ms: at + per * 9 / 10,
                    confidence: c,
                })
            };
            let x = rng.unit();
            let good = 0.75 + rng.unit() * 0.24;
            let bad = 0.35 + rng.unit() * 0.5;
            if x < asr.noise * 0.5 {
                let near = SOUNDALIKE.iter().find(|g| g.contains(u.as_str()));
                match near {
                    Some(g) if rng.unit() < 0.6 => {
                        let g: Vec<char> = g.chars().collect();
                        put(g[rng.below(g.len())].to_string(), bad);
                    }
                    _ => put(pool[rng.below(pool.len())].clone(), bad),
                }
            } else if x < asr.noise * 0.83 {
                // not heard
            } else if x < asr.noise {
                put(u.clone(), good);
                put(pool[rng.below(pool.len())].clone(), bad);
            } else {
                put(u.clone(), good);
            }
        }
        if tokens.is_empty() {
            continue;
        }
        let text = tokens
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(if lang == Lang::En { " " } else { "" });
        out.push(HeardSegment {
            start_ms: s,
            end_ms: e,
            text,
            tokens: if asr.no_tokens { vec![] } else { tokens },
            lang,
        });
    }
    out
}

/// The same lyrics without timing.
pub fn untimed(raw: &RawLyrics) -> RawLyrics {
    let mut r = raw.clone();
    for l in &mut r.lines {
        l.start_ms = None;
        l.end_ms = None;
    }
    r.sync = SyncLevel::None;
    r
}

pub fn shift(raw: &RawLyrics, from: usize, ms: i64) -> RawLyrics {
    let mut r = raw.clone();
    for l in r.lines.iter_mut().skip(from) {
        l.start_ms = l.start_ms.map(|t| (i64::from(t) + ms).max(0) as u32);
        l.end_ms = l.end_ms.map(|t| (i64::from(t) + ms).max(0) as u32);
    }
    r
}
