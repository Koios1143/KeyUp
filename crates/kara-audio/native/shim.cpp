// Minimal C ABI over signalsmith-stretch. Written for kara-audio so that no bindgen/libclang is needed.
#include "signalsmith-stretch.h"

#include <cstddef>
#include <new>

namespace {
using Impl = signalsmith::stretch::SignalsmithStretch<float>;

struct Interleaved {
	float *data;
	int channels;
	struct Channel {
		float *data;
		int stride;
		float &operator[](int i) const { return data[size_t(i)*size_t(stride)]; }
	};
	Channel operator[](int c) const { return {data + c, channels}; }
};
}

struct kara_stretch {
	Impl impl;
	int channels;
	kara_stretch(int channels, int block, int interval) : impl(long(0x6b617261)), channels(channels) {
		impl.configure(channels, block, interval, false);
	}
};

extern "C" {
kara_stretch *kara_stretch_new(int channels, int block, int interval) {
	try {
		return new kara_stretch(channels, block, interval);
	} catch (...) {
		return nullptr;
	}
}
void kara_stretch_free(kara_stretch *s) { delete s; }
void kara_stretch_reset(kara_stretch *s) { s->impl.reset(); }
int kara_stretch_input_latency(const kara_stretch *s) { return s->impl.inputLatency(); }
int kara_stretch_output_latency(const kara_stretch *s) { return s->impl.outputLatency(); }
void kara_stretch_set_pitch(kara_stretch *s, float factor, float tonality_limit, int keep_formants) {
	s->impl.setTransposeFactor(factor, tonality_limit);
	s->impl.setFormantFactor(1, keep_formants != 0);
}
void kara_stretch_seek(kara_stretch *s, const float *in, int frames, double rate) {
	s->impl.seek(Interleaved{const_cast<float *>(in), s->channels}, frames, rate);
}
void kara_stretch_process(kara_stretch *s, const float *in, int in_frames, float *out, int out_frames) {
	s->impl.process(Interleaved{const_cast<float *>(in), s->channels}, in_frames, Interleaved{out, s->channels}, out_frames);
}
}
