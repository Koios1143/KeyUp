import './text-codec.js';
/* @ts-self-types="./kara.d.ts" */

/**
 * Removes leaked playback from the microphone, and marks pitch frames that are only leakage.
 */
export class BleedCanceller {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        BleedCancellerFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_bleedcanceller_free(ptr, 0);
    }
    /**
     * Tell the guard which pitch the guide vocal is playing (frames of the last `push`).
     * @param {PitchDetector} guide
     */
    addGuide(guide) {
        _assertClass(guide, PitchDetector);
        wasm.bleedcanceller_addGuide(this.__wbg_ptr, guide.__wbg_ptr);
    }
    /**
     * @returns {number}
     */
    erleDb() {
        const ret = wasm.bleedcanceller_erleDb(this.__wbg_ptr);
        return ret;
    }
    /**
     * Make leaked frames of the microphone's detector unvoiced. Call after its `push`.
     * @param {PitchDetector} mic
     */
    filter(mic) {
        _assertClass(mic, PitchDetector);
        wasm.bleedcanceller_filter(this.__wbg_ptr, mic.__wbg_ptr);
    }
    /**
     * Delay added to the microphone signal; subtract it from the pitch timestamps.
     * @returns {number}
     */
    latencyMs() {
        const ret = wasm.bleedcanceller_latencyMs(this.__wbg_ptr);
        return ret;
    }
    /**
     * How far the signal is above expected leakage; above about 10 dB somebody is singing.
     * @returns {number}
     */
    nearEndDb() {
        const ret = wasm.bleedcanceller_nearEndDb(this.__wbg_ptr);
        return ret;
    }
    /**
     * @param {number} sample_rate
     * @param {number} max_delay_ms
     */
    constructor(sample_rate, max_delay_ms) {
        const ret = wasm.bleedcanceller_new(sample_rate, max_delay_ms);
        this.__wbg_ptr = ret;
        BleedCancellerFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * In place. `left` and `right` are the samples sent to the speakers in the same period.
     * @param {Float32Array} mic
     * @param {Float32Array | number[]} left
     * @param {Float32Array | number[]} right
     */
    process(mic, left, right) {
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passArrayF32ToWasm0(mic, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(left, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArrayF32ToWasm0(right, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 4, 4); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        wasm.bleedcanceller_process(this.__wbg_ptr, ptr0, len0, mic, ptr1, len1, ptr2, len2);
    }
    reset() {
        wasm.bleedcanceller_reset(this.__wbg_ptr);
    }
}
if (Symbol.dispose) BleedCanceller.prototype[Symbol.dispose] = BleedCanceller.prototype.free;

/**
 * Streaming pitch detection, one frame per 10 ms.
 */
export class PitchDetector {
    static __wrap(ptr) {
        const obj = Object.create(PitchDetector.prototype);
        obj.__wbg_ptr = ptr;
        PitchDetectorFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        PitchDetectorFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_pitchdetector_free(ptr, 0);
    }
    /**
     * @param {number} i
     * @returns {number}
     */
    confidence(i) {
        const ret = wasm.pitchdetector_confidence(this.__wbg_ptr, i);
        return ret;
    }
    /**
     * All frames as [t_ms, midi, confidence, rms_db, …]; allocates a new array.
     * @returns {Float64Array}
     */
    frames() {
        const ret = wasm.pitchdetector_frames(this.__wbg_ptr);
        var v1 = getArrayF64FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 8, 8);
        return v1;
    }
    /**
     * @returns {number}
     */
    latencyMs() {
        const ret = wasm.pitchdetector_latencyMs(this.__wbg_ptr);
        return ret;
    }
    /**
     * For microphones: also uses a small network, which finds the singer below music and noise.
     * @param {number} sample_rate
     * @returns {PitchDetector}
     */
    static listening(sample_rate) {
        const ret = wasm.pitchdetector_listening(sample_rate);
        return PitchDetector.__wrap(ret);
    }
    /**
     * NaN when unvoiced.
     * @param {number} i
     * @returns {number}
     */
    midi(i) {
        const ret = wasm.pitchdetector_midi(this.__wbg_ptr, i);
        return ret;
    }
    /**
     * @param {number} sample_rate
     */
    constructor(sample_rate) {
        const ret = wasm.pitchdetector_new(sample_rate);
        this.__wbg_ptr = ret;
        PitchDetectorFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * Feed mono samples (any length). Returns how many frames are now readable; frames of the
     * previous call are discarded.
     * @param {Float32Array | number[]} mono
     * @returns {number}
     */
    push(mono) {
        const ptr0 = passArrayF32ToWasm0(mono, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.pitchdetector_push(this.__wbg_ptr, ptr0, len0);
        return ret >>> 0;
    }
    reset() {
        wasm.pitchdetector_reset(this.__wbg_ptr);
    }
    /**
     * @param {number} i
     * @returns {number}
     */
    rmsDb(i) {
        const ret = wasm.pitchdetector_rmsDb(this.__wbg_ptr, i);
        return ret;
    }
    /**
     * For a microphone that hears several voices: up to four pitches to look for from now on.
     * An empty list goes back to the clearest sound.
     * @param {Float32Array | number[]} midi
     */
    setExpected(midi) {
        const ptr0 = passArrayF32ToWasm0(midi, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.pitchdetector_setExpected(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * @param {number} db
     */
    setGateDb(db) {
        wasm.pitchdetector_setGateDb(this.__wbg_ptr, db);
    }
    /**
     * Milliseconds of audio since the start, at the centre of the analysed window.
     * @param {number} i
     * @returns {number}
     */
    tMs(i) {
        const ret = wasm.pitchdetector_tMs(this.__wbg_ptr, i);
        return ret;
    }
}
if (Symbol.dispose) PitchDetector.prototype[Symbol.dispose] = PitchDetector.prototype.free;

export class Scorer {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        ScorerFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_scorer_free(ptr, 0);
    }
    /**
     * ScoreResult JSON. Frees the scorer; do not use it afterwards.
     * @returns {string}
     */
    finish() {
        let deferred2_0;
        let deferred2_1;
        try {
            const ptr = this.__destroy_into_raw();
            const ret = wasm.scorer_finish(ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * `chart`: Chart JSON. `part`: "a"…"d" or "all". `difficulty`: "easy", "normal" or "hard".
     * `reference`: optional F0Track JSON, used for the expression score.
     * @param {string} chart
     * @param {string} part
     * @param {number} key
     * @param {string} difficulty
     * @param {string | null} [reference]
     */
    constructor(chart, part, key, difficulty, reference) {
        const val5 = +key;
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3;
        try {
            ptr0 = passStringToWasm0(chart, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(part, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(difficulty, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = isLikeNone(reference) ? 0 : passStringToWasm0(reference, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len3 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 1, 1); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.scorer_new(ptr0, len0, ptr1, len1, val5, ptr2, len2, ptr3, len3);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        this.__wbg_ptr = ret[0];
        ScorerFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * `t_ms` is song time with latency removed; `midi` is NaN when unvoiced. Push unvoiced frames
     * too. Returns LiveScore JSON about five times per second, otherwise undefined.
     * @param {number} t_ms
     * @param {number} midi
     * @param {number} confidence
     * @param {number} rms_db
     * @returns {string | undefined}
     */
    push(t_ms, midi, confidence, rms_db) {
        const ret = wasm.scorer_push(this.__wbg_ptr, t_ms, midi, confidence, rms_db);
        if (ret[3]) {
            throw takeFromExternrefTable0(ret[2]);
        }
        let v1;
        if (ret[0] !== 0) {
            v1 = getStringFromWasm0(ret[0], ret[1]);
            wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        }
        return v1;
    }
    /**
     * @param {number} ms
     */
    seek(ms) {
        wasm.scorer_seek(this.__wbg_ptr, ms);
    }
    /**
     * @param {number} key
     */
    setKey(key) {
        wasm.scorer_setKey(this.__wbg_ptr, key);
    }
    /**
     * @param {number} rate
     */
    setRate(rate) {
        wasm.scorer_setRate(this.__wbg_ptr, rate);
    }
}
if (Symbol.dispose) Scorer.prototype[Symbol.dispose] = Scorer.prototype.free;

/**
 * Vocal effects for one microphone. Create one per microphone; feed the pitch detector from the
 * input, never from the output.
 */
export class VoiceChain {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        VoiceChainFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_voicechain_free(ptr, 0);
    }
    /**
     * Howling was found within the last five seconds.
     * @returns {boolean}
     */
    get feedbackActive() {
        const ret = wasm.voicechain_feedbackActive(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * Frequency of the last howl found, 0 if none.
     * @returns {number}
     */
    get feedbackHz() {
        const ret = wasm.voicechain_feedbackHz(this.__wbg_ptr);
        return ret;
    }
    /**
     * Delay of the voice itself: 0, or 20 ms while tune or voice change is on.
     * @returns {number}
     */
    latencyMs() {
        const ret = wasm.voicechain_latencyMs(this.__wbg_ptr);
        return ret;
    }
    /**
     * @param {number} sample_rate
     */
    constructor(sample_rate) {
        const ret = wasm.voicechain_new(sample_rate);
        this.__wbg_ptr = ret;
        VoiceChainFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * Mono in, stereo out. All arrays must have the same length.
     * @param {Float32Array | number[]} input
     * @param {Float32Array} left
     * @param {Float32Array} right
     */
    process(input, left, right) {
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passArrayF32ToWasm0(input, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(left, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArrayF32ToWasm0(right, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 4, 4); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        wasm.voicechain_process(this.__wbg_ptr, ptr0, len0, ptr1, len1, left, ptr2, len2, right);
    }
    /**
     * Protection against howling, for voices that come out of loudspeakers.
     * @param {boolean} on
     */
    setFeedbackGuard(on) {
        wasm.voicechain_setFeedbackGuard(this.__wbg_ptr, on);
    }
    /**
     * VoiceFx JSON; missing fields take their defaults. Changes glide, so this can follow a
     * slider.
     * @param {string} fx
     */
    setFx(fx) {
        const ptr0 = passStringToWasm0(fx, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.voicechain_setFx(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Semitones by which the playback is transposed.
     * @param {number} key
     */
    setKey(key) {
        wasm.voicechain_setKey(this.__wbg_ptr, key);
    }
    /**
     * Song time the singer was hearing when the next input sample was sung, and playback speed.
     * NaN while paused. Runs on by itself; call it after start, pause, jump and speed change.
     * @param {number} song_ms
     * @param {number} rate
     */
    setPosition(song_ms, rate) {
        wasm.voicechain_setPosition(this.__wbg_ptr, song_ms, rate);
    }
    /**
     * Melody, key and tempo for tune, harmony and echo in time. `chart`: Chart JSON. `key`: such
     * as "C#m". Call it when a song is loaded, not on every block.
     * @param {string | null} [chart]
     * @param {string | null} [key]
     * @param {number | null} [bpm]
     */
    setSong(chart, key, bpm) {
        const val3 = +(isLikeNone(bpm) ? Number.MAX_SAFE_INTEGER : Math.fround(bpm));
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = isLikeNone(chart) ? 0 : passStringToWasm0(chart, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = isLikeNone(key) ? 0 : passStringToWasm0(key, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.voicechain_setSong(this.__wbg_ptr, ptr0, len0, ptr1, len1, val3);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Only echo, reverb and harmony come out. For singers who hear themselves through the audio
     * interface; tune and voice change are ignored.
     * @param {boolean} on
     */
    setWetOnly(on) {
        wasm.voicechain_setWetOnly(this.__wbg_ptr, on);
    }
}
if (Symbol.dispose) VoiceChain.prototype[Symbol.dispose] = VoiceChain.prototype.free;

/**
 * VocalRange JSON from Note[] JSON, or undefined without usable notes.
 * @param {string} notes
 * @returns {string | undefined}
 */
export function analyzeRange(notes) {
    const ptr0 = passStringToWasm0(notes, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.analyzeRange(ptr0, len0);
    if (ret[3]) {
        throw takeFromExternrefTable0(ret[2]);
    }
    let v2;
    if (ret[0] !== 0) {
        v2 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v2;
}

/**
 * 1–10 from Chart JSON.
 * @param {string} chart
 * @returns {number}
 */
export function estimateDifficulty(chart) {
    const ptr0 = passStringToWasm0(chart, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.estimateDifficulty(ptr0, len0);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0];
}

/**
 * VoiceFx JSON of a preset such as "karaoke" or "robot".
 * @param {string} name
 * @returns {string}
 */
export function fxPreset(name) {
    let deferred3_0;
    let deferred3_1;
    try {
        const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.fxPreset(ptr0, len0);
        var ptr2 = ret[0];
        var len2 = ret[1];
        if (ret[3]) {
            ptr2 = 0; len2 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred3_0 = ptr2;
        deferred3_1 = len2;
        return getStringFromWasm0(ptr2, len2);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * Semitones (-6…6) from two VocalRange JSON strings.
 * @param {string} song
 * @param {string} singer
 * @returns {number}
 */
export function suggestKey(song, singer) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(song, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(singer, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.suggestKey(ptr0, len0, ptr1, len1);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0];
}

/**
 * "C#m", 2 → "D#m"; undefined when the key is not recognised.
 * @param {string} key
 * @param {number} semitones
 * @returns {string | undefined}
 */
export function transposeKeyName(key, semitones) {
    const val2 = +semitones;
    const ptr0 = passStringToWasm0(key, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.transposeKeyName(ptr0, len0, val2);
    let v3;
    if (ret[0] !== 0) {
        v3 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v3;
}
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg_Error_208446807d0d1e30: function(arg0, arg1) {
            const ret = Error(getStringFromWasm0(arg0, arg1));
            return ret;
        },
        __wbg___wbindgen_copy_to_typed_array_680b191e71920dc1: function(arg0, arg1, arg2) {
            new Uint8Array(arg2.buffer, arg2.byteOffset, arg2.byteLength).set(getArrayU8FromWasm0(arg0, arg1));
        },
        __wbg___wbindgen_throw_4c88d8bf264fd984: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            table.set(0, undefined);
            table.set(1024, undefined);
            table.set(1025, null);
            table.set(1026, true);
            table.set(1027, false);
        },
    };
    return {
        __proto__: null,
        "./kara_bg.js": import0,
    };
}

const BleedCancellerFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_bleedcanceller_free(ptr, 1));
const PitchDetectorFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_pitchdetector_free(ptr, 1));
const ScorerFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_scorer_free(ptr, 1));
const VoiceChainFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_voicechain_free(ptr, 1));

function _assertClass(instance, klass) {
    if (!(instance instanceof klass)) {
        throw new Error(`expected instance of ${klass.name}`);
    }
}

function getArrayF64FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getFloat64ArrayMemory0().subarray(ptr / 8, ptr / 8 + len);
}

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

let cachedFloat32ArrayMemory0 = null;
function getFloat32ArrayMemory0() {
    if (cachedFloat32ArrayMemory0 === null || cachedFloat32ArrayMemory0.byteLength === 0) {
        cachedFloat32ArrayMemory0 = new Float32Array(wasm.memory.buffer);
    }
    return cachedFloat32ArrayMemory0;
}

let cachedFloat64ArrayMemory0 = null;
function getFloat64ArrayMemory0() {
    if (cachedFloat64ArrayMemory0 === null || cachedFloat64ArrayMemory0.byteLength === 0) {
        cachedFloat64ArrayMemory0 = new Float64Array(wasm.memory.buffer);
    }
    return cachedFloat64ArrayMemory0;
}

function getStringFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return decodeText(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

function isLikeNone(x) {
    return x === undefined || x === null;
}

function passArrayF32ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 4, 4) >>> 0;
    getFloat32ArrayMemory0().set(arg, ptr / 4);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeFromExternrefTable0(idx) {
    const value = wasm.__wbindgen_externrefs.get(idx);
    wasm.__externref_table_dealloc(idx);
    return value;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(bytes) {
    numBytesDecoded += bytes.length;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
        cachedTextDecoder.decode();
        numBytesDecoded = bytes.length;
    }
    return cachedTextDecoder.decode(bytes);
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedFloat32ArrayMemory0 = null;
    cachedFloat64ArrayMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (!module.ok) {
            throw new Error(`failed to fetch Wasm: ${module.status} ${module.statusText} fetching '${module.url}'`);
        }

        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

let __wbg_init_promise;
async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;
    if (__wbg_init_promise === undefined) {
        __wbg_init_promise = __wbg_init_once(module_or_path);
        __wbg_init_promise.catch(() => { __wbg_init_promise = undefined; });
    }
    return __wbg_init_promise;
}

async function __wbg_init_once(module_or_path) {

    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('kara_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
