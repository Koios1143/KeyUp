import { expect, test } from 'vitest';
import { find, SECTIONS } from './sections';

const files = import.meta.glob('./*.svelte', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;
const VIEW: Record<string, string[]> = {
  scenario: ['Scenario'],
  audio: ['Audio'],
  scoring: ['Scoring'],
  models: ['Models', 'Hardware'],
  share: ['Share', 'LibraryHost', 'Compute'],
  import: ['Importing', 'MusicServers', 'YtDlp'],
  appearance: ['Appearance', 'Backgrounds', 'StageLayout'],
  network: ['Network', 'Ice'],
  party: ['Party'],
  users: ['Users'],
  library: ['Library', 'Backup'],
  api: ['ApiInfo', 'Tokens'],
  about: ['About'],
};
/** Item ids written explicitly in the components. */
const used = (name: string) =>
  [
    ...files[`./${name}.svelte`].matchAll(
      /<(?:Row|Switch|TextRow)\s+id="(\w+)"|render (?:range|pick)\('(\w+)'/g,
    ),
  ].map((m) => m[1] ?? m[2]);

test('每個分類畫面上的設定都能在該分類搜尋到', () => {
  for (const s of SECTIONS.filter((x) => !x.href)) {
    expect(VIEW[s.id], s.id).toBeDefined();
    for (const id of VIEW[s.id].flatMap(used).filter((x) => x !== 'desktop'))
      expect(s.items as string[], `${s.id}/${id}`).toContain(id);
  }
});
test('出現在兩處的設定，兩處都會列出', () => {
  const at = (q: string, id: string) =>
    find(q, true)
      .filter((x) => x.id === id)
      .map((x) => x.section)
      .sort();
  expect(at('訪客', 'f_guests')).toEqual(['scenario', 'users']);
  expect(at('評分', 'f_scoring')).toEqual(['scenario', 'scoring']);
  expect(at('公開 API', 'f_public_api')).toEqual(['api', 'scenario']);
});
test('成員能找到自己的演唱設定，但找不到擁有者的設定', () => {
  expect(find('錄音', false).map((x) => x.section)).toEqual(['personal']);
  expect(find('PIN', false).some((x) => x.section === 'personal')).toBe(true);
  expect(find('待唱', false).map((x) => x.id)).toEqual(['stage_back']);
});
