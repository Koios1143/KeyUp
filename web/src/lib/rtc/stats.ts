export type Quality = 'unknown' | 'good' | 'fair' | 'poor';
export type Counters = {
  jbDelay: number;
  jbCount: number;
  received: number;
  lost: number;
  at: number;
};
export type Sample = {
  rttMs: number | null;
  jitterMs: number | null;
  jitterBufferMs: number | null;
  /** Loss rate of packets received here, 0 to 1 */
  loss: number | null;
  /** Loss rate reported by the other side */
  sendLoss: number | null;
  available: number | null;
  relay: boolean;
  counters: Counters;
};
type Any = Record<string, unknown>;
const num = (x: unknown) => (typeof x === 'number' && Number.isFinite(x) ? x : null);

/**
 * Extract the needed values from getStats results. Cumulative values are subtracted from the
 * previous ones to get the average over the latest interval.
 */
export function readStats(report: Iterable<Any>, prev?: Counters): Sample {
  const all = [...report],
    byId = new Map(all.map((r) => [r.id as string, r]));
  const inbound = all.find((r) => r.type === 'inbound-rtp' && r.kind === 'audio'),
    remote = all.find((r) => r.type === 'remote-inbound-rtp' && r.kind === 'audio');
  const transport = all.find((r) => r.type === 'transport'),
    pair =
      byId.get(transport?.selectedCandidatePairId as string) ??
      all.find((r) => r.type === 'candidate-pair' && r.nominated && r.state === 'succeeded');
  const local = pair && byId.get(pair.localCandidateId as string),
    peer = pair && byId.get(pair.remoteCandidateId as string);
  const c: Counters = {
    jbDelay: num(inbound?.jitterBufferDelay) ?? 0,
    jbCount: num(inbound?.jitterBufferEmittedCount) ?? 0,
    received: num(inbound?.packetsReceived) ?? 0,
    lost: num(inbound?.packetsLost) ?? 0,
    at: num(inbound?.timestamp) ?? 0,
  };
  const base =
    prev && c.received >= prev.received && c.jbCount >= prev.jbCount
      ? prev
      : { jbDelay: 0, jbCount: 0, received: 0, lost: 0, at: 0 };
  const emitted = c.jbCount - base.jbCount,
    got = c.received - base.received,
    gone = Math.max(0, c.lost - base.lost),
    rtt = num(pair?.currentRoundTripTime) ?? num(remote?.roundTripTime);
  return {
    rttMs: rtt === null ? null : rtt * 1000,
    jitterMs: inbound ? (num(inbound.jitter) ?? 0) * 1000 : null,
    jitterBufferMs: emitted > 0 ? ((c.jbDelay - base.jbDelay) / emitted) * 1000 : null,
    loss: got + gone > 0 ? gone / (got + gone) : null,
    sendLoss: num(remote?.fractionLost),
    available: num(pair?.availableOutgoingBitrate),
    relay: local?.candidateType === 'relay' || peer?.candidateType === 'relay',
    counters: c,
  };
}
export function quality(s: Pick<Sample, 'rttMs' | 'loss' | 'jitterMs'> | null): Quality {
  if (!s || s.rttMs === null) return 'unknown';
  const loss = s.loss ?? 0,
    jitter = s.jitterMs ?? 0;
  if (s.rttMs > 250 || loss > 0.05 || jitter > 40) return 'poor';
  return s.rttMs > 100 || loss > 0.015 || jitter > 15 ? 'fair' : 'good';
}
export const MIN_BITRATE = 32_000;
/**
 * Drop quickly under heavy loss and rise slowly when clean, without exceeding the user's limit or
 * 80% of the estimated bandwidth.
 */
export function nextBitrate(
  now: number,
  cap: number,
  s: Pick<Sample, 'sendLoss' | 'available'>,
): number {
  const loss = s.sendLoss ?? 0,
    room = s.available ? Math.max(MIN_BITRATE, s.available * 0.8) : cap,
    top = Math.min(cap, room);
  const next =
    loss > 0.1 ? now * 0.6 : loss > 0.03 ? now * 0.85 : loss < 0.01 ? now * 1.15 + 2000 : now;
  return Math.round(Math.min(top, Math.max(MIN_BITRATE, next)));
}
