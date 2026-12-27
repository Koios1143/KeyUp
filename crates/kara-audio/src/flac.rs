//! FLAC files with 48 kHz and 16 bits, on the same scale as `source` reads them.

use crate::{Error, Result, SAMPLE_RATE};
use flac_codec::encode::{FlacSampleWriter, Options};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

pub(crate) fn pcm(v: f32) -> i16 {
    (v * 32768.0).round_ties_even() as i16 // `as` saturates
}

pub(crate) struct Flac {
    path: PathBuf,
    writer: FlacSampleWriter<BufWriter<File>>,
    scratch: Vec<i32>,
}
impl Flac {
    /// Overwrites.
    pub fn create(path: &Path, channels: u8) -> Result<Self> {
        match FlacSampleWriter::create(
            path,
            Options::default().overwrite(),
            SAMPLE_RATE,
            16,
            channels,
            None,
        ) {
            Ok(writer) => Ok(Self { path: path.into(), writer, scratch: vec![] }),
            Err(e) => Err(failed(path, e)),
        }
    }
    /// Interleaved.
    pub fn write(&mut self, samples: impl IntoIterator<Item = i16>) -> Result<()> {
        self.scratch.clear();
        self.scratch.extend(samples.into_iter().map(i32::from));
        self.writer.write(&self.scratch).map_err(|e| failed(&self.path, e))
    }
    pub fn finish(self) -> Result<()> {
        self.writer.finalize().map_err(|e| failed(&self.path, e))
    }
}
pub(crate) fn failed(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Write { path: path.display().to_string(), reason: e.to_string() }
}
