# rtc: online singing together, calls, phone mic

Browsers send audio directly to each other (WebRTC mesh, up to 6 people). The server only relays `signal` and never handles audio.

## Interface

`import { rtc, stageKind, isOnline } from '@/lib/rtc'`. There is one `rtc` for the whole site, and it survives page changes.

| Use                      | Call                                                                                                                                           |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Opening the stage        | `const close = rtc.openStage(engine)`; `engine` satisfies `EngineHook` (`setPlaybackDelay`, `position`, `audio`, `micStream` are all optional) |
| Join or leave the call   | `rtc.joinCall()` then `rtc.micOn()`; `rtc.leaveCall()`                                                                                         |
| Phone as a mic           | `rtc.startPhoneMic()`, `stopPhoneMic()`; the stage gets `stream` and `latencyMs()` from `rtc.phoneMics`                                        |
| Pitch and live score     | `rtc.sendPitch`, `sendLive`; receive with `onPitch`, `onLive`. The sender is a member id, or `null` when sent by the host's built-in audio     |
| Whose turn in relay mode | `rtc.setActivePart(part)`                                                                                                                      |
| UI                       | `<CallStrip />`: members, latency, mute button, can go straight on the stage; `names` shows names and latency and omits the mute button        |
| Reaction emoji           | `REACTIONS`, `reactionOf` (`reactions.ts`)                                                                                                     |

The identity of a stage connection comes from `stageKind()`: `singer` in an online room, `stage` in a local room.

## Alignment (`delays.ts`, pure functions)

Singers sing to the backing track they hear; a listener's backing track is delayed until the slowest voice has arrived, and voices that arrive earlier are padded by the difference.

The names below are the mode names in the English UI, with the `RoomMode` value in parentheses.

- Same song (`together`, the default): the singers are not connected to each other and none of them is delayed; only watchers can hear, with the backing track delayed to the slowest voice. Each singer sends to at most 6 watchers (`MAX_LISTENERS`), and only during playback. When each person has a different key, the voices are first shifted to the key the watcher hears (`stage/watch.ts`, `rtc.setShifts`, 20 ms more); `rtc.hear` chooses whom to listen to.
- Turns (`turns`): the singer is not delayed, everyone else is.
- Relay (`split`): no singer is delayed, so they hear each other slightly late (the screen shows how many milliseconds).
- Together (`chain`): person n hears everyone before them, and the backing track is delayed progressively; those in front cannot hear those behind.

Latency = RTT/2 + jitter buffer + capture + output + `PIPELINE_MS`. `PIPELINE_MS` is calibrated from the loopback test. A longer delay is applied immediately; a shorter one must be stable for 8 seconds.

## Connections

- A local room uses no external servers. An online room uses, in order: the list the server gives on joining the room (including TURN credentials), the list in `/info`, then what this device has set on the room page; with none of these, only `stun:stun.cloudflare.com:3478` (`ice.ts`). The owner sets this for everyone in Settings > Network.
- The room host mutes someone with `set_member { member_id, mic: false }`, enforced by the server: on receiving it the client turns off its own mic and stays muted across reloads, and the person can unmute. Asking someone to turn on their mic is only a prompt.
- On being removed (4403) or when the room closes (4410), audio stops being sent and there is no automatic reconnect (`rtc.end()`).
- When the host uses built-in audio, a phone mic in a local room goes through `Link.direct` (`lib/phone-mic`), straight to the host, without a browser-to-browser connection.
- A phone mic sends only to the `stage` in a local room, and only to screens of the same account in an online room. It cannot be turned on without a stage. If the stage closes while it is in use, and there is still no stage 5 seconds after the connection drops, the mic is turned off with a notice (measured at about 12-14 seconds from closing the stage; nobody can hear it during that time). The stage only receives the phone's audio and does not send its own mic to the phone (`mayHear` in `topology.ts`).
- In an online room the stage captures and scores through the phone, and relays the same audio to the others (`Rtc.relay`); after the phone disconnects it goes back to the stage's own mic.
- `SingerSlot.member_id` is the device that made the request, which may not be able to sing. In online rooms always use `performerFor()` to find an open stage of the same account; do not compare `member_id` directly.
- The host's "Microphones" switch affects only local rooms; people in online rooms capture with their own devices (`session.microphone`).
- Someone removed from the room is disconnected immediately, even if the peer-to-peer link is still up.
- The muted state is kept with the tab. When the mic is off the server is told, so chain mode does not wait for someone who has no sound.
- After a disconnect, ICE is restarted first, then the connection is rebuilt.

## Tests

- `pnpm vitest run src/lib/rtc`
- `node src/lib/rtc/testing/run.mjs [chain,turns,split,phone,private,recover,six]` (run in `web/`; uses the system Edge or Chrome and a fake mic; set the port with `RTC_TEST_PORT`)

## Known limits

- Upload: about 165 kbps per singer per watcher (measured 2026-12-27 with 8 people singing at once and 1 watching; the watcher downloads about 1.3 Mbps).
- Measured only between tabs on one computer. Real networks, Bluetooth headsets, iOS Safari and TURN have not been verified.
- When a phone sends directly to the host, the latency shown includes only the capture latency reported by the browser (counted as at least 10 ms); the real value on an actual phone may be higher.
- A mute by the room host is recorded by the server and applied by the other person's browser turning off the mic; audio goes directly between browsers, so the server cannot block it. For someone who ignores it, use "Leave room".
