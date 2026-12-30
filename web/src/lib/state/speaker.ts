/**
 * iPhones silence Web Audio when the ring switch is on silent, unlike music and video. Saying that
 * this is playback makes it heard. A microphone cannot be opened in that state, so go back to
 * 'auto' as soon as the sound stops or a microphone is wanted. Other browsers do not have this
 * setting and need nothing.
 */
export function playback(on: boolean) {
  const s = (globalThis.navigator as { audioSession?: { type: string } } | undefined)?.audioSession;
  if (s) s.type = on ? 'playback' : 'auto';
}
