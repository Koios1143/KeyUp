"""The free-memory gate, without a GPU."""

import types

import pytest

from kara_worker import runtime as R
from kara_worker.context import Ctx
from kara_worker.errors import GpuOutOfMemory

MB = 1 << 20


@pytest.fixture
def card(monkeypatch):
    """A 12 GB card. `cuda` is what CUDA calls free, `driver` what the driver does."""
    c = types.SimpleNamespace(cuda=11000, driver=11000, held=0, fraction=None)
    cuda = types.SimpleNamespace(
        is_available=lambda: True,
        is_initialized=lambda: True,
        empty_cache=lambda: None,
        current_device=lambda: 0,
        mem_get_info=lambda: (c.cuda * MB, 12000 * MB),
        memory_reserved=lambda: c.held * MB,
        memory_allocated=lambda: c.held * MB,
        get_device_properties=lambda _: types.SimpleNamespace(uuid="x"),
        set_per_process_memory_fraction=lambda f: setattr(c, "fraction", f),
    )
    monkeypatch.setattr(R, "torch", lambda: types.SimpleNamespace(cuda=cuda))
    monkeypatch.setattr(R, "free_bytes", lambda _: None if c.driver is None else c.driver * MB)
    monkeypatch.setattr(
        R,
        "entry",
        lambda m: {
            "big": {"vram_mb": 6100, "vram_min_mb": 4300, "family": "a"},
            "small": {"vram_mb": 1500, "family": "b"},
            "twin": {"vram_mb": 2000, "family": "b"},
        }[m],
    )
    return c


def limit(c):
    return round(c.fraction * 12000)


def test_memory_of_other_programs_counts(card):
    card.driver = 5100
    assert R.Runtime().vram() == (5100, 12000)
    card.driver = None
    assert R.Runtime().vram() == (11000, 12000)


def test_starts_with_the_minimum_and_stays_below_what_is_free(card):
    card.driver = 5100
    assert R.Runtime().device("big", {}, Ctx()) == "cuda"
    assert limit(card) == 5100 - R.RESERVE_MB
    card.driver = 4400  # the reserve gives way before the model does
    R.Runtime().device("big", {}, Ctx())
    assert limit(card) == 4300


def test_too_little_is_refused_unless_the_user_wants_it(card):
    card.driver = 3600
    with pytest.raises(GpuOutOfMemory):
        R.Runtime().device("big", {}, Ctx())
    assert R.Runtime().device("big", {"force_vram": True}, Ctx()) == "cuda"
    assert limit(card) == 4300


def test_own_models_make_room_first(card, monkeypatch):
    rt, card.driver, card.held = R.Runtime(), 1000, 2000
    rt._models, rt._family = {"twin": types.SimpleNamespace(device="cuda")}, "b"

    def trim():
        card.driver, card.held = 3000, 0

    monkeypatch.setattr(rt, "trim", trim)
    assert rt.device("small", {}, Ctx()) == "cuda" and not rt._models
