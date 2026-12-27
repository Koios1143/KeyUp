//! Invitation links for friends outside.
use crate::PlanItem;

model! {
    #[derive(Default)]
    pub enum LinkState {
        #[default]
        Off,
        /// Tools need to be downloaded first, pending the owner's consent. Details are in
        /// [`LinkStatus::tool`].
        NeedsDownload,
        Downloading,
        Starting,
        /// Confirmed reachable from outside.
        Ready,
        Failed,
    }
}
model! {
    pub enum LinkProblem {
        DownloadFailed,
        /// No usable tool for this system.
        Unsupported,
        /// The link service cannot be reached, usually because this computer has no network.
        NoInternet,
        /// There is a network, but it does not allow creating a tunnel, which is common at
        /// companies and schools.
        Blocked,
        /// The provider is temporarily not issuing links.
        Busy,
        /// The URL exists but does not respond.
        NotAnswering,
        /// The tool keeps exiting on its own.
        Stopped,
        /// The domain cannot be found.
        NoName,
        BadCertificate,
        /// Something responds, but it is not this KeyUp, e.g. another website or a sign-in page.
        NotThisServer,
    }
}
model! {
    #[derive(Default)]
    #[serde(default)]
    pub struct LinkStatus {
        pub state: LinkState,
        /// The URL that can be sent to friends, without a path.
        pub url: Option<String>,
        pub problem: Option<LinkProblem>,
        /// Technical details for the owner, in English.
        pub detail: Option<String>,
        pub tool: Option<PlanItem>,
        /// The URL changed while the link was open; previously shared ones no longer work.
        pub changed: bool,
    }
}
model! {
    /// The result of connecting to this computer's own URL from this computer. No `problem` means
    /// it is reachable.
    pub struct AddressCheck {
        pub url: String,
        #[serde(default)]
        pub problem: Option<LinkProblem>,
        pub latency_ms: f64,
    }
}
