/* tslint:disable */
/* eslint-disable */

/**
 * Removes leaked playback from the microphone, and marks pitch frames that are only leakage.
 */
export class BleedCanceller {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Tell the guard which pitch the guide vocal is playing (frames of the last `push`).
     */
    addGuide(guide: PitchDetector): void;
    erleDb(): number;
    /**
     * Make leaked frames of the microphone's detector unvoiced. Call after its `push`.
     */
    filter(mic: PitchDetector): void;
    /**
     * Delay added to the microphone signal; subtract it from the pitch timestamps.
     */
    latencyMs(): number;
    /**
     * How far the signal is above expected leakage; above about 10 dB somebody is singing.
     */
    nearEndDb(): number;
    constructor(sample_rate: number, max_delay_ms: number);
    /**
     * In place. `left` and `right` are the samples sent to the speakers in the same period.
     */
    process(mic: Float32Array, left: Float32Array | number[], right: Float32Array | number[]): void;
    reset(): void;
}

/**
 * Streaming pitch detection, one frame per 10 ms.
 */
export class PitchDetector {
    free(): void;
    [Symbol.dispose](): void;
    confidence(i: number): number;
    /**
     * All frames as [t_ms, midi, confidence, rms_db, …]; allocates a new array.
     */
    frames(): Float64Array;
    latencyMs(): number;
    /**
     * For microphones: also uses a small network, which finds the singer below music and noise.
     */
    static listening(sample_rate: number): PitchDetector;
    /**
     * NaN when unvoiced.
     */
    midi(i: number): number;
    constructor(sample_rate: number);
    /**
     * Feed mono samples (any length). Returns how many frames are now readable; frames of the
     * previous call are discarded.
     */
    push(mono: Float32Array | number[]): number;
    reset(): void;
    rmsDb(i: number): number;
    /**
     * For a microphone that hears several voices: up to four pitches to look for from now on.
     * An empty list goes back to the clearest sound.
     */
    setExpected(midi: Float32Array | number[]): void;
    setGateDb(db: number): void;
    /**
     * Milliseconds of audio since the start, at the centre of the analysed window.
     */
    tMs(i: number): number;
}

export class Scorer {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * ScoreResult JSON. Frees the scorer; do not use it afterwards.
     */
    finish(): string;
    /**
     * `chart`: Chart JSON. `part`: "a"…"d" or "all". `difficulty`: "easy", "normal" or "hard".
     * `reference`: optional F0Track JSON, used for the expression score.
     */
    constructor(chart: string, part: string, key: number, difficulty: string, reference?: string | null);
    /**
     * `t_ms` is song time with latency removed; `midi` is NaN when unvoiced. Push unvoiced frames
     * too. Returns LiveScore JSON about five times per second, otherwise undefined.
     */
    push(t_ms: number, midi: number, confidence: number, rms_db: number): string | undefined;
    seek(ms: number): void;
    setKey(key: number): void;
    setRate(rate: number): void;
}

/**
 * Vocal effects for one microphone. Create one per microphone; feed the pitch detector from the
 * input, never from the output.
 */
export class VoiceChain {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Delay of the voice itself: 0, or 20 ms while tune or voice change is on.
     */
    latencyMs(): number;
    constructor(sample_rate: number);
    /**
     * Mono in, stereo out. All arrays must have the same length.
     */
    process(input: Float32Array | number[], left: Float32Array, right: Float32Array): void;
    /**
     * Protection against howling, for voices that come out of loudspeakers.
     */
    setFeedbackGuard(on: boolean): void;
    /**
     * VoiceFx JSON; missing fields take their defaults. Changes glide, so this can follow a
     * slider.
     */
    setFx(fx: string): void;
    /**
     * Semitones by which the playback is transposed.
     */
    setKey(key: number): void;
    /**
     * Song time the singer was hearing when the next input sample was sung, and playback speed.
     * NaN while paused. Runs on by itself; call it after start, pause, jump and speed change.
     */
    setPosition(song_ms: number, rate: number): void;
    /**
     * Melody, key and tempo for tune, harmony and echo in time. `chart`: Chart JSON. `key`: such
     * as "C#m". Call it when a song is loaded, not on every block.
     */
    setSong(chart?: string | null, key?: string | null, bpm?: number | null): void;
    /**
     * Only echo, reverb and harmony come out. For singers who hear themselves through the audio
     * interface; tune and voice change are ignored.
     */
    setWetOnly(on: boolean): void;
    /**
     * Howling was found within the last five seconds.
     */
    readonly feedbackActive: boolean;
    /**
     * Frequency of the last howl found, 0 if none.
     */
    readonly feedbackHz: number;
}

/**
 * VocalRange JSON from Note[] JSON, or undefined without usable notes.
 */
export function analyzeRange(notes: string): string | undefined;

/**
 * 1–10 from Chart JSON.
 */
export function estimateDifficulty(chart: string): number;

/**
 * VoiceFx JSON of a preset such as "karaoke" or "robot".
 */
export function fxPreset(name: string): string;

/**
 * Semitones (-6…6) from two VocalRange JSON strings.
 */
export function suggestKey(song: string, singer: string): number;

/**
 * "C#m", 2 → "D#m"; undefined when the key is not recognised.
 */
export function transposeKeyName(key: string, semitones: number): string | undefined;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_bleedcanceller_free: (a: number, b: number) => void;
    readonly __wbg_pitchdetector_free: (a: number, b: number) => void;
    readonly __wbg_scorer_free: (a: number, b: number) => void;
    readonly __wbg_voicechain_free: (a: number, b: number) => void;
    readonly analyzeRange: (a: number, b: number) => [number, number, number, number];
    readonly bleedcanceller_addGuide: (a: number, b: number) => void;
    readonly bleedcanceller_erleDb: (a: number) => number;
    readonly bleedcanceller_filter: (a: number, b: number) => void;
    readonly bleedcanceller_latencyMs: (a: number) => number;
    readonly bleedcanceller_nearEndDb: (a: number) => number;
    readonly bleedcanceller_new: (a: number, b: number) => number;
    readonly bleedcanceller_process: (a: number, b: number, c: number, d: any, e: number, f: number, g: number, h: number) => void;
    readonly bleedcanceller_reset: (a: number) => void;
    readonly estimateDifficulty: (a: number, b: number) => [number, number, number];
    readonly fxPreset: (a: number, b: number) => [number, number, number, number];
    readonly pitchdetector_confidence: (a: number, b: number) => number;
    readonly pitchdetector_frames: (a: number) => [number, number];
    readonly pitchdetector_latencyMs: (a: number) => number;
    readonly pitchdetector_listening: (a: number) => number;
    readonly pitchdetector_midi: (a: number, b: number) => number;
    readonly pitchdetector_new: (a: number) => number;
    readonly pitchdetector_push: (a: number, b: number, c: number) => number;
    readonly pitchdetector_reset: (a: number) => void;
    readonly pitchdetector_rmsDb: (a: number, b: number) => number;
    readonly pitchdetector_setExpected: (a: number, b: number, c: number) => void;
    readonly pitchdetector_setGateDb: (a: number, b: number) => void;
    readonly pitchdetector_tMs: (a: number, b: number) => number;
    readonly scorer_finish: (a: number) => [number, number, number, number];
    readonly scorer_new: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number, number];
    readonly scorer_push: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly scorer_seek: (a: number, b: number) => void;
    readonly scorer_setKey: (a: number, b: number) => void;
    readonly scorer_setRate: (a: number, b: number) => void;
    readonly suggestKey: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly transposeKeyName: (a: number, b: number, c: number) => [number, number];
    readonly voicechain_feedbackActive: (a: number) => number;
    readonly voicechain_feedbackHz: (a: number) => number;
    readonly voicechain_latencyMs: (a: number) => number;
    readonly voicechain_new: (a: number) => number;
    readonly voicechain_process: (a: number, b: number, c: number, d: number, e: number, f: any, g: number, h: number, i: any) => void;
    readonly voicechain_setFeedbackGuard: (a: number, b: number) => void;
    readonly voicechain_setFx: (a: number, b: number, c: number) => [number, number];
    readonly voicechain_setKey: (a: number, b: number) => void;
    readonly voicechain_setPosition: (a: number, b: number, c: number) => void;
    readonly voicechain_setSong: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number];
    readonly voicechain_setWetOnly: (a: number, b: number) => void;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
