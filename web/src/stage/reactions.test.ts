import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { reactionOf } from '@/lib/rtc/reactions';
import { enough, FLOAT_MAX, Reactions } from './reactions.svelte';

const who = (id: string) => ({ id, name: id }) as never;
describe('reactions on the stage', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());
  it('floats away, and names the sender only once while they keep pressing', () => {
    const r = new Reactions();
    r.add('heart', 'm1', who('a'), true, 0);
    r.add('heart', 'm1', who('a'), true, 200);
    r.add('heart', 'm2', who('b'), true, 210);
    expect(r.floats.map((f) => !!f.who)).toEqual([true, false, true]);
    expect(r.floats[0].x < 0.5).toBe(r.floats[1].x < 0.5);
    expect(r.floats.every((f) => f.x < 0.16 || f.x > 0.84)).toBe(true);
    vi.advanceTimersByTime(5000);
    expect(r.floats).toEqual([]);
  });
  it('never draws more than the limit', () => {
    const r = new Reactions();
    for (let i = 0; i < 200; i++) r.add('clap', 'm1', who('a'), true, i);
    expect(r.floats).toHaveLength(FLOAT_MAX);
  });
  it('grows when several people press the same one, counts on, then rests', () => {
    const r = new Reactions();
    for (let i = 0; i < 5; i++)
      r.add('fire', i % 2 ? 'm1' : 'm2', who(i % 2 ? 'a' : 'b'), true, i * 50);
    expect(r.burst).toBeNull();
    r.add('fire', 'm1', who('a'), true, 300);
    expect(r.burst).toMatchObject({ id: 'fire', count: 6 });
    expect(r.burst!.people).toHaveLength(2);
    r.add('fire', 'm3', who('c'), true, 400);
    r.add('heart', 'm3', who('c'), true, 400);
    expect(r.burst).toMatchObject({ count: 7 });
    expect(r.burst!.people).toHaveLength(3);
    vi.advanceTimersByTime(6000);
    expect(r.burst).toBeNull();
    for (let i = 0; i < 8; i++) r.add('fire', i % 2 ? 'm1' : 'm2', who('a'), true, 4200 + i);
    expect(r.burst).toBeNull();
    r.clear();
  });
  it('only floats when the host turned the big effect off', () => {
    const r = new Reactions();
    for (let i = 0; i < 20; i++) r.add('fire', i % 2 ? 'm1' : 'm2', who('a'), false, i);
    expect(r.burst).toBeNull();
    expect(r.floats).toHaveLength(20);
    r.clear();
  });
  it('one person alone has to press a lot', () => {
    expect(enough(6, 1)).toBe(false);
    expect(enough(14, 1)).toBe(true);
    expect(enough(6, 2)).toBe(true);
  });
  it('understands phones with the previous version and refuses other text', () => {
    expect(reactionOf('star')).toBe('party');
    expect(reactionOf('clap')).toBe('clap');
    expect(reactionOf('toString')).toBeNull();
    expect(reactionOf('hello')).toBeNull();
  });
});
