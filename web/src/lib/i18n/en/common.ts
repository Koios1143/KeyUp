import type zh from '../zh-Hant/common';
import type { Same } from '../index';
export default {
  /** 組合文字時用的標點。 */
  sep: { and: ', ', comma: ' · ', colon: ': ', stop: '. ', open: ' (', close: ')' },
  nav: 'Main menu', songs: 'Songs', import: 'Import', room: 'Room', settings: 'Settings', queue: 'Queue', stage: 'Stage', remote: 'Remote', me: 'Me',
  host: 'The host', host_playing: 'The host is playing a song. Previews are off until it stops', stage_soon: 'Returning to the stage in {n} s', stay: 'Stay here', open_stage: 'Open stage', sign_in: 'Sign in', sign_out: 'Sign out', cancel: 'Cancel', confirm: 'OK', save: 'Save', close: 'Close', back: 'Back', delete: 'Delete', edit: 'Edit', retry: 'Try again', more: 'More', loading: 'Loading', on: 'On', off: 'Off',
  play: 'Play', pause: 'Pause', restart: 'Restart', skip: 'Skip', skip_rest: { intro: 'Skip intro', interlude: 'Skip interlude', outro: 'Skip outro' }, key: 'Key', key_original: 'Original key', rate: 'Speed', mix: 'Mix', instrumental: 'Instrumental', lead: 'Lead vocals', backing: 'Backing vocals', mic: 'Mic',
  now_playing: 'Now playing', nothing_playing: 'Nothing playing', up_next: 'Up next', getting: 'Downloading {size}. Songs you import now will wait until it finishes.', getting_done: 'Download complete. You can import songs now.', getting_failed: '{n} {n|item|items} didn’t finish downloading.', getting_label: 'Download progress', scanning: 'Antivirus software may be checking the downloaded files. This continues automatically when it’s done.', getting_open: 'View downloads', offline: 'Lost connection to the server. Reconnecting', not_sent: 'You’re offline, so that wasn’t sent.', sent_later: 'You’re offline. “{title}” will be added when you reconnect.', page_failed: 'This page didn’t finish loading', page_failed_hint: 'Check your connection and try again.', cannot_connect: 'Can’t reach the server', cannot_connect_hint: 'Make sure the host computer is on and this device is on the same network.',
  not_found: 'Page not found', go_songs: 'Go to songs', songs_count: '{n} {n|song|songs}',
  lang: { unknown: 'Unknown', zh: 'Mandarin', yue: 'Cantonese', nan: 'Taiwanese', ja: 'Japanese', en: 'English', ko: 'Korean', other: 'Other' },
} satisfies Same<typeof zh>;
