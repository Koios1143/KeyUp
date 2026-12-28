use crate::{Id, UiPrefs, UnixMs, VocalRange, VoiceFx};

model! {
    /// The owner can change server settings; members have records; no records are kept for guests.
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
    /// The singer card: shown on the stage while singing, and also used on the profile page and
    /// score share images.
    pub struct ProfileCard {
        pub layout: CardLayout,
        /// "#rrggbb"
        pub color: String,
        /// Built-in pattern code; ignored when there is a custom banner image.
        pub pattern: String,
        /// Ids of the badges on display, at most 3.
        pub badges: Vec<Id>,
        /// Id of the song on display.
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
        /// Id of the title shown below the name.
        pub title: Option<Id>,
        pub card: ProfileCard,
        pub has_pin: bool,
        /// Waiting for the owner's approval. `role` is guest during this period.
        #[serde(default)]
        pub pending: bool,
        /// This account's queue limit, replacing `party.max_per_person`: no value uses the general
        /// rule, 0 is unlimited. Visible only to the owner and the account itself.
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
        /// Whether others on the same server can see the scores.
        pub public_scores: bool,
        /// One's own microphone effects; applied automatically when singing while signed in. null
        /// uses the microphone's own settings.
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
    /// Number of failed sign-in attempts on this account since the last acknowledgment.
    pub struct FailedLogins {
        pub count: u32,
        pub last_at: UnixMs,
    }
}
model! {
    /// The full data visible only to the account itself.
    pub struct Me {
        pub profile: Profile,
        pub singer: SingerPrefs,
        pub ui: UiPrefs,
        pub favorites: Vec<Id>,
        /// Someone entered a wrong PIN. Cleared with `PATCH /me {failed_logins_seen: true}`.
        #[serde(default)]
        pub failed_logins: Option<FailedLogins>,
        /// The owner's PIN is shorter than 6 characters while other devices can connect to this
        /// computer.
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
        /// Averages of pitch, stability, expression, rhythm, long notes and technique.
        pub averages: Option<crate::ScoreBreakdown>,
        pub top_artists: Vec<NamedCount>,
        /// Number of songs sung per week over the last 12 weeks.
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
