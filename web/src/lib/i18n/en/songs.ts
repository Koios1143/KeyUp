import type zh from '../zh-Hant/songs';
import type { Same } from '../index';
export default {
  web: { ph: 'Title or artist, in your library or online', title: 'Online', tag: 'Online', keep: 'Add to library', keep_now: 'Keep in library', open: 'Open in {p}', searching: 'Searching YouTube and Bilibili', failed_h: 'Can’t search {p} right now.', none: 'Nothing found for “{q}” in your library or online' },
  search: 'Search songs', search_ph: 'Title or artist', search_hint: 'Title or artist', clear: 'Clear search', add: 'Add to queue', away: 'Stored in the song library. It downloads to this computer when you add it.', fetching: 'Downloading “{title}”. It joins the queue when ready.', sing: 'Sing now', add_next: 'Play next', queued: '“{title}” is #{n} in the queue', queued_now: '“{title}” is about to start', queued_next: '“{title}” is up next', favorite: 'Add to favorites', unfavorite: 'Remove from favorites', details: 'Song details', edit: 'Edit lyrics and pitch',
  sort: { label: 'Sort', recent: 'Recent', added: 'Date added', title: 'Title', artist: 'Artist', played: 'Times sung', difficulty: 'Difficulty' },
  all_langs: 'Language', lang: 'Language', filter_label: 'Filter', random: 'Random song',
  filter: { all: 'All', favorites: 'Favorites', unsung: 'Unsung', review: 'Check' },
  difficulty: 'Difficulty', bpm: 'BPM', duration: 'Length', range: 'Range', your_range: 'Your range', key_fit: 'Suggested key {key}', key_ok: 'The original key suits you', key_last: 'Last time: {key}', key_unknown: 'Sing a few songs to get key suggestions',
  best: 'Personal best', plays: 'Sung {n} {n|time|times}', never: 'Never sung', leaderboard: 'Leaderboard', no_scores: 'No scores yet', not_ready: 'Processing', simple: 'Simple mode: music, video and lyrics only, not scored', no_melody: 'No pitch guide, not scored', needs_review: 'Lyrics need checking',
  empty: 'Your library is empty', empty_hint: 'Paste a YouTube or Bilibili link, or choose music files on your computer.', first: 'Import your first song', no_match: 'No songs in your library match “{q}”', load_failed: 'Couldn’t load the library',
  keys: { move: 'Browse', add: 'Add', next: 'Play next', search: 'Search' }, preview_on: 'Preview on', preview_off: 'Preview off', recent_added: 'Recently added', fits_you: 'In your range', singer: 'Singer',
  listen: { title: 'Lyrics and preview', play: 'Play preview', pause: 'Pause preview', busy: 'Someone is singing. Previews play only when you press play', mic: 'Your microphone is on and would pick up the preview. Turn it off first' },
  no_artist: 'No artist', preview_volume: 'Preview volume', fresh: 'New', in_queue: '#{n} in queue', now: 'Playing', more_songs: 'Import more songs', estimated: 'estimated', sung: 'Sung {n} {n|time|times}', sung_more: 'Sung {n}+ times', unsung_you: 'You haven’t sung this yet', best_here: 'Your best, and the top score here', top: 'has the top score', someone: 'Deleted user',
  group: { today: 'Today', yesterday: 'Yesterday', week: 'Last 7 days', month: 'Last 30 days', older: 'Older', never: 'Never sung', level: 'Difficulty {n}', no_level: 'No difficulty' }, reason: { range: 'wide range', leaps: 'big leaps', speed: 'fast lyrics', runs: 'many vocal runs', long_notes: 'many long notes' },
  side: { title: 'Mics and phones', mic: 'Mic', phone: 'Phone mic', join: 'Join room', test: 'Test mic', test_stop: 'Stop test', devices: 'Change device' },
  pick: { start: 'Select songs', n: '{n} selected', none: 'Select songs', export: 'Export', add: 'Add to playlist', end: 'Stop selecting', toggle: 'Select' },
} satisfies Same<typeof zh>;
