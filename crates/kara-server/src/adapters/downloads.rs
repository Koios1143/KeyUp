//! Download list: combines models, tools and the Python environment, so that the user sees
//! everything before downloading.
use kara_core::{ErrorCode, ModelState, PlanItem, PlanKind};
use kara_media::Tool;
use kara_ml::{
    models::{Manifest, ModelSpec, plan::Planned},
    worker::{Accelerator, download_bytes},
};

pub use kara_ml::worker::PYTHON_ENV as PYTHON;

pub fn model(
    p: &Planned,
    m: &ModelSpec,
    state: ModelState,
    progress: f32,
    error: Option<ErrorCode>,
) -> PlanItem {
    PlanItem {
        id: m.id.clone(),
        kind: PlanKind::Model,
        name: m.name.clone(),
        tasks: p.tasks.clone(),
        languages: p.languages.clone(),
        bytes: m.bytes() as f64,
        approximate: false,
        license: m.license.clone(),
        commercial_use: m.commercial_use,
        homepage: m.homepage.clone(),
        state,
        progress,
        error,
    }
}
pub fn tool(t: Tool, state: ModelState, progress: f32, error: Option<ErrorCode>) -> PlanItem {
    let (license, homepage) = match t {
        Tool::YtDlp => ("GPL-3.0+", "https://github.com/yt-dlp/yt-dlp"),
        Tool::Ffmpeg => {
            (if cfg!(target_os = "macos") { "GPL-2.0+" } else { "LGPL-2.1+" }, "https://ffmpeg.org")
        }
        Tool::JsRuntime => ("MIT", "https://github.com/denoland/deno"),
        Tool::Uv => ("Apache-2.0 / MIT", "https://github.com/astral-sh/uv"),
        Tool::Cloudflared => ("Apache-2.0", "https://github.com/cloudflare/cloudflared"),
    };
    PlanItem {
        id: t.id().into(),
        kind: PlanKind::Tool,
        name: t.label().into(),
        tasks: vec![],
        languages: vec![],
        bytes: t.download_bytes(),
        approximate: true,
        license: license.into(),
        commercial_use: true,
        homepage: homepage.into(),
        state,
        progress,
        error,
    }
}
pub fn python(
    a: Accelerator,
    state: ModelState,
    progress: f32,
    error: Option<ErrorCode>,
) -> PlanItem {
    let cuda = a == Accelerator::Cuda;
    PlanItem {
        id: PYTHON.into(),
        kind: PlanKind::Runtime,
        name: if cuda { "Python、PyTorch（CUDA）" } else { "Python、PyTorch" }.into(),
        tasks: vec![],
        languages: vec![],
        bytes: download_bytes(a),
        approximate: true,
        license: "PSF-2.0 / BSD-3-Clause".into(),
        commercial_use: true,
        homepage: "https://pytorch.org".into(),
        state,
        progress,
        error,
    }
}
/// Models already downloaded that this list does not use. Those the user chose to install
/// additionally are not counted.
pub fn unused(m: &Manifest, items: &[PlanItem], ready: impl Fn(&str) -> bool) -> Vec<String> {
    m.models
        .iter()
        .filter(|x| {
            !x.files.is_empty()
                && !x.is_extra()
                && !items.iter().any(|i| i.id == x.id)
                && ready(&x.id)
        })
        .map(|x| x.id.clone())
        .collect()
}
