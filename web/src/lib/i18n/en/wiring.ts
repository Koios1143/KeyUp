import type zh from '../zh-Hant/wiring';
import type { Same } from '../index';
export default {
  title: 'Mic setup',
  direct: {
    l: 'Mics plug straight into this computer',
    h: 'USB mics, an audio interface or the built-in mic. KeyUp plays the voices.',
    n: 'Each mic gets its own score.',
  },
  channels: {
    l: 'Amp or mixer, with a separate signal per mic',
    h: 'A multichannel audio interface or USB mixer. The amp plays the voices, so KeyUp doesn’t.',
    n: 'Each mic gets its own score.',
  },
  mixed: {
    l: 'Amp, with all mics mixed into one signal',
    h: 'Connect the amp’s REC OUT or AUX OUT to the computer’s line in. It’s fine if the signal includes music or echo.',
    n: 'Singers can’t be told apart. When two or more sing, everyone gets the same score.',
  },
  room: {
    l: 'Amp, with no signal to the computer',
    h: 'A phone or computer mic listens to the room. It’s only used for scoring and never plays through the speakers.',
    n: 'Scoring is less accurate and singers can’t be told apart. Good for rented karaoke rooms.',
  },
  playback: {
    l: 'Playback only, no mics',
    h: 'Plays music, video and lyrics. No mics and no scoring.',
  },
  applied: 'Applied “{name}”',
  effects: { amp: 'Amp', keyup: 'KeyUp' },
  level:
    'Balance the music and voices on the amp. Once the main volume is set, mics don’t change KeyUp’s output.',
  no_monitor: 'With this setup, KeyUp doesn’t play mic sound.',
  room_tips:
    ' Turn off lead vocals, and place the phone at least 1 m from the speakers where it can hear the singing clearly.',
  phone: 'Scan the QR code on the stage with your phone, then turn on the mic in Remote.',
  cal: {
    mic: 'Mic to use',
    phone_of: '{name}’s phone',
    phone: 'Phone',
    channels: 'Hold one of the mics about 30 cm from a speaker and turn up its volume on the amp.',
    mixed:
      'If the amp’s signal includes the music, leave the mics where they are. If it only carries voices, hold a mic about 30 cm from a speaker.',
    room: 'Put the phone or computer mic where it normally listens.',
    no_phone:
      'No phone is connected. Turn on the mic in Remote on a phone, or adjust “Sound delay” yourself.',
    browser_phone:
      'Phone mics can’t calibrate when the browser plays the sound. Use a mic on the computer, or adjust “Sound delay” yourself.',
    none: 'This can’t be measured without a mic. Play a song you know and adjust until the lyrics match the sound.',
  },
} satisfies Same<typeof zh>;
