"""RMVPE vocal pitch network, inference only.

Derived from Dream-High/RMVPE (Apache-2.0). Parameter names match rmvpe.pt.
"""

from __future__ import annotations

import torch
from torch import nn

from ..dsp import mel_filterbank

SR, HOP, N_FFT, N_MELS, N_CLASS = 16000, 160, 1024, 128, 360


class ConvBlockRes(nn.Module):
    def __init__(self, a: int, b: int):
        super().__init__()
        self.conv = nn.Sequential(
            nn.Conv2d(a, b, 3, 1, 1, bias=False),
            nn.BatchNorm2d(b),
            nn.ReLU(),
            nn.Conv2d(b, b, 3, 1, 1, bias=False),
            nn.BatchNorm2d(b),
            nn.ReLU(),
        )
        self.shortcut = nn.Conv2d(a, b, 1) if a != b else nn.Identity()

    def forward(self, x):
        return self.conv(x) + self.shortcut(x)


class EncBlock(nn.Module):
    def __init__(self, a: int, b: int, pool: bool, n: int):
        super().__init__()
        self.conv = nn.ModuleList([ConvBlockRes(a, b), *[ConvBlockRes(b, b) for _ in range(n - 1)]])
        self.pool = nn.AvgPool2d(2) if pool else None

    def forward(self, x):
        for c in self.conv:
            x = c(x)
        return (x, self.pool(x)) if self.pool is not None else x


class Encoder(nn.Module):
    def __init__(self, layers: int, n: int, ch: int):
        super().__init__()
        self.bn = nn.BatchNorm2d(1)
        self.layers, self.channels, a = nn.ModuleList(), [], 1
        for _ in range(layers):
            self.layers.append(EncBlock(a, ch, True, n))
            self.channels.append(ch)
            a, ch = ch, ch * 2
        self.out_channel = ch

    def forward(self, x):
        skips, x = [], self.bn(x)
        for layer in self.layers:
            s, x = layer(x)
            skips.append(s)
        return x, skips


class Intermediate(nn.Module):
    def __init__(self, a: int, b: int, inters: int, n: int):
        super().__init__()
        self.layers = nn.ModuleList(
            [EncBlock(a if i == 0 else b, b, False, n) for i in range(inters)]
        )

    def forward(self, x):
        for layer in self.layers:
            x = layer(x)
        return x


class DecBlock(nn.Module):
    def __init__(self, a: int, b: int, n: int):
        super().__init__()
        self.conv1 = nn.Sequential(
            nn.ConvTranspose2d(a, b, 3, 2, 1, output_padding=1, bias=False),
            nn.BatchNorm2d(b),
            nn.ReLU(),
        )
        self.conv2 = nn.ModuleList(
            [ConvBlockRes(b * 2, b), *[ConvBlockRes(b, b) for _ in range(n - 1)]]
        )

    def forward(self, x, skip):
        x = torch.cat((self.conv1(x), skip), dim=1)
        for c in self.conv2:
            x = c(x)
        return x


class Decoder(nn.Module):
    def __init__(self, a: int, layers: int, n: int):
        super().__init__()
        self.layers = nn.ModuleList(
            [DecBlock(a // 2**i, a // 2 ** (i + 1), n) for i in range(layers)]
        )

    def forward(self, x, skips):
        for i, layer in enumerate(self.layers):
            x = layer(x, skips[-1 - i])
        return x


class Unet(nn.Module):
    def __init__(self, n: int, layers: int, inters: int, ch: int):
        super().__init__()
        self.encoder = Encoder(layers, n, ch)
        top = self.encoder.out_channel
        self.intermediate = Intermediate(top // 2, top, inters, n)
        self.decoder = Decoder(top, layers, n)

    def forward(self, x):
        x, skips = self.encoder(x)
        return self.decoder(self.intermediate(x), skips)


class BiGRU(nn.Module):
    def __init__(self, a: int, h: int, n: int):
        super().__init__()
        self.gru = nn.GRU(a, h, num_layers=n, batch_first=True, bidirectional=True)

    def forward(self, x):
        return self.gru(x)[0]


class Rmvpe(nn.Module):
    def __init__(self):
        super().__init__()
        self.unet = Unet(4, 5, 4, 16)
        self.cnn = nn.Conv2d(16, 3, 3, padding=1)
        self.fc = nn.Sequential(
            BiGRU(3 * N_MELS, 256, 1), nn.Linear(512, N_CLASS), nn.Identity(), nn.Sigmoid()
        )
        self.register_buffer(
            "bank",
            torch.from_numpy(mel_filterbank(SR, N_FFT, N_MELS, 30, 8000, htk=True)),
            persistent=False,
        )
        self.register_buffer("window", torch.hann_window(N_FFT), persistent=False)

    def mel(self, audio: torch.Tensor) -> torch.Tensor:
        """(t,) -> (128, frames), one frame per 10 ms, frame i centred on i*10 ms."""
        mag = torch.stft(
            audio[None],
            N_FFT,
            HOP,
            window=self.window,
            center=True,
            pad_mode="reflect",
            return_complex=True,
        ).abs()[0]
        return torch.log(torch.clamp(self.bank @ mag, min=1e-5))

    def forward(self, mel: torch.Tensor) -> torch.Tensor:
        """(b, 128, t) with t a multiple of 32 -> salience (b, t, 360)."""
        x = self.cnn(self.unet(mel.transpose(1, 2).unsqueeze(1)))
        return self.fc(x.transpose(1, 2).flatten(-2))
