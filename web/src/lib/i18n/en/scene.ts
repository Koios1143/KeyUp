import type zh from '../zh-Hant/scene';
import type { Same } from '../index';
export default {
  title: 'How it’s used', now: 'In use', open: 'How it’s used: {name}', pick: 'Choose one',
  name: { personal: 'Just me', console: 'Living room', party: 'Party', friends: 'Friends far away', server: 'Server' },
  about: { personal: 'Practice or get scored at your computer', console: 'On a TV or speakers, requests by phone', party: 'Many singers take turns, songs follow on their own', friends: 'Everyone at home, singing the same song', server: 'Always on, used from other devices' },
  needs: { personal: 'Headphones or speakers, mic (optional)', console: 'TV, speakers, mics', party: 'TV, speakers, mics', friends: 'Headphones and a mic for everyone', server: 'An always-on computer or NAS' },
  change: '{n} {n|setting changes|settings change} when you switch. Everything else stays the same.', same: 'These settings match what you have now. Switching changes nothing.', using: 'You’re using this now, with the default settings.', custom: 'You’re using this now. {n} {n|setting differs|settings differ} from the defaults.',
  keep: 'What you changed in “{name}” is saved and comes back when you return to it.', again: 'These are your settings from the last time you used “{name}”.', closes: 'Open online rooms will close and the invite link will stop working.', opens: 'A room for singing the same song together opens when you switch, ready for you to invite friends.',
  go: 'Switch to “{name}”', tune: 'Adjust {n} {n|setting|settings}', reset: 'Use defaults', more: 'Other settings', done: 'Switched to “{name}”', restored: 'Defaults restored', no_room: 'Switched, but the room didn’t open: {e}', owner: 'Only the owner can change how it’s used', change_it: 'Change',
  item: { play: 'Where music plays', start: 'First screen', monitor: 'Hearing yourself', online_rooms: 'People outside your home', lan: 'Devices on the same Wi-Fi', https: 'Encrypted connection for phones', phone_remote: 'Requests and controls by phone', guests: 'People without an account', approve_accounts: 'New accounts', fair_queue: 'Queue order', max_per_person: 'Songs per person in the queue', autoplay: 'After a song ends', show_result_ms: 'Time results stay up', microphone: 'Mics on this computer', public_api: 'API for other programs' },
  play: { here: 'This computer’s speakers', stage: 'The device showing the stage', each: 'Everyone’s own device' },
  start: { songs: 'Song list', stage: 'Stage', room: 'Room' },
  monitor: { off: 'Off', software: 'On, use headphones', hardware: 'From your audio interface' },
  https: { off: 'Off', self_signed: 'On, so phones can be mics', custom: 'Your own certificate', tailscale: 'Tailscale certificate' },
  on: { online_rooms: 'Only with an invite link', lan: 'Can connect', phone_remote: 'On', guests: 'Can request songs', approve_accounts: 'Need your approval', fair_queue: 'Everyone takes turns', autoplay: 'Next song starts', microphone: 'Used', public_api: 'On' },
  off: { online_rooms: 'Not allowed', lan: 'Can’t connect', phone_remote: 'Off', guests: 'Can’t join', approve_accounts: 'Ready right away', fair_queue: 'First come, first served', autoplay: 'Stop and wait', microphone: 'Not used', public_api: 'Off' },
} satisfies Same<typeof zh>;
