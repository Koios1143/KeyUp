//! 給外面的朋友用的邀請連結。
use crate::PlanItem;

model! {
    #[derive(Default)]
    pub enum LinkState {
        #[default]
        Off,
        /// 要先下載工具，等房主同意。內容在 [`LinkStatus::tool`]。
        NeedsDownload,
        Downloading,
        Starting,
        /// 已經從外面確認連得到。
        Ready,
        Failed,
    }
}
model! {
    pub enum LinkProblem {
        DownloadFailed,
        /// 這個系統沒有可用的工具。
        Unsupported,
        /// 連不到提供連結的服務，通常是這台電腦沒有網路。
        NoInternet,
        /// 有網路，但網路不允許建立通道，常見於公司與學校。
        Blocked,
        /// 對方暫時不再發連結。
        Busy,
        /// 網址存在，但沒有回應。
        NotAnswering,
        /// 工具一直自己結束。
        Stopped,
        /// 找不到這個網域。
        NoName,
        BadCertificate,
        /// 有回應，但不是這台 KeyUp，例如別的網站或登入頁。
        NotThisServer,
    }
}
model! {
    #[derive(Default)]
    #[serde(default)]
    pub struct LinkStatus {
        pub state: LinkState,
        /// 可以傳給朋友的網址，沒有路徑。
        pub url: Option<String>,
        pub problem: Option<LinkProblem>,
        /// 給房主看的技術細節，英文。
        pub detail: Option<String>,
        pub tool: Option<PlanItem>,
        /// 這次開啟期間換過網址，之前傳出去的已經失效。
        pub changed: bool,
    }
}
model! {
    /// 從這台電腦連自己的網址的結果。沒有 `problem` 就是連得到。
    pub struct AddressCheck {
        pub url: String,
        #[serde(default)]
        pub problem: Option<LinkProblem>,
        pub latency_ms: f64,
    }
}
