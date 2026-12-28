import { describe, expect, it } from 'vitest';
import { fromRows, problem, toRows } from './ice';

const row = (urls: string, username = '', credential = '') => ({ urls, username, credential });
describe('connection servers', () => {
  it('finds the same problems as the server', () => {
    expect(problem(row(''))).toBeNull();
    expect(problem(row('stun:a.example:3478 stuns:b.example'))).toBeNull();
    expect(problem(row('turn:t.example:3478', 'u', 'p'))).toBeNull();
    for (const x of [row('a.example'), row('http://a.example'), row('stun:'), row('', 'u')])
      expect(problem(x)).toBe('bad');
    for (const x of [
      row('turn:t.example'),
      row('turns:t.example', 'u'),
      row('stun:a turn:t', '', 'p'),
    ])
      expect(problem(x)).toBe('need');
  });
  it('keeps every entry and drops blank rows', () => {
    const list = [
      { urls: ['stun:a', 'stun:b'], username: null, credential: null },
      { urls: ['turn:t'], username: 'u', credential: 'p' },
    ];
    expect(fromRows([...toRows(list), row(' ')])).toEqual(list);
    expect(fromRows([row('stun:a', 'x', 'y')])[0]).toEqual({
      urls: ['stun:a'],
      username: null,
      credential: null,
    });
  });
});
