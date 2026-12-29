"""The networks on the GPU of a real Mac against the processor, small and with random weights, so
nothing is downloaded. Skipped where there is no such GPU; KARA_REQUIRE_MPS=1 makes that a failure.

Virtual Macs, such as those of GitHub, have a GPU that may return wrong numbers for some shapes
(pytorch/pytorch#192934). The worker finds out and keeps to the processor there; differences then
count as expected failures. KARA_TEST_GPU=cpu tries this file itself on any computer.
"""

import argparse
import os

import numpy as np
import pytest

from kara_worker import runtime as R
from kara_worker.context import Ctx
from kara_worker.tasks import asr
from kara_worker.tasks.separate import _B, Separator

torch = R.torch()
GPU = os.environ.get("KARA_TEST_GPU") or "mps"
THERE = GPU != "mps" or R._mps_present()


def test_the_gpu_of_this_mac():
    if os.environ.get("KARA_REQUIRE_MPS") == "1":
        assert R._mps_present(), "KARA_REQUIRE_MPS=1, but torch finds no Apple GPU"
    if not R._mps_present():
        pytest.skip("no Apple GPU")
    assert os.environ.get("PYTORCH_ENABLE_MPS_FALLBACK") == "1"
    rt = R.Runtime()
    free, total = rt.vram()
    print(f"\ntorch {torch.__version__}, {total} MB for models, {free} MB free")
    print(f"Metal recommends {torch.mps.recommended_max_memory() >> 20} MB")
    print(f"the worker trusts this GPU: {rt.mps()}")
    assert 0 < free <= total
    fits = rt.mps() and total >= 1500
    assert rt.device("rmvpe", {}, Ctx()) == ("mps" if fits else "cpu")


@pytest.fixture
def gpu(request):
    if not THERE:
        pytest.skip("no Apple GPU")
    if GPU == "mps" and not R.Runtime.mps():
        request.applymarker(pytest.mark.xfail(reason="this GPU counts wrong, the worker avoids it"))
    torch.manual_seed(0)
    yield GPU
    if GPU == "mps":
        torch.mps.empty_cache()


def same(gpu, run, tolerance=1e-2):
    """`run(device)` returns tensors that must agree within a share of their largest value."""
    with torch.inference_mode():
        a, b = ([y.float().cpu().numpy() for y in run(d)] for d in ("cpu", gpu))
    assert len(a) == len(b) > 0
    for x, y in zip(a, b):
        assert x.shape == y.shape and np.isfinite(x).all() and np.isfinite(y).all()
        off = float(np.abs(x - y).max() / max(np.abs(x).max(), 1e-9))
        assert off <= tolerance, f"differs by {off:.3g} of the peak"


def song(seconds, sr=44100):
    t = torch.arange(int(seconds * sr)) / sr
    x = 0.2 * torch.sin(2 * np.pi * 220 * t) + 0.02 * torch.randn(2, len(t))
    return x[None]


@pytest.mark.parametrize(
    "shape",
    [
        dict(bands=_B["std"], hop=512),
        dict(bands=_B["xe"], hop=512),
        dict(mel_bands=60, hop=441),
        dict(mel_bands=60, hop=441, mask_expansion=2, stems=2),
    ],
    ids=["bs", "bs-xe", "mel", "mel-duet"],
)
def test_separation(gpu, shape):
    from kara_worker.nets.roformer import BandRoformer

    net, x = BandRoformer(dim=64, depth=1, **shape).eval(), song(3)
    same(gpu, lambda d: [net.to(d)(x.to(d))])


def test_a_chunk_goes_through_the_separator(gpu):
    """With the progress, the queue and the checks around the network."""
    from kara_worker.nets.roformer import BandRoformer

    s = Separator.__new__(Separator)
    net = BandRoformer(dim=64, depth=2, bands=_B["std"]).eval()
    s.id, s.chunk, s.stems = "bs-roformer-leap-xe", 110250, 1
    x, out = song(4)[0].numpy(), []
    for d in ("cpu", gpu):
        s.device, s.net = d, net.to(d)
        out.append(s(x, Ctx()))
    assert out[0].shape == x.shape
    assert np.abs(out[0] - out[1]).max() <= 1e-2 * np.abs(out[0]).max()


def test_pitch(gpu):
    from kara_worker.nets.rmvpe import Rmvpe

    net, x = Rmvpe().eval(), song(1.27, 16000)[0, 0]

    def run(d):
        net.to(d)
        mel = net.mel(x.to(d))
        return [mel, net(mel[None, :, :128])]  # with convolutions, transposed ones and a GRU

    same(gpu, run)


def test_beats(gpu):
    from kara_worker.nets.beat_this import BeatThis

    net, x = BeatThis(transformer_dim=128, n_layers=1).eval(), torch.rand(1, 400, 128) * 5
    same(gpu, lambda d: net.to(d)(x.to(d)))


def firered(lid):
    from kara_worker.nets.firered import FireRedAed

    a = argparse.Namespace(
        idim=80, n_layers_enc=2, n_layers_dec=2, n_layers_lid_dec=2, n_head=4, d_model=64
    )
    a.kernel_size, a.sos_id, a.eos_id, a.pad_id, a.odim, a.lid_odim = 33, 3, 4, 2, 200, 40
    return FireRedAed(a, lid=lid).eval()


@pytest.mark.parametrize("small,tolerance", [(False, 1e-2), (True, 0.1)], ids=["f32", "half"])
def test_firered(gpu, small, tolerance):
    x, size = torch.randn(2, 300, 80), torch.tensor([300, 220])
    asr_net, lid_net = firered(False), firered(True)

    def run(d):
        kind = R.half("mps") if small else torch.float32
        net, lid = asr_net.to(d, kind), lid_net.to(d, kind)
        enc, mask = net.encoder(x.to(d, kind), size.to(d))
        words = net.decoder.beam_search(enc, mask, 3, 8)
        assert len(words) == 2
        return [enc, net.ctc(enc), lid.lid_decoder.probabilities(enc[:1], [3, 5])]

    same(gpu, run, tolerance)


@pytest.mark.parametrize("kind", ["Wav2Vec2", "Hubert", "Wav2Vec2Bert"])
def test_alignment(gpu, kind):
    tf = R.hf()
    c = dict(
        vocab_size=40,
        hidden_size=128,
        num_hidden_layers=2,
        num_attention_heads=2,
        intermediate_size=256,
    )
    bert = kind == "Wav2Vec2Bert"
    if bert:
        c |= dict(output_hidden_size=128, attn_implementation="eager")
    else:  # as mms-fa and hubert-en have it
        c |= dict(feat_extract_norm="layer", do_stable_layer_norm=True)
        c |= dict(attn_implementation="sdpa")
    net = getattr(tf, f"{kind}ForCTC")(getattr(tf, f"{kind}Config")(**c)).eval()
    if bert:
        x = {
            "input_features": torch.randn(1, 200, 160),
            "attention_mask": torch.ones(1, 200).long(),
        }
    else:
        x = {"input_values": torch.randn(1, 32000)}
    out = lambda d: net.to(d)(**{k: v.to(d) for k, v in x.items()}).logits.log_softmax(-1)
    same(gpu, lambda d: [out(d)])


def whisper(tf):
    c = tf.WhisperConfig(
        d_model=128,
        encoder_layers=2,
        decoder_layers=2,
        encoder_attention_heads=2,
        decoder_attention_heads=2,
        encoder_ffn_dim=256,
        decoder_ffn_dim=256,
        vocab_size=300,
        pad_token_id=0,
        bos_token_id=1,
        eos_token_id=2,
        decoder_start_token_id=3,
        max_source_positions=100,
        suppress_tokens=None,
        begin_suppress_tokens=None,
    )
    net = tf.WhisperForConditionalGeneration(c)
    ids = torch.randint(5, 300, (2, 12))
    return net, {"input_features": torch.randn(2, 80, 200), "decoder_input_ids": ids}


def cohere(tf):
    enc = dict(hidden_size=128, num_hidden_layers=2, num_attention_heads=2, intermediate_size=256)
    enc |= dict(subsampling_conv_channels=32)
    dec = dict(hidden_size=128, num_hidden_layers=2, num_attention_heads=2, intermediate_size=256)
    dec |= dict(num_key_value_heads=1, head_dim=64, vocab_size=300)
    head = dict(word_timestamp_layer=0, word_boundary_layer=1, vocab_size=50, hidden_size=32)
    c = tf.CohereAsrV2Config(
        encoder_config=enc,
        decoder_config=dec,
        alignment_head_config=head,
        vocab_size=300,
        decoder_start_token_id=5,
    )
    mask = torch.ones(2, 200).long()
    mask[1, 150:] = 0
    x = {"input_features": torch.randn(2, 200, 128), "attention_mask": mask}
    ids = torch.randint(5, 300, (2, 12))
    return tf.CohereAsrV2ForConditionalGeneration(c), x | {"decoder_input_ids": ids}


def qwen(tf):
    enc = dict(encoder_layers=2, encoder_attention_heads=2, encoder_ffn_dim=256, d_model=128)
    enc |= dict(output_dim=128, downsample_hidden_size=32)
    dec = dict(hidden_size=128, intermediate_size=256, num_hidden_layers=2, vocab_size=300)
    dec |= dict(num_attention_heads=2, num_key_value_heads=1, head_dim=64, tie_word_embeddings=True)
    c = tf.Qwen3ASRConfig(
        audio_config=enc,
        text_config=dec,
        audio_token_id=299,
        timestamp_token_id=298,
        pad_token_id=0,
        eos_token_id=2,
    )
    net = tf.Qwen3ASRForConditionalGeneration(c)
    f, m = torch.randn(1, 128, 200), torch.ones(1, 200).long()
    n = net.get_audio_features(f, m, return_dict=True).pooler_output.shape[0]
    ids = torch.cat([torch.randint(5, 290, (4,)), torch.full((n,), 299), torch.arange(5, 9)])[None]
    x = {"input_ids": ids, "attention_mask": torch.ones_like(ids)}
    return net, x | {"input_features": f, "input_features_mask": m}


@pytest.mark.parametrize("make", [whisper, cohere, qwen], ids=lambda f: f.__name__)
@pytest.mark.parametrize("small,tolerance", [(False, 1e-2), (True, 0.15)], ids=["f32", "half"])
def test_recognition(gpu, make, small, tolerance):
    net, x = make(R.hf())
    net.eval()
    dtype = torch.float32 if not small else torch.float16 if make is whisper else R.half("mps")

    def on(d):
        kind = lambda v: dtype if v.is_floating_point() else v.dtype
        return net.to(d, dtype), {k: v.to(d, kind(v)) for k, v in x.items()}

    def run(d):
        n, inputs = on(d)
        return [n(**inputs).logits]

    same(gpu, run, tolerance)
    # Writing word by word, with a cache, the way asr.py does it.
    n, inputs = on(gpu)
    w = asr._Watch(Ctx(), 0)
    with torch.inference_mode():
        ids = n.generate(**inputs, max_new_tokens=10, **w.kwargs)
    sure = w.confidence([10] * len(ids))
    assert ids.shape[1] > 0 and all(0 < c <= 1 for c in sure)


def test_too_much_memory_is_recognised(gpu):
    if gpu != "mps":
        pytest.skip("only on an Apple GPU")
    fifth = torch.mps.recommended_max_memory() // 5
    try:
        torch.mps.set_per_process_memory_fraction(0.25)
        with pytest.raises(RuntimeError) as e:
            _ = [torch.zeros(fifth, dtype=torch.uint8, device=gpu) for _ in range(3)]
        assert R.is_oom(e.value), str(e.value)
    finally:
        torch.mps.set_per_process_memory_fraction(1.0)
