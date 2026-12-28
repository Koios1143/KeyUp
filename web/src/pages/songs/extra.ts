import { queueCan } from '@/app/queue/queue';
import { api, get, type Profile, type Song } from '@/lib/api';
import type { Beats } from '@/lib/api/types/Beats';
import type { DifficultyParts } from '@/lib/api/types/DifficultyParts';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { board } from '../leaderboard/ranking';

export type Reason = 'range' | 'leaps' | 'speed' | 'runs' | 'long_notes';
/** What makes it hard: the highest one or two factors, with no explanation when none stands out. */
export function reasons(p: DifficultyParts | null | undefined): Reason[] {
  if (!p) return [];
  return (['range', 'leaps', 'speed', 'runs', 'long_notes'] as const)
    .filter((k) => p[k] >= 0.4)
    .sort((a, b) => p[b] - p[a])
    .slice(0, 2);
}
export const why = (s: Song) => reasons(s.difficulty_parts);

/** "Play next" is possible: a song is being sung and the room allows it. */
export const mayInsert = () => {
  const c = queueCan(room.room, room.memberId, room.online);
  return !!room.current && !c.add && !c.insert;
};

const beats = new Map<string, Promise<Beats | null>>();
/**
 * Beats of the song. Returns null when they cannot be found, and the screen then does not follow
 * the beat.
 */
export function beatsOf(id: string): Promise<Beats | null> {
  const old = beats.get(id);
  if (old) return old;
  if (beats.size > 60) beats.delete(beats.keys().next().value!);
  const p = get<Beats>(`/songs/${id}/beats`).then(
    (b) =>
      b?.beats_ms?.length ? { beats_ms: b.beats_ms, downbeats_ms: b.downbeats_ms ?? [] } : null,
    () => {
      beats.delete(id);
      return null;
    },
  );
  beats.set(id, p);
  return p;
}
/** The highest score for this song on this host. Null without scores or permission. */
export type Top = { profile: Profile | null; total: number; mine: boolean };
const people = new Map<string, Promise<Profile | null>>();
export async function topOf(id: string): Promise<Top | null> {
  const p = board(await api.leaderboard(id).catch(() => []))[0]?.perf;
  if (!p?.profile_id) return null;
  const who = p.profile_id;
  if (!people.has(who))
    people.set(
      who,
      api.profile(who).catch(() => (people.delete(who), null)),
    );
  return {
    profile: await people.get(who)!,
    total: p.score!.total,
    mine: who === session.me?.profile.id,
  };
}
export const isNew = (s: Song, now: number) => !s.play_count && now - s.added_at < 7 * 864e5;
