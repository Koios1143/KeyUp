export default {
  friends: {
    go: 'Invite friends',
    about:
      'Create a link that works outside your home. Friends open it on a phone or computer and join. Nothing to install.',
    how: 'How it works',
    need: 'Download the link tool first',
    need_hint: 'Creating a link uses {name}. You only download it once.',
    from: 'Source',
    size: 'Size',
    license: 'License',
    through:
      "The pages, songs and scores your friends see pass through Cloudflare's network, and its terms of service apply. These temporary links are meant for trying things out and may not always work. If you often sing with friends, use your own address instead.",
    download: 'Download and create link',
    downloading: 'Downloading {p}%',
    starting: 'Creating the link, usually under 30 seconds',
    ready:
      'Friends anywhere can join with this link. It stops working when all online rooms are closed.',
    changed: 'The link has changed. Please send your friends the new one.',
    stop: 'Turn off link',
    stopped: 'The invite link is off. People who came through it are disconnected.',
    room_first: 'Open an online room first, then create an invite link.',
    to_room: 'Go to room',
    home: 'Only people on the same network can open this address.',
    ask_owner: 'To invite friends from elsewhere, ask the owner to press Invite friends.',
    failed: 'The link could not be created',
    trouble: 'The link is not responding right now',
    pin: 'Set a longer PIN',
    pin_hint: 'When people outside can reach this computer, your PIN needs at least 6 characters.',
  },
  problem: {
    download_failed:
      'The download did not finish. Check your internet connection and free disk space, then try again.',
    unsupported: 'There is no tool for this system. Use your own address instead.',
    no_internet:
      'The link service cannot be reached. Make sure this computer is online, then try again.',
    blocked:
      'This network does not allow links, which is common at work and school. Try another network, such as a phone hotspot.',
    busy: 'No new links are being given out right now. Try again in a few minutes, or use your own address.',
    not_answering:
      'The address is not responding. Make sure the tunnel is running and try again shortly.',
    stopped: 'The link tool stopped unexpectedly. Please try again.',
    no_name:
      'This address was not found. Check the spelling. A new address can take a few minutes to work.',
    bad_certificate:
      'The HTTPS certificate of this address is not valid. Check the certificate settings of your domain.',
    not_this_server:
      'This address does not open this KeyUp. Make sure the tunnel points to this computer and there is no sign-in page in front of it.',
  },
  own: {
    check: 'Check',
    checking: 'Checking',
    ok: 'Reachable in {ms} ms. Invite links will use this address.',
    http: 'This address is not HTTPS, so friends cannot use their microphone.',
    self: 'This was tested from this computer. Some routers do not let devices at home reach their own public address. If so, check with your phone on mobile data.',
  },
  check: {
    title: 'Connection check',
    hint: 'Takes about 10 seconds. It tests your speed and whether voice calls can work.',
    go: 'Start check',
    again: 'Check again',
    busy: 'Checking',
    fine: 'No problems found',
    some: '{n} {n|problem|problems} found',
    stop: 'Stop',
    ok: {
      reach: 'The host is reachable',
      secure: 'The microphone can be used',
      socket: 'Live updates work',
      room: 'The room is open',
      speed: 'Download speed {v} Mbps',
      latency: 'Latency {v} ms',
      voice: 'Public address found',
    },
    ok_h: {
      reach: '',
      secure: '',
      socket: '',
      room: '',
      speed: 'Songs need about 4 Mbps.',
      latency: '',
      voice: "Voice works directly on most networks. The other person's network must allow it too.",
    },
    bad: {
      no_internet: {
        l: 'This device is offline',
        h: 'Connect to Wi-Fi or mobile data and try again.',
      },
      unreachable: {
        l: 'The host cannot be reached',
        h: 'It may be turned off, or you changed networks. Ask the owner to make sure KeyUp is running, then reload.',
      },
      expired: {
        l: 'This invite link has expired',
        h: 'Every link is different. Ask the owner for a new one.',
      },
      no_https: {
        l: 'The microphone cannot be used',
        h: 'This address is not HTTPS, so the browser blocks the microphone. Use an invite link that starts with https.',
      },
      ws_blocked: {
        l: 'Live updates are blocked',
        h: 'The page opens, but changes in the room do not arrive. Turn off VPNs or ad blockers, or try another network.',
      },
      room_gone: {
        l: 'This room was not found',
        h: 'The room code may be wrong or out of date, or the room is closed. Ask the owner to send the link again.',
      },
      wait: { l: 'Too many tries', h: 'Wait a minute, then try again.' },
      slow: {
        l: 'Your connection is slow, only {v} Mbps',
        h: 'Songs need about 4 Mbps and may pause. Move closer to the Wi-Fi, try another network, or ask the owner to have fewer people in the room.',
      },
      far: {
        l: 'High latency, {v} ms',
        h: 'Singing in time together will be harder. A wired connection or better Wi-Fi helps. A new link is slow at first, so check again in a moment.',
      },
      no_public: {
        l: 'Voice may not work',
        h: 'This network blocks direct connections, so you may not hear each other. Songs, lyrics and scores still work. A phone hotspot usually solves it.',
      },
    },
  },
  help: {
    title: 'Sing with friends',
    way: 'Method',
    ways: { link: 'Invite link', own: 'Own address', wifi: 'Same Wi-Fi' },
    who: {
      link: 'The easiest way. Friends can join from anywhere, without accounts or router settings.',
      own: 'Best if you sing together often. The address stays the same and has no temporary link limits. You need a domain.',
      wifi: 'For friends in the same place. Nothing goes over the internet. Phones on the same Wi-Fi can request songs.',
    },
    link: 'On the Room page, press Create room.\nPress Invite friends. The first time, you are asked before the link tool is downloaded.\nSend the link to your friends, or let them scan the QR code.\nFriends open the link, type a name and join.',
    own: "On your domain's website, create a tunnel and set the service address to {url}. It has to run on this computer.\nIn Settings, open Network, enter it under Public address and press Check.\nOpen an online room. Invite links will use this address.",
    wifi: 'In Settings, open Network and turn on Local network access.\nFriends join the same Wi-Fi and scan the QR code on the screen.\nAfter typing a name they can request songs from their phone.',
    own_note:
      'Do not put a sign-in page in front of the tunnel, or friends cannot get in. For a named Cloudflare tunnel, choose the type HTTP.',
    wifi_note: 'To use phones as microphones, also turn on HTTPS on the same page.',
    link_note:
      'Every link is different and stops working when the room is closed. People still need the room code to get in. The full invite link already includes it.',
    more: 'Good to know',
    upload: 'Upload speed of the host',
    upload_h:
      'For each friend, a 4 minute song sends about 110 MB from the host, around 4 Mbps the whole time. 40 Mbps upload is enough for about 8 friends.',
    voice: 'You cannot hear each other',
    voice_h:
      'Voices travel directly between your devices, and some networks block that. Songs, lyrics and scores still work. A phone hotspot usually solves it.',
    trouble: 'A friend cannot connect',
    trouble_h:
      'Ask them to press Connection check on the join page. It explains the reason. You can also check your own connection here.',
    pic: {
      create: 'Creating an online room',
      friends: 'The Invite friends button on the Room page',
      share: 'The invite link with its QR code',
      join: "The join page on a friend's phone",
      own: 'The field for your own address in Settings',
      lan: 'The local network switch and QR code in Settings',
    },
  },
};
