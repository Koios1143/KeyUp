"""Reads models.json and resolves which model to use for a task."""

from __future__ import annotations

import json
import os
import sys
from functools import lru_cache
from pathlib import Path

from .errors import InvalidInput, ModelMissing


def models_dir() -> Path:
    if p := os.environ.get("KARAOKE_MODELS"):
        return Path(p)
    if p := os.environ.get("KARAOKE_DATA"):
        return Path(p) / "models"
    if sys.platform == "win32":
        return (
            Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData/Local"))
            / "karaoke"
            / "models"
        )
    return Path.home() / ".local/share/karaoke/models"


@lru_cache(1)
def manifest() -> dict:
    for p in (
        os.environ.get("KARAOKE_MANIFEST"),
        Path(__file__).resolve().parents[1] / "models.json",
        Path(__file__).with_name("models.json"),
    ):
        if p and Path(p).is_file():
            d = json.loads(Path(p).read_text("utf-8"))
            d["by_id"] = {m["id"]: m for m in d["models"]}
            return d
    raise ModelMissing("models.json not found")


def entry(model_id: str) -> dict:
    try:
        return manifest()["by_id"][model_id]
    except KeyError:
        raise InvalidInput(f"unknown model: {model_id}") from None


def model_path(model_id: str) -> Path:
    return models_dir() / model_id


def missing_files(m: dict) -> list[dict]:
    root, out = model_path(m["id"]), []
    for f in m["files"]:
        if "provides" in f:
            ok = all((root / p).is_file() for p in f["provides"])
        else:
            p = root / f["path"]
            ok = p.is_file() and p.stat().st_size == f["bytes"]
        if not ok:
            out.append(f)
    return out


def installed(model_id: str) -> bool:
    return not missing_files(entry(model_id))


def require(model_id: str) -> Path:
    if gone := missing_files(entry(model_id)):
        raise ModelMissing(f"{model_id}: {', '.join(f['path'] for f in gone)}", ids=[model_id])
    return model_path(model_id)


def resolve(task: str, model: str | None = None, tier: str | None = None) -> str:
    """Id of an installed model. An explicit id must be installed; otherwise the
    tier's default is used, then any installed model that can do the task. The tier
    "commercial" never picks a model that forbids commercial use."""
    if model and model != "auto":
        require(model)
        return model
    tier, defaults = tier or "max", manifest()["defaults"]
    if tier not in defaults:
        raise InvalidInput(f"unknown tier: {tier}")
    only_commercial = tier == "commercial"
    want = defaults[tier].get(task) if task in defaults[tier] else defaults["max"].get(task)
    for m in ([entry(want)] if want else []) + manifest()["models"]:
        if (
            task in m["tasks"]
            and (m["commercial_use"] or not only_commercial)
            and installed(m["id"])
        ):
            return m["id"]
    raise ModelMissing(f"no model installed for {task}", ids=[want] if want else [])
