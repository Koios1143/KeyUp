import { expect, it } from 'vitest';
import { DockTimer, zone } from './dock';

it('shows only while the mouse is in the lower part of the screen', () => {
  const d = new DockTimer();
  expect(d.move(false)).toBeNull();
  expect(d.move(false)).toBeNull();
  expect(d.move(true)).toBeGreaterThan(1000);
  expect(d.move(true)).toBeGreaterThan(1000);
  expect(d.move(false)).toBeLessThan(300);
  expect(d.move(false)).toBeNull();
  expect(d.move(true)).toBeGreaterThan(1000);
});
it('hides when the mouse leaves the window', () => {
  const d = new DockTimer();
  expect(d.leave()).toBeNull();
  d.move(true);
  expect(d.leave()).toBeLessThan(300);
  expect(d.leave()).toBeNull();
});
it('reaches a little above the controls, but never past the middle', () => {
  expect(zone(1000, 0)).toBe(180);
  expect(zone(1000, 200)).toBe(240);
  expect(zone(400, 300)).toBe(200);
});
