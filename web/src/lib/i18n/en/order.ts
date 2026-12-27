import type zh from '../zh-Hant/order';
import type { Same } from '../index';
export default {
  title: 'Songs', link_failed: 'Couldn’t read this link. {why}', search_failed: 'Couldn’t search {p}. Try again', search_again: 'Try again', library: 'Library', web: 'Online', web_note: 'The first time takes about 2 minutes to prepare',
  nth: '#{n}', nth_label: '“{title}” is #{n} in the queue. View', playing: 'Playing',
  placed: 'Number {n} in the queue', placed_next: 'Up next',
  soon: 'Ready to sing in about {n} min. If its turn comes before that, the songs after it go first.', later: 'You can sing it once it’s ready. If its turn comes before that, the songs after it go first.', kept: 'It stays in the library after singing.',
  keep: 'Keep in library after singing', keep_h: 'No need to prepare it again next time', to_next: 'Play next', cast: 'Choose singers',
  
  status: { failed: 'Couldn’t prepare this song', ready: 'Ready to sing', checked: 'lyrics checked', checking: 'Listening to check the lyrics', preparing: 'Preparing', mins: 'about {n} min', unsure: 'Not sure about the lyrics. Choose one', no_lyrics: 'no lyrics', hidden: 'lyrics hidden' },
  count: '{n} / {m}', left: 'You can add {n} more', left_none: 'You’ve reached your limit. Sing one before adding more', full: 'The queue is full',
  lyrics: {
    title: 'Choose lyrics', heard: 'Compared with the singing in the song', unheard: 'Not compared with the singing yet. Sorted by length', match: '{n}% match', current: 'In use', same: 'Same length', longer: '{n} s longer', shorter: '{n} s shorter',
    sync: { word: 'Word timing', line: 'Line timing', none: 'No timing' }, use: 'Use this', preview: 'Preview', preview_close: 'Close', choose: 'Choose', transcribe: 'Transcribe the singing', transcribe_h: 'When the right lyrics can’t be found', hide: 'Hide lyrics', hide_h: 'When the video has its own subtitles', show: 'Show lyrics',
    paste: 'Paste your own', paste_h: 'Plain text or LRC', paste_do: 'Paste', paste_ph: 'Paste the full lyrics', more: 'Find other lyrics', more_ph: 'Title or artist', searching: 'Searching for lyrics', found_none: 'No other lyrics found',
    applied: 'Now using the lyrics from {name}', pasted: 'Now using the lyrics you pasted', hidden: 'Lyrics are hidden', shown: 'Lyrics are shown again', working: 'Switching to the lyrics from {name}　{n}%', working_own: 'Switching lyrics　{n}%', working_h: 'They change by themselves when ready. You can close this.', failed: 'Couldn’t use these lyrics. {why}',
    edited: 'These lyrics were edited by hand. Choosing others replaces the edits.', undo: 'Undo the last change', undone: 'Undone', full: 'Change the title or language, or search for other lyrics', no_access: 'Members choose the lyrics for this song.', load_failed: 'Couldn’t load the lyrics',
  },
  list: { title: 'Choose songs', limit: 'Up to {n} {n|song|songs} at once, set by the owner.', limit_left: 'You can add {n} more.', in_library: 'In library', picked: '{n} / {m} selected', picked_free: '{n} selected', add: 'Add to queue', reading: 'Reading the playlist', reading_link: 'Reading the link', none: 'No songs to add from this link', added: 'Added {n} {n|song|songs}', from_list: 'This video is part of a playlist', open_list: 'Choose songs from the playlist', dup: 'In the queue' },
} satisfies Same<typeof zh>;
