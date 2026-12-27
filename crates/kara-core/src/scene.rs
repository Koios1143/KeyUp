//! 使用情境：一組會一起換的設定。每個情境記得自己上次的樣子，切回來就恢復。
//! 只有 [`SceneSettings`] 列出的項目屬於情境；麥克風、裝置、資料夾、模型等跟著這台電腦，切換時不動。
use crate::*;

model! {
    /// 打開 KeyUp 時先看到哪一頁。
    #[derive(Default)]
    pub enum StartPage {
        #[default]
        Songs,
        Stage,
        Room,
    }
}
model! {
    /// 屬於情境的設定。值與 `AppSettings` 裡同名的欄位相同。
    #[serde(default)]
    pub struct SceneSettings {
        pub start: StartPage,
        pub engine: AudioEngine,
        pub monitor: MonitorMode,
        pub microphone: bool,
        pub phone_remote: bool,
        pub guests: bool,
        pub approve_accounts: bool,
        pub online_rooms: bool,
        pub public_api: bool,
        pub lan: bool,
        pub https: HttpsMode,
        pub fair_queue: bool,
        pub max_per_person: Option<u32>,
        pub autoplay: bool,
        pub show_result_ms: u32,
    }
}
model! {
    /// 切換到這個情境之後的樣子。
    pub struct Scene {
        pub id: Scenario,
        /// 以前用過，`settings` 是上次離開時的設定。
        pub used: bool,
        /// 由這台電腦播放，不是打開舞台的瀏覽器。
        pub native: bool,
        pub settings: SceneSettings,
        /// 這個情境的預設值。
        pub preset: SceneSettings,
        pub preset_native: bool,
    }
}
model! {
    pub struct Scenes {
        pub current: Scenario,
        pub scenes: Vec<Scene>,
    }
}

impl Default for SceneSettings {
    fn default() -> Self {
        let party = PartySettings::default();
        Self {
            start: StartPage::Songs,
            engine: AudioEngine::Auto,
            monitor: MonitorMode::Hardware,
            microphone: true,
            phone_remote: false,
            guests: false,
            approve_accounts: false,
            online_rooms: false,
            public_api: false,
            lan: false,
            https: HttpsMode::Off,
            fair_queue: false,
            max_per_person: None,
            autoplay: party.autoplay,
            show_result_ms: party.show_result_ms,
        }
    }
}
impl SceneSettings {
    pub fn of(s: &AppSettings) -> Self {
        let (f, p) = (&s.features, &s.party);
        Self {
            start: s.start,
            engine: s.audio.engine,
            monitor: s.audio.monitor,
            microphone: f.microphone,
            phone_remote: f.phone_remote,
            guests: f.guests,
            approve_accounts: f.approve_accounts,
            online_rooms: f.online_rooms,
            public_api: f.public_api,
            lan: s.network.lan,
            https: s.network.https,
            fair_queue: p.fair_queue,
            max_per_person: p.max_per_person,
            autoplay: p.autoplay,
            show_result_ms: p.show_result_ms,
        }
    }
    pub fn put(&self, s: &mut AppSettings) {
        // 逐項拆開：以後增加欄位卻忘了寫回去時，這裡會編譯失敗。
        let Self {
            start,
            engine,
            monitor,
            microphone,
            phone_remote,
            guests,
            approve_accounts,
            online_rooms,
            public_api,
            lan,
            https,
            fair_queue,
            max_per_person,
            autoplay,
            show_result_ms,
        } = *self;
        (s.start, s.audio.engine, s.audio.monitor, s.network.lan, s.network.https) =
            (start, engine, monitor, lan, https);
        let f = &mut s.features;
        (
            f.microphone,
            f.phone_remote,
            f.guests,
            f.approve_accounts,
            f.online_rooms,
            f.public_api,
        ) = (microphone, phone_remote, guests, approve_accounts, online_rooms, public_api);
        let p = &mut s.party;
        (p.fair_queue, p.max_per_person, p.autoplay, p.show_result_ms) =
            (fair_queue, max_per_person, autoplay, show_result_ms);
    }
}
impl Scenario {
    pub const ALL: [Self; 5] =
        [Self::Personal, Self::Console, Self::Party, Self::Friends, Self::Server];
    /// 接著喇叭，由這台電腦播放。
    pub fn speakers(self) -> bool {
        matches!(self, Self::Console | Self::Party)
    }
    /// 第一次使用這個情境時的設定。沒有理由改的項目維持 `now` 的值。
    pub fn preset(self, now: &SceneSettings) -> SceneSettings {
        let mut s = SceneSettings {
            start: StartPage::Songs,
            microphone: self != Self::Server,
            phone_remote: self != Self::Personal,
            guests: self != Self::Personal,
            approve_accounts: self != Self::Personal,
            online_rooms: matches!(self, Self::Friends | Self::Server),
            public_api: self == Self::Server,
            fair_queue: self.speakers(),
            max_per_person: None,
            ..now.clone()
        };
        match self {
            Self::Personal => s.lan = false,
            Self::Console => {}
            Self::Party => {
                (s.start, s.max_per_person, s.autoplay, s.show_result_ms) =
                    (StartPage::Stage, Some(3), true, 8000)
            }
            // 朋友從邀請連結進來，不需要開放區域網路；已經開放的也不必關。
            Self::Friends => {
                (s.start, s.engine, s.monitor) =
                    (StartPage::Room, AudioEngine::Browser, MonitorMode::Software)
            }
            Self::Server => s.engine = AudioEngine::Browser,
        }
        if self.speakers() || self == Self::Server {
            s.lan = true;
            if s.https == HttpsMode::Off {
                s.https = HttpsMode::SelfSigned;
            }
        }
        s
    }
}
impl AppSettings {
    /// 切換到 `to` 之後的設定。`fresh`：不用上次的，回到預設值。
    pub fn scene(&self, to: Scenario, fresh: bool) -> SceneSettings {
        let mut now = SceneSettings::of(self);
        if !fresh {
            if to == self.scenario {
                return now;
            }
            if let Some(x) = self.scenes.get(&to) {
                return x.clone();
            }
        }
        if to != self.scenario {
            // 目前情境自己指定的項目不能帶到別的情境：戴耳機時的監聽放到喇叭上會嘯叫。改用沒有指定的情境留下的值。
            let from = |x: &[Scenario]| {
                x.iter().find_map(|x| self.scenes.get(x)).cloned().unwrap_or_default()
            };
            use Scenario::*;
            match self.scenario {
                Friends => {
                    let o = from(&[Console, Personal, Party]);
                    (now.engine, now.monitor) = (o.engine, o.monitor);
                }
                Server => now.engine = from(&[Console, Personal, Party]).engine,
                Party => {
                    let o = from(&[Console, Personal, Friends, Server]);
                    (now.autoplay, now.show_result_ms) = (o.autoplay, o.show_result_ms);
                }
                Personal | Console => {}
            }
        }
        to.preset(&now)
    }
    /// 換成 `to`，並記住離開前的設定。
    pub fn switch(&mut self, to: Scenario, scene: &SceneSettings) {
        if to != self.scenario {
            let old = SceneSettings::of(self);
            self.scenes.insert(self.scenario, old);
        }
        // 使用中的情境以設定本身為準，不留舊的一份。
        self.scenes.remove(&to);
        self.scenario = to;
        scene.put(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(x: Scenario) -> AppSettings {
        AppSettings::for_scenario(x, "/x".into())
    }
    fn go(s: &mut AppSettings, to: Scenario) {
        let x = s.scene(to, false);
        s.switch(to, &x);
    }

    #[test]
    fn put_and_of_are_opposites() {
        let x = SceneSettings {
            start: StartPage::Room,
            engine: AudioEngine::Native,
            monitor: MonitorMode::Off,
            microphone: false,
            phone_remote: true,
            guests: true,
            approve_accounts: true,
            online_rooms: true,
            public_api: true,
            lan: true,
            https: HttpsMode::Tailscale,
            fair_queue: true,
            max_per_person: Some(7),
            autoplay: false,
            show_result_ms: 1,
        };
        let mut a = s(Scenario::Personal);
        x.put(&mut a);
        assert_eq!(SceneSettings::of(&a), x);
    }
    #[test]
    fn a_new_host_starts_with_the_preset() {
        for x in Scenario::ALL {
            assert_eq!(s(x).scene(x, true), SceneSettings::of(&s(x)), "{x:?}");
        }
        assert!(!s(Scenario::Friends).network.lan && s(Scenario::Friends).features.online_rooms);
        assert!(s(Scenario::Party).network.lan && s(Scenario::Party).start == StartPage::Stage);
    }
    #[test]
    fn every_scene_keeps_what_was_changed_in_it() {
        let mut a = s(Scenario::Console);
        (a.party.show_result_ms, a.features.guests, a.audio.monitor) =
            (20_000, false, MonitorMode::Off);
        a.audio.output_device = Some("tv".into());
        let before = a.clone();
        for x in [Scenario::Friends, Scenario::Party, Scenario::Personal, Scenario::Server] {
            go(&mut a, x);
        }
        a.party.max_per_person = Some(9);
        a.audio.output_device = Some("amp".into());
        go(&mut a, Scenario::Console);
        assert_eq!(SceneSettings::of(&a), SceneSettings::of(&before));
        assert_eq!(
            a.audio.output_device.as_deref(),
            Some("amp"),
            "machine settings do not follow the scene"
        );
        go(&mut a, Scenario::Server);
        assert_eq!(a.party.max_per_person, Some(9));
        assert!(
            !a.scenes.contains_key(&Scenario::Server),
            "the current one is the settings themselves"
        );
    }
    #[test]
    fn headphone_monitoring_never_reaches_the_speakers() {
        // 直接裝成「跟遠方朋友」，沒有別的情境可以參考。
        let mut a = s(Scenario::Friends);
        go(&mut a, Scenario::Console);
        assert_eq!((a.audio.monitor, a.audio.engine), (MonitorMode::Hardware, AudioEngine::Auto));
        // 接擴大機的人關掉了監聽，繞一圈回到沒用過的情境也要維持關閉。
        let mut a = s(Scenario::Console);
        a.audio.monitor = MonitorMode::Off;
        go(&mut a, Scenario::Friends);
        assert_eq!(a.audio.monitor, MonitorMode::Software);
        go(&mut a, Scenario::Party);
        assert_eq!(a.audio.monitor, MonitorMode::Off);
        // 派對的短結算畫面也不帶走。
        go(&mut a, Scenario::Personal);
        assert_eq!(a.party.show_result_ms, 12_000);
    }
    #[test]
    fn an_own_certificate_and_an_open_network_stay() {
        let mut a = s(Scenario::Console);
        a.network.https = HttpsMode::Tailscale;
        go(&mut a, Scenario::Friends);
        assert!(a.network.lan && a.network.https == HttpsMode::Tailscale);
        go(&mut a, Scenario::Party);
        assert_eq!(a.network.https, HttpsMode::Tailscale);
        go(&mut a, Scenario::Personal);
        assert!(!a.network.lan);
    }
}
