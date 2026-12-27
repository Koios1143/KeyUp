"""Audio files in and out. Arrays are float32 with shape (channels, samples)."""

from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path

import numpy as np

from .dsp import resample
from .errors import InvalidInput, NotFound, UnsupportedFormat

OUT_SR = 48000
# Containers that hold songs. Playlists and the like could make ffmpeg open other files or
# addresses. The same list as in crates/kara-media/src/decode.rs; a test in kara-pipeline compares
# them.
FORMATS = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,mp3,flac,wav,w64,ogg,aac,ac3,eac3,avi,asf,mpegts,mpeg,mpegvideo,flv,aiff,ape,wv,tta,tak,caf,dsf,amr,opus,h264,hevc,ivf"
# Longer recordings are refused, whatever length the file states.
MAX_SECONDS = 30 * 60
# A header can state any rate and up to 1024 channels. 30 minutes of 192 kHz stereo still fit.
MAX_RATE = 384_000
MAX_SAMPLES = (MAX_SECONDS + 1) * 192_000 * 2


def _ffmpeg() -> str | None:
    p = os.environ.get("KARAOKE_FFMPEG")
    return p if p and Path(p).is_file() else shutil.which("ffmpeg")


def read(path: str | Path) -> tuple[np.ndarray, int]:
    import soundfile as sf

    p = Path(path)
    if not p.is_file():
        raise NotFound(f"no such file: {p}")
    try:
        with sf.SoundFile(str(p)) as f:
            sr = f.samplerate
            if sr > MAX_RATE or min(f.frames, (MAX_SECONDS + 1) * sr) * f.channels > MAX_SAMPLES:
                raise InvalidInput(f"too much data: {sr} Hz with {f.channels} channels: {p}")
            x = f.read(int((MAX_SECONDS + 1) * sr), dtype="float32", always_2d=True).T
    except sf.LibsndfileError:
        x, sr = _read_ffmpeg(p)
    if x.shape[1] == 0:
        raise InvalidInput(f"empty audio: {p}")
    # Encoders round up to whole frames, so half a second more is still the same song.
    if x.shape[1] > (MAX_SECONDS + 0.5) * sr:
        raise InvalidInput(f"longer than {MAX_SECONDS // 60} minutes: {p}")
    if not np.isfinite(x).all():
        x = np.nan_to_num(x, nan=0.0, posinf=1.0, neginf=-1.0)
    return x, sr


def _read_ffmpeg(p: Path) -> tuple[np.ndarray, int]:
    """Containers libsndfile cannot open. ffmpeg runs as a separate program."""
    exe = _ffmpeg()
    if not exe:
        raise UnsupportedFormat(
            f"cannot decode {p.name}; use FLAC, WAV, OGG or MP3, or install ffmpeg"
        )
    cmd = [
        exe,
        "-v",
        "error",
        "-nostdin",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FORMATS,
        "-i",
        f"file:{p.absolute()}",
    ]
    cmd += ["-vn", "-t", str(MAX_SECONDS + 1), "-f", "f32le", "-ac", "2", "-ar", str(OUT_SR), "-"]
    r = subprocess.run(
        cmd,
        capture_output=True,
        stdin=subprocess.DEVNULL,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    if r.returncode or not r.stdout:
        raise UnsupportedFormat(
            f"ffmpeg cannot decode {p.name}: {r.stderr.decode('utf-8', 'replace')[-300:]}"
        )
    return np.frombuffer(r.stdout, np.float32).reshape(-1, 2).T.copy(), OUT_SR


def stereo(x: np.ndarray) -> np.ndarray:
    return np.repeat(x, 2, axis=0) if x.shape[0] == 1 else x[:2]


def load_mono(path: str | Path, sr: int = 16000) -> np.ndarray:
    """Mono at `sr`, at its original level."""
    x, src = read(path)
    return resample(x.mean(axis=0), src, sr)


def write_flac(path: Path, x: np.ndarray, sr: int = OUT_SR) -> None:
    """24-bit FLAC, written to a temporary name first so that a partial file is never seen."""
    import soundfile as sf

    tmp = path.with_name(path.name + ".part")
    try:
        with sf.SoundFile(str(tmp), "w", sr, x.shape[0], "PCM_24", format="FLAC") as f:
            for i in range(0, x.shape[1], sr * 10):
                f.write(np.clip(x[:, i : i + sr * 10].T, -1.0, 1.0))
        tmp.replace(path)
    finally:
        tmp.unlink(missing_ok=True)
