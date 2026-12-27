# phone-mic

A phone as a mic goes through here when the host uses native audio: uncompressed audio is sent straight to the host and into `ExternalMic` in `kara-audio`. Stages that play in the browser and online rooms use `lib/rtc` (WebRTC).

- `openPhoneMic({ stream, client, onstate })` starts sending; the returned `close()` ends it. It does not stop the tracks passed in; `track.enabled = false` sends silence.
- Audio goes from the audio thread directly to a background thread (`tap.worklet.ts` → `mic.worker.ts`), so a busy UI does not interrupt it.
- A dropped connection reconnects automatically and the score carries on. When rejected, `phase` is `closed` and the reason is in `error`.
- `latencyMs` is measured from capture on the phone to the host mixer. Browsers do not always report the real capture latency; an unreported one counts as 10 ms, so the actual value may be longer.
- When more than 150 ms of audio is backed up it is dropped and the host fills the gap, so latency does not accumulate.
- The phone does no feedback suppression. With "Play through speakers" on, the host's howling prevention handles it; it can still howl if the phone is too close to the speakers or the volume is too high.

For the packet format and rules see `docs/CONTRACTS.md`. Tests: `npx vitest run src/lib/phone-mic`.
