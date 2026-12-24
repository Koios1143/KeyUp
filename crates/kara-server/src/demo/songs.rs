//! 示範歌曲的歌詞。全部是為這個專案新寫的占位文字，不是任何既有歌曲。
//! 格式：`漢{かな}` 標讀音；行首 `B:`、`=:` 指定分部；`|` 後面是中文翻譯。
use kara_core::Lang;

pub struct DemoSong { pub title: &'static str, pub reading: Option<&'static str>, pub artist: &'static str, pub lang: Lang, pub bpm: u32, pub root: i32, pub minor: bool, pub color: &'static str, pub accent: &'static str, pub lines: &'static [&'static str] }

pub const SONGS: &[DemoSong] = &[
    DemoSong { title: "末班車之後", reading: None, artist: "示範樂團 北站", lang: Lang::Zh, bpm: 92, root: 57, minor: false, color: "#31507a", accent: "#d9a45f", lines: &[
        "月台的燈一盞一盞關", "我把外套拉到下巴", "手機剩下兩格電量", "剛好夠打一通電話", "末班車走了也沒關係", "這條路我走過幾百遍", "你在那頭說慢慢來", "風就不那麼冷了"] },
    DemoSong { title: "雨停在三樓", reading: None, artist: "示範歌手 林以晴", lang: Lang::Zh, bpm: 78, root: 55, minor: true, color: "#4a5d58", accent: "#b7c9b0", lines: &[
        "雨停在三樓的窗台", "晾了三天的襯衫還沒乾", "你留下的那把黑傘", "站在門邊沒有人來拿", "我學會一個人煮麵", "水滾了才想起放鹽", "有些話不必說完", "天亮以前會自己散"] },
    DemoSong { title: "夜の改札", reading: Some("よるのかいさつ"), artist: "デモ・青井ナギ", lang: Lang::Ja, bpm: 104, root: 59, minor: true, color: "#3b3366", accent: "#e88a9c", lines: &[
        "夜{よる}の改{かい}札{さつ}を抜{ぬ}けたら|走出夜裡的驗票口", "街{まち}はもう眠{ねむ}りかけてた|城市已經快要睡著", "ポケットの中{なか}の切{きっ}符{ぷ}|口袋裡的那張車票", "君{きみ}の町{まち}まで届{とど}かない|到不了你住的城鎮", "それでも歩{ある}いていくよ|即使如此我還是往前走", "白{しろ}い息{いき}を数{かぞ}えながら|一邊數著呼出的白霧", "名{な}前{まえ}を呼{よ}ぶ声{こえ}がして|好像聽見有人叫我的名字", "振{ふ}り向{む}けば朝{あさ}だった|回頭一看已經是早晨"] },
    DemoSong { title: "ひかりのほうへ", reading: Some("ひかりのほうへ"), artist: "デモ・サンデーズ", lang: Lang::Ja, bpm: 128, root: 60, minor: false, color: "#a35a2f", accent: "#ffd58a", lines: &[
        "走{はし}り出{だ}した靴{くつ}の音{おと}が|開始奔跑的腳步聲", "まだ青{あお}い空{そら}に響{ひび}く|在還泛著藍的天空迴響", "B:転{ころ}んだって構{かま}わない|跌倒了也沒關係", "B:笑{わら}って起{お}き上{あ}がればいい|笑著站起來就好", "=:ひかりのほうへ手{て}を伸{の}ばせ|把手伸向有光的地方", "=:昨日{きのう}より遠{とお}くまで|到比昨天更遠的地方", "いつか二人{ふたり}で見{み}た海{うみ}が|曾經一起看過的海", "=:もうすぐそこにある|就快要到了"] },
    DemoSong { title: "Paper Lanterns", reading: None, artist: "Demo Artist, The Quiet Rooms", lang: Lang::En, bpm: 88, root: 58, minor: false, color: "#7a3b3b", accent: "#f0c27a", lines: &[
        "We hung the lanterns on the river side|我們把燈籠掛在河邊", "Counted every window turning gold|數著一扇扇變成金色的窗", "You said the winter wouldn't stay for long|你說冬天不會停留太久", "I kept your scarf against the cold|我留著你的圍巾禦寒", "So carry me over the slow dark water|帶我越過緩慢的暗水", "Carry me home when the bells are done|鐘聲停了就帶我回家", "I will be waiting with the porch light on|我會開著門廊的燈等你", "Till the paper lanterns meet the sun|直到紙燈籠遇見太陽"] },
    DemoSong { title: "Overtime", reading: None, artist: "Demo Artist, Kestrel Avenue", lang: Lang::En, bpm: 118, root: 62, minor: true, color: "#1f4d4a", accent: "#8fe0cf", lines: &[
        "Coffee number seven and the screen is bright|第七杯咖啡，螢幕還亮著", "Someone hit the switch on the city tonight|今晚有人打開了城市的開關", "B:Elevator humming like it knows my name|電梯嗡嗡響，像認得我", "B:Every floor I pass looks just the same|經過的每一層都一樣", "=:We are running on overtime|我們在加班的時間裡奔跑", "=:Burning up the edge of the line|燒到線的盡頭", "Give me one more minute, give me one more rhyme|再給我一分鐘，再給我一句韻", "=:Nobody sleeps on overtime|加班的夜裡沒人睡"] },
    DemoSong { title: "첫눈 오는 골목", reading: None, artist: "데모 가수 한이서", lang: Lang::Ko, bpm: 84, root: 56, minor: false, color: "#56617d", accent: "#e6e9f5", lines: &[
        "첫눈이 오는 골목길에|下著初雪的巷子裡", "발자국 두 줄을 남겨|留下兩行腳印", "따뜻한 두 손을 잡고|握著溫暖的雙手", "아무 말 없이 걸었지|什麼也沒說地走著", "가로등 아래 너의 얼굴|路燈下你的臉", "하얗게 번지는 숨결|散開的白色氣息", "이 밤이 조금 더 길게|希望今晚再長一點", "머물러 주면 좋겠어|如果能停留就好了"] },
    DemoSong { title: "渡輪碼頭", reading: None, artist: "示範歌手 陳朗", lang: Lang::Yue, bpm: 80, root: 54, minor: true, color: "#23566b", accent: "#f2b077", lines: &[
        "渡輪慢慢離開咗碼頭", "你喺岸邊向我揮手", "海風吹散咗嗰句說話", "我點都聽唔清楚", "霓虹倒影碎晒喺水面", "好似舊時嘅相片", "如果下一班船仲會返嚟", "我會企喺同一個位"] },
    DemoSong { title: "巷仔口的燈", reading: None, artist: "示範歌手 阿土伯與囝仔", lang: Lang::Nan, bpm: 96, root: 53, minor: false, color: "#6b4a2a", accent: "#f5cf6b", lines: &[
        "巷仔口的燈猶未關", "阿母佇厝內咧等我", "一碗燒湯囥佇桌頂", "慢慢仔啉免趕緊", "B:外口的風透規暝", "B:厝內的話講袂煞", "=:行外遠攏會記得", "=:轉來的路是佗一條"] },
    DemoSong { title: "週末計畫", reading: None, artist: "示範樂團 北站", lang: Lang::Zh, bpm: 124, root: 60, minor: false, color: "#2f6b4f", accent: "#ffe08a", lines: &[
        "鬧鐘關掉再睡一下", "陽光已經爬上沙發", "B:你說要去看海還是爬山", "B:我說先吃早餐再商量", "=:週末計畫就是沒有計畫", "=:走到哪裡就算哪裡", "把工作的訊息先關掉", "=:今天只回答風的問題"] },
    DemoSong { title: "雪線", reading: None, artist: "示範歌手 林以晴", lang: Lang::Zh, bpm: 70, root: 52, minor: true, color: "#3d4a66", accent: "#c8d8f0", lines: &[
        "山的背面還有一座山", "雪線停在昨天的地方", "你走過的腳印很淺", "一場雪就能蓋上", "我把回程的票收好", "把沒寄的信折成小船", "等到春天河水上漲", "它會替我去遠方"] },
    DemoSong { title: "高速道路の向こう", reading: Some("こうそくどうろのむこう"), artist: "デモ・青井ナギ", lang: Lang::Ja, bpm: 136, root: 61, minor: true, color: "#5a2f5c", accent: "#ff9d6e", lines: &[
        "窓{まど}を少{すこ}し開{あ}けたまま|車窗開著一點縫", "知{し}らない街{まち}を追{お}い越{こ}して|超越一座座陌生的城市", "ラジオは低{ひく}く歌{うた}ってる|收音機低聲唱著", "行{い}き先{さき}はまだ決{き}めない|目的地還沒決定", "=:高{こう}速{そく}道{どう}路{ろ}の向{む}こうで|在高速公路的另一端", "=:何{なに}かが待{ま}ってる気{き}がする|感覺有什麼在等著", "=:夜{よ}明{あ}けの色{いろ}に染{そ}まるまで|直到染上黎明的顏色", "ブレーキは踏{ふ}まないで|別踩煞車"] },
];
