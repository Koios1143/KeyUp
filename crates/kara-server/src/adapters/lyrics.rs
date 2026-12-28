use crate::services::{Lyrics, SvcResult};
use kara_core::*;
use kara_lyrics::{AnnotateOptions, LyricFormat, annotate_with, export_chart};

pub struct Exporter;
impl Lyrics for Exporter {
    fn export(&self, song: &Song, chart: &Chart, format: &str) -> SvcResult<(String, Vec<u8>)> {
        let f = LyricFormat::from_name(format)
            .ok_or_else(|| ApiError::new(ErrorCode::UnsupportedFormat, "unknown lyrics format"))?;
        let text = export_chart(chart, Some(song), f)
            .map_err(|e| ApiError::new(e.code(), e.to_string()))?;
        Ok((f.mime().into(), text.into_bytes()))
    }
    fn rewrite_line(&self, line: &mut Line, text: &str, lang: Lang) {
        line.tokens = vec![Token {
            text: text.trim().into(),
            start_ms: line.start_ms,
            end_ms: line.end_ms,
            ruby: None,
            roman: None,
            confidence: 0.5,
        }];
        annotate_with(std::slice::from_mut(line), &AnnotateOptions { lang, ..Default::default() });
    }
}
