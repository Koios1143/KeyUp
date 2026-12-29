import './landing.css';

const $ = <T extends HTMLElement>(q: string, at: ParentNode = document) => at.querySelector<T>(q)!,
  all = <T extends HTMLElement>(q: string, at: ParentNode = document) => [
    ...at.querySelectorAll<T>(q),
  ],
  root = document.body.dataset.root!,
  calm = matchMedia('(prefers-reduced-motion: reduce)').matches;

// The title is sung once, in the rhythm and pitch of two real lines of the trial song.
const hero = $('.hero');
{
  const pitch = $('.pitch'),
    ball = $('.ball'),
    lines = all('.ly', hero),
    ms = Number(hero.dataset.ms),
    when = JSON.parse(hero.dataset.lines!) as [number, number][],
    notes = JSON.parse(pitch.dataset.steps!) as [number, number, number][],
    show = (p: number) => {
      hero.style.setProperty('--p', String(p));
      lines.forEach((l, i) => {
        const [a, b] = when[i];
        l.style.setProperty(`--p${i + 1}`, String(Math.min(1, Math.max(0, (p - a) / (b - a)))));
      });
      const n = notes.findLast((x) => x[0] <= p + 0.004) ?? notes[0];
      ball.style.left = `${p * 100}%`;
      ball.style.top = `${n[2] * 100}%`;
    };
  if (calm) show(1);
  else {
    let start = 0;
    const step = (now: number) => {
      start ||= now;
      const p = Math.min(1, (now - start) / ms);
      show(p);
      hero.classList.toggle('singing', p < 1);
      if (p < 1) requestAnimationFrame(step);
    };
    void document.fonts.ready.then(() => setTimeout(() => requestAnimationFrame(step), 500));
  }
}

// Film
const film = $<HTMLVideoElement>('.screen video');
$('.play').addEventListener('click', () => {
  stop();
  $('.screen').classList.add('started');
  film.controls = true;
  film.focus();
  void film.play();
});

// Listen to one track of the real separation. Switching keeps the place in the song.
const bl = $('.bl'),
  tracks = all<HTMLButtonElement>('.trk'),
  len = Number(bl.dataset.ms) / 1000;
let ctx: AudioContext | null = null,
  loaded: Promise<Map<string, AudioBuffer>> | null = null,
  from = 0,
  src: AudioBufferSourceNode | null = null,
  want: string | null = null,
  raf = 0;
function stop() {
  src?.stop();
  src = null;
  want = null;
  cancelAnimationFrame(raf);
  bl.classList.remove('playing');
  bl.style.removeProperty('--p');
  for (const x of tracks) x.setAttribute('aria-pressed', 'false');
}
async function listen(name: string) {
  const fresh = !src;
  want = name;
  film.pause();
  for (const x of tracks) x.setAttribute('aria-pressed', String(x.dataset.clip === name));
  ctx ??= new AudioContext();
  void ctx.resume();
  const c = ctx;
  loaded ??= Promise.all(
    tracks.map(async (x): Promise<[string, AudioBuffer]> => {
      const k = x.dataset.clip!,
        r = await fetch(`${root}media/clip-${k}.m4a`);
      return [k, await c.decodeAudioData(await r.arrayBuffer())];
    }),
  ).then((l) => new Map(l));
  let clips;
  try {
    clips = await loaded;
  } catch {
    loaded = null;
    stop();
    return;
  }
  if (want !== name) return;
  src?.stop();
  if (fresh) from = c.currentTime;
  src = new AudioBufferSourceNode(c, { buffer: clips.get(name)!, loop: true, loopEnd: len });
  src.connect(new GainNode(c, { gain: 0.6 })).connect(c.destination);
  src.start(0, (c.currentTime - from) % len);
  bl.classList.add('playing');
  cancelAnimationFrame(raf);
  const step = () => {
    bl.style.setProperty('--p', String(((c.currentTime - from) % len) / len));
    raf = requestAnimationFrame(step);
  };
  step();
}
for (const x of tracks)
  x.addEventListener('click', () => {
    if (x.getAttribute('aria-pressed') === 'true') stop();
    else void listen(x.dataset.clip!);
  });
// Nobody should have to look for the sound.
new IntersectionObserver((l) => {
  if (!l[0].isIntersecting && want) stop();
}).observe(bl);

// Ways to sing
const ways = all('.way'),
  pictures = all('.im img');
ways.forEach((w, i) =>
  $('button', w).addEventListener('click', () => {
    ways.forEach((x, k) => {
      x.classList.toggle('on', k === i);
      $('button', x).setAttribute('aria-expanded', String(k === i));
      pictures[k].classList.toggle('on', k === i);
    });
  }),
);

// The visitor's own system first. Phones get the list, since KeyUp runs on a computer.
const ua = navigator.userAgent,
  os =
    /Android|iPhone|iPad|Mobile/.test(ua) || innerWidth <= 760
      ? null
      : /Windows/.test(ua)
        ? 'win'
        : /Mac/.test(ua) && navigator.maxTouchPoints < 2
          ? 'mac'
          : /Linux/.test(ua)
            ? 'linux'
            : null,
  mine = os && document.querySelector<HTMLAnchorElement>(`[data-os=${os}] .btn`);
if (os && mine) {
  mine.classList.add('p');
  const get = $<HTMLAnchorElement>('.get'),
    label = $('span', get);
  get.href = mine.href;
  label.textContent = label.dataset[os]!;
}

$('.lang-link').addEventListener('click', (e) => {
  try {
    localStorage.setItem('keyup_lang', (e.currentTarget as HTMLElement).dataset.lang!);
  } catch {
    /* Private browsing */
  }
});
// The trial opens faster when its page is already on the way.
$('.k').addEventListener(
  'pointerenter',
  () => {
    const l = document.createElement('link');
    l.rel = 'prefetch';
    l.href = $<HTMLAnchorElement>('.k').href;
    document.head.append(l);
  },
  { once: true },
);
