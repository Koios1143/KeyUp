import type zh from '../zh-Hant/error';
import type { Same } from '../index';
export default {
  not_found: 'Not found. It may have been deleted.',
  invalid_input: 'Something you entered isn’t valid. Check it and try again.',
  unauthorized: 'Sign in first.',
  forbidden: 'You don’t have permission to do that.',
  conflict: 'Someone else has updated this. Refresh the page.',
  rate_limited: 'Too many requests. Try again in a moment.',
  offline: 'Couldn’t connect. Check your network.',
  source_unavailable: 'This video isn’t available. It may have been removed or made private.',
  source_needs_login: 'This video requires signing in. Add cookies for that site in Settings.',
  source_geo_blocked: 'This video isn’t available in your region.',
  source_tool_outdated: 'The download tool is out of date. Update it in Settings and try again.',
  unsupported_format: 'This file format isn’t supported.',
  disk_full: 'Not enough storage. Free up some space and try again.',
  gpu_out_of_memory:
    'Not enough GPU memory. Close other apps using the GPU, or choose a smaller model.',
  model_missing: 'A required model isn’t downloaded. Get it in Settings.',
  model_failed: 'The model couldn’t process this song. Try again, or check the logs.',
  worker_unavailable: 'The model service isn’t responding. Restarting it now.',
  lyrics_not_found: 'No lyrics found. You can paste them in.',
  audio_device_unavailable:
    'Can’t use the audio device. Check the connection or choose another device.',
  feature_disabled: 'This feature is turned off. You can turn it on in Settings.',
  file_held:
    'Another program is using the downloaded file, usually antivirus software checking it. Try again later. The download is kept.',
  cancelled: 'Canceled.',
  internal: 'Something went wrong. Try again.',
  queue_duplicate: 'This song is already in the queue.',
  queue_limit: 'You’ve reached your queue limit. Sing one, then add another.',
  queue_full: 'The queue is full.',
  queue_locked: 'Requests are paused.',
  song_not_ready: 'This song is still processing. You can add it when it’s done.',
  room_full: 'The room is full.',
  room_limit: 'You’ve reached the limit for online rooms. Close one you’re not using.',
  removed_from_room: 'The room host removed you. You can rejoin in 5 minutes.',
  room_closed: 'The room host closed this room.',
  file_too_large: 'The file is too large. Choose a smaller one.',
  song_too_long: 'This song is longer than allowed.',
  background_limit: 'The slideshow holds up to 200 files. Delete some first.',
  room_code_required:
    'Joining from outside the network needs the right room code. It’s shown on the stage.',
  approval_pending:
    'Your account is waiting for the owner’s approval. Until then, you can request songs and sing as a guest.',
  pin_too_short: 'When other devices can connect, the owner’s PIN needs at least 6 digits.',
  too_many_connections:
    'Too many connections from this device or network. Close other tabs and try again.',
  tools_missing: 'Download the search and video tools first.',
  upload_quota: 'You’ve reached your upload limit. Try again when your imports finish.',
  skin_invalid: 'This skin file can’t be read. It may be damaged or incomplete.',
  skin_newer: 'This skin was made with a newer version of KeyUp. Update KeyUp first.',
  skin_css: 'style.css contains something that isn’t allowed.',
  skin_limit: 'You have reached the limit for skins or files. Delete ones you don’t need first.',
  skin_sound: 'This sound can’t be used. Use FLAC, WAV, MP3, M4A or Ogg, up to 10 seconds.',
  music_server_offline:
    'Can’t reach the music server. Check the address, that the server is running, and that this computer can connect to it.',
  music_server_login: 'The user name, password or key isn’t right, or the sign-in has expired.',
  music_server_kind: 'This address isn’t the kind of music server you chose.',
  music_server_certificate:
    'The music server’s certificate can’t be verified. Use a valid certificate, or an http address on your home network.',
  music_server_denied: 'The music server doesn’t let this account download songs.',
  music_server_gone: 'This music server has been removed.',
} satisfies Same<typeof zh>;
