use crate::{Id, UiPrefs, UnixMs, VocalRange, VoiceFx};

model! {
    /// 擁有者能改伺服器設定；成員有紀錄；訪客不保留紀錄。
    pub enum Role {
        Owner,
        Member,
        Guest,
    }
}
model! {
    #[derive(Default)]
    pub enum CardLayout {
        #[default]
        Banner,
        Portrait,
        Compact,
    }
}
model! {
    /// 名片：唱歌時顯示在舞台，也用在個人頁與成績分享圖。
    pub struct ProfileCard {
        pub layout: CardLayout,
        /// "#rrggbb"
        pub color: String,
        /// 內建圖樣代號；有自訂橫幅圖時忽略。
        pub pattern: String,
        /// 展示的徽章 id，最多 3 個。
        pub badges: Vec<Id>,
        /// 展示的歌曲 id。
        pub favorite_song: Option<Id>,
    }
}
model! {
    pub struct Profile {
        pub id: Id,
        pub name: String,
        pub role: Role,
        pub avatar: Option<String>,
        pub banner: Option<String>,
        pub bio: String,
        /// 顯示在名字下方的稱號 id。
        pub title: Option<Id>,
        pub card: ProfileCard,
        pub has_pin: bool,
        /// 等房主核准。這段期間 `role` 是訪客。
        #[serde(default)]
        pub pending: bool,
        /// 這個帳號的待唱上限，取代 `party.max_per_person`：沒有值用一般規則，0 是不限。只有房主與本人看得到。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        pub queue_limit: Option<u32>,
        pub level: u32,
        pub created_at: UnixMs,
        pub last_seen_at: Option<UnixMs>,
    }
}
model! {
    pub struct SingerPrefs {
        pub guide_level: f32,
        pub fill_in: bool,
        pub save_recordings: bool,
        /// 成績是否讓同伺服器的人看到。
        pub public_scores: bool,
        /// 自己的麥克風效果；登入後唱歌時自動套用，null 用麥克風原本的設定。
        #[serde(default)]
        pub fx: Option<VoiceFx>,
    }
}
impl Default for SingerPrefs {
    fn default() -> Self {
        Self {
            guide_level: 0.15,
            fill_in: false,
            save_recordings: false,
            public_scores: true,
            fx: None,
        }
    }
}
model! {
    /// 上次確認之後，用這個帳號登入失敗的次數。
    pub struct FailedLogins {
        pub count: u32,
        pub last_at: UnixMs,
    }
}
model! {
    /// 本人才看得到的完整資料。
    pub struct Me {
        pub profile: Profile,
        pub singer: SingerPrefs,
        pub ui: UiPrefs,
        pub favorites: Vec<Id>,
        /// 有人輸入錯誤的 PIN。以 `PATCH /me {failed_logins_seen: true}` 清除。
        #[serde(default)]
        pub failed_logins: Option<FailedLogins>,
        /// 擁有者的 PIN 少於 6 個字，而其他裝置能連到這台。
        #[serde(default)]
        pub pin_weak: bool,
    }
}
model! {
    pub struct ProfileStats {
        pub songs_sung: u32,
        pub unique_songs: u32,
        pub sing_time_ms: f64,
        pub average_score: Option<f32>,
        pub best_score: Option<f32>,
        pub xp: f64,
        pub xp_next_level: f64,
        pub streak_days: u32,
        pub range: Option<VocalRange>,
        /// 音準、穩定度、抑揚、節奏、長音、技巧的平均。
        pub averages: Option<crate::ScoreBreakdown>,
        pub top_artists: Vec<NamedCount>,
        /// 近 12 週每週演唱首數。
        pub weekly: Vec<u32>,
    }
}
model! {
    pub struct NamedCount {
        pub name: String,
        pub count: u32,
    }
}
model! {
    pub struct Badge {
        pub id: Id,
        pub name: String,
        pub description: String,
        pub earned_at: Option<UnixMs>,
        pub progress: f32,
    }
}
