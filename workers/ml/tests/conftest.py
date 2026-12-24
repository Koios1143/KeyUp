import os
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))


@pytest.fixture
def models(tmp_path, monkeypatch):
    """An empty model folder and a private copy of the manifest cache."""
    from kara_worker import manifest

    monkeypatch.setenv("KARAOKE_MODELS", str(tmp_path / "models"))
    manifest.manifest.cache_clear()
    yield tmp_path / "models"
    manifest.manifest.cache_clear()


def have(*ids: str) -> bool:
    from kara_worker.manifest import installed

    return all(installed(i) for i in ids)
