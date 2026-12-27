<script lang="ts">
  import { ChevronDown, Download, ListVideo, LoaderCircle } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import { askAdd } from '@/app/queue/ask.svelte';
  import { go, router } from '@/app/router.svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { canQueue } from '@/lib/playlists';
  import { Governor } from '@/stage/render/quality';
  import { room } from '@/lib/state/room.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { socket } from '@/lib/state/socket';
  import { session } from '@/lib/state/session.svelte';
  import { hushPreview } from '@/lib/state/where.svelte';
  import { beat } from '@/lib/ui/beat';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import Getting from '@/lib/ui/Getting.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { carry, motion } from '@/lib/ui/motion';
  import { spotIn } from '@/app/queue/spots';
  import { listOf, urls } from '../import/parse';
  import { imports as im } from '../import/store.svelte';
  import Tools from '../import/Tools.svelte';
  import Action from './Action.svelte';
  import AddPill from './AddPill.svelte';
  import { pick } from './pick.svelte';
  import PickSheet from './PickSheet.svelte';
  import Backdrop from './Backdrop.svelte';
  import { beatsOf, mayInsert } from './extra';
  import Filters from './Filters.svelte';
  import { heads, nameOf } from './groups';
  import Info from './Info.svelte';
  import Listen from './Listen.svelte';
  import { lib } from './library.svelte';
  import { follow, hitOf, online as web } from './online.svelte';
  import PhoneRow from './PhoneRow.svelte';
  import Side from './Side.svelte';
  import SongMenu from './SongMenu.svelte';
  import { canImport, canKeep } from '../import/allowed';
  import { reviews } from '../import/reviews.svelte';
  import { addSong } from '../remote/add';
  import { stageOn } from '../remote/start';
  import { previewer } from './preview.svelte';
  import WebInfo from './WebInfo.svelte';
  import Wheel from './Wheel.svelte';

  const today = Date.now(),
    titles = $derived(lib.q.trim() ? [] : heads(lib.items, lib.sort, today));
  let phone = $state(innerWidth < 760),
    input = $state<HTMLInputElement>(),
    key = $state(0),
    roomy = $state(false),
    sheet = $state<Song | null>(null),
    dlg = $state<HTMLDialogElement>(),
    cover = $state<HTMLElement>(),
    back = $state<HTMLElement>(),
    title = $state<HTMLElement>(),
    hidden = $state(document.hidden),
    end = $state<HTMLElement>();
  /** 清單立刻跟著選取移動；背景、資訊與試聽等停穩了才換，快速選歌時不會一路閃過去。按住方向鍵時等久一點。 */
  const SETTLE = 150;
  let shown = $state.raw<Song | null>(null),
    pressed = false,
    leaving = $state(false),
    peek = $state(false),
    wheel = $state<Wheel>();
  const target = $derived(phone ? sheet : (lib.song ?? null)),
    song = $derived(phone ? sheet : target && shown?.id === target.id ? target : target && shown);
  $effect(() => {
    const s = target;
    if (phone || !s || !untrack(() => shown)) {
      shown = s;
      return;
    }
    if (s.id === untrack(() => shown?.id)) {
      shown = s;
      return;
    }
    const id = setTimeout(() => (shown = s), pressed ? SETTLE * 2 : SETTLE);
    return () => clearTimeout(id);
  });
  /** 貼上的影片屬於播放清單時，可以改成從清單裡選。 */
  const whole = $derived(web.link ? listOf(lib.q.trim()) : null);
  const spotOf = (s: Song) => spotIn(room.room, (q) => q.song.id === s.id);

  onMount(() => {
    // q 來自其他頁；url、text、title 來自手機的「分享」。
    const p = router.query,
      q = [p.get('q'), p.get('url'), p.get('text')].filter(Boolean).join(' ') || p.get('title');
    if (q) lib.q = urls(q).join(' ') || q;
    lib.load();
    const unfollow = follow(),
      m = matchMedia('(max-width: 759px)'),
      f = () => (phone = m.matches);
    f();
    m.addEventListener('change', f);
    const off = socket.on('song_updated', (x) => {
        lib.changed(x.song);
        if (sheet?.id === x.song.id) sheet = x.song;
      }),
      gone = socket.on('song_removed', (x) => {
        lib.removed(x.song_id);
        if (sheet?.id === x.song_id) sheet = null;
      });
    return () => {
      unfollow();
      off();
      gone();
      m.removeEventListener('change', f);
      previewer.stop();
      chrome(false);
    };
  });
  // 換歌時回到原 Key，並在停留後試聽副歌。建議的 Key 只在使用者按下時套用。
  let set: string | undefined;
  $effect(() => {
    const id = song?.id;
    if (id === set) return;
    set = id;
    key = 0;
  });
  /** 還沒停穩就要用到選中的歌時，馬上換過去。 */
  function flush() {
    const s = target;
    if (s && shown?.id !== s.id) {
      shown = s;
      set = s.id;
      key = 0;
    }
  }
  /** 主機正在播放或即將開始時，會干擾演唱的裝置保持安靜。 */
  const busy = $derived(hushPreview());
  $effect(() => {
    if (leaving) return;
    if (song && !hitOf(song) && ((lib.preview && !busy) || previewer.asked === song.id))
      previewer.play(song);
    else if (!busy && lib.preview && lib.q && previewer.heard) previewer.muffle(true, 250);
    else {
      previewer.release(260);
      previewer.stop();
    }
  });
  $effect(() => {
    if (!leaving) previewer.tune(key);
  });
  $effect(() => {
    previewer.hush(hidden);
  });
  // 拍點跟著聽得到的聲音：試聽，或正在演唱的歌。
  const singing = $derived(
      room.current && room.transport?.playing && room.room?.phase === 'singing'
        ? room.current.song.id
        : null,
    ),
    heard = $derived(hidden ? null : (previewer.heard ?? singing)),
    own = $derived(!!previewer.heard);
  $effect(() => {
    const id = heard,
      time = own ? () => previewer.time() : () => room.position();
    if (!id) {
      beat.set(null);
      return;
    }
    let on = true;
    beat.set({ id, time, beats: null });
    void beatsOf(id).then((beats) => {
      if (on) beat.set({ id, time, beats });
    });
    return () => {
      on = false;
      beat.set(null);
    };
  });
  // 畫面跟不上時，背景先停止跟拍與移動。
  const governor = new Governor();
  let slow = $state(0);
  $effect(() => {
    let last = 0;
    return beat.on((x) => {
      const now = performance.now();
      if (x && last && governor.frame(now - last)) slow = governor.level;
      last = x ? now : 0;
    });
  });
  // 右下角的按鈕蓋在播放列上，播放列的內容讓出位置。
  $effect(() => {
    if (phone || !song || lib.picking) return;
    const st = document.documentElement.style;
    st.setProperty('--k-room', 'calc(var(--gut) + 136px * var(--scale))');
    return () => {
      st.removeProperty('--k-room');
    };
  });
  // 會在這台裝置開舞台時，趁試聽先載入舞台的程式。
  $effect(() => {
    if (phone || !song || stageOn(room.room)) return;
    const id = setTimeout(() => void import('@/pages/stage/Page.svelte').catch(() => {}), 1200);
    return () => clearTimeout(id);
  });
  // 手機清單捲到底時載入更多。
  $effect(() => {
    const e = end;
    if (!e) return;
    void lib.items.length;
    const o = new IntersectionObserver(
      (x) => {
        if (x[0].isIntersecting) void lib.more();
      },
      { rootMargin: '900px' },
    );
    o.observe(e);
    return () => o.disconnect();
  });
  $effect(() => {
    if (sheet && !dlg?.open) dlg?.showModal();
    else if (!sheet) dlg?.close();
  });

  /** 導覽列與播放列跟著選歌頁一起退場。 */
  const chrome = (away: boolean) => document.documentElement.classList.toggle('no-chrome', away);
  function add(s: Song, next = false) {
    const hit = hitOf(s);
    if (hit) {
      if (leaving) return;
      sound.play('confirm');
      wheel?.flash(s.id);
      sheet = null;
      void web.play(hit);
      return;
    }
    if (!canQueue(s) || leaving) return;
    flush();
    sound.play('confirm');
    const opts = { next: next && mayInsert(), key };
    askAdd.want(s, opts, (who) => {
      wheel?.flash(s.id);
      addSong(s, { ...opts, ...who }, () => enter(s));
      sheet = null;
    });
  }
  /** 進入舞台：資訊、篩選與其他歌曲各自退場，選中的歌留到最後，再帶著封面與歌名過去。音樂變悶但不中斷。 */
  function enter(s: Song) {
    previewer.hold(s.id);
    if (motion() !== 'full' || phone) return go('/stage');
    leaving = true;
    wheel?.home();
    chrome(true);
    setTimeout(
      () =>
        carry(
          { 'song-cover': cover, 'song-title': title },
          back,
          () => go('/stage'),
          'kara:ready-shown',
          '.ready',
        ),
      300,
    );
  }
  /** 按住背景的空白處：介面暫時收起，只看封面。 */
  let hold: ReturnType<typeof setTimeout> | undefined;
  function press(e: PointerEvent) {
    if (
      e.button ||
      e.pointerType !== 'mouse' ||
      leaving ||
      !(e.target as HTMLElement).matches('.wide, .shade, .info, .bg')
    )
      return;
    e.preventDefault();
    clearTimeout(hold);
    hold = setTimeout(() => {
      peek = true;
      chrome(true);
    }, 200);
  }
  function release() {
    clearTimeout(hold);
    if (peek) {
      peek = false;
      chrome(false);
    }
  }
  /** 往前或往後一個分組的第一首；沒有下一組時到頭或到尾。 */
  function section(d: number) {
    const at = titles.flatMap((x, i) => (x ? [i] : [])),
      n = d > 0 ? at.find((i) => i > lib.index) : at.findLast((i) => i < lib.index);
    return n ?? (d > 0 ? lib.rows.length - 1 : 0);
  }
  function onkeydown(e: KeyboardEvent) {
    if (phone || leaving || document.querySelector('dialog[open]')) return;
    const el = e.target as HTMLElement,
      typing = el === input,
      field = typing || /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName),
      ctl = !typing && !!el.closest('button, a, select, [role=radio]');
    const step: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 };
    if (e.key in step && (!field || typing)) {
      e.preventDefault();
      pressed = true;
      if (e.shiftKey && !typing && Math.abs(step[e.key]) === 1) lib.go(section(step[e.key]));
      else lib.move(step[e.key]);
    } else if (e.key === 'Enter' && !ctl && !e.isComposing && lib.song) {
      e.preventDefault();
      if (e.repeat) return;
      if (lib.picking) lib.toggle(lib.song);
      else add(lib.song, e.shiftKey);
    } else if (e.key === ' ' && lib.picking && !field && !ctl && lib.song && !hitOf(lib.song)) {
      e.preventDefault();
      lib.toggle(lib.song);
    } else if (e.key === 'Escape' && lib.picking) lib.endPick();
    else if (e.key === 'Escape' && lib.q) {
      lib.q = '';
      lib.load();
    } else if (e.key === 'F2') {
      e.preventDefault();
      if (e.shiftKey) lib.unrandom();
      else lib.random();
    } else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !field) {
      e.preventDefault();
      flush();
      key = Math.max(-6, Math.min(6, key + (e.key === 'ArrowRight' ? 1 : -1)));
    } else if (e.key === '/' && !field) {
      e.preventDefault();
      input?.focus();
    } else if (
      !field &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.altKey &&
      (e.key === 'Process' || (e.key.length === 1 && e.key !== ' '))
    )
      input?.focus();
  }
</script>

<svelte:head><title>{t('common.songs')}</title></svelte:head>
<svelte:window
  {onkeydown}
  onkeyup={() => (pressed = false)}
  onpointerup={release}
  onpointercancel={release}
  onblur={release}
/>
<svelte:document onvisibilitychange={() => (hidden = document.hidden)} />

{#snippet empty()}
  {#if lib.failed}<Empty title={t('songs.load_failed')} hint={t(`error.${lib.failed}`)}>
      {#if lib.failed === 'unauthorized'}<Button variant="primary" href="/login">
          {t('common.sign_in')}
        </Button>{:else}<Button onclick={() => lib.load()}>{t('common.retry')}</Button>{/if}
    </Empty>
  {:else if lib.q && !canImport()}<Empty title={t('songs.no_match', { q: lib.q.trim() })}>
      <Button
        onclick={() => {
          lib.q = '';
          lib.load();
        }}
      >
        {t('songs.clear')}
      </Button>
    </Empty>
  {:else if web.waiting}<Empty
      title={t(web.link ? 'order.list.reading_link' : 'songs.web.searching')}
      hint={web.link ? undefined : t('songs.no_match', { q: lib.q.trim() })}
    >
      <LoaderCircle class="spin" size={32} aria-hidden="true" />
    </Empty>
  {:else if im.need.length && web.shown}<div class="tools"><Tools /></div>
  {:else if web.linkWhy}<Empty title={t('order.link_failed', { why: web.linkWhy })}>
      <Button onclick={() => web.again()}>{t('common.retry')}</Button>
    </Empty>
  {:else if web.shown && !web.failed}<Empty
      title={t('songs.web.none', { q: lib.q.trim() })}
      hint={t('import.none_hint')}
    />
  {:else if lib.q}<Empty
      title={t('songs.no_match', { q: lib.q.trim() })}
      hint={web.failed ? t('songs.web.failed_h', { p: web.failed }) : undefined}
    >
      {#if web.failed}<Button variant="primary" onclick={() => web.again()}>
          {t('order.search_again')}
        </Button>{:else}<Button
          onclick={() => {
            lib.q = '';
            lib.load();
          }}
        >
          {t('songs.clear')}
        </Button>{/if}
    </Empty>
  {:else if lib.filter === 'all' && !lib.lang && !canImport()}<Empty title={t('songs.empty')}>
      {#if !session.me}<Button variant="primary" href="/login">{t('common.sign_in')}</Button>{/if}
    </Empty>
  {:else if lib.filter === 'all' && !lib.lang}<Empty
      title={t('songs.empty')}
      hint={t('songs.empty_hint')}
    >
      <div class="first">
        {#if canKeep()}<Button variant="primary" href="/import">
            {t('songs.first')}
          </Button>{/if}<Getting />
      </div>
    </Empty>
  {:else}<Empty title={t('common.songs_count', { n: 0 })}>
      <Button
        onclick={() => {
          lib.filter = 'all';
          lib.lang = '';
          lib.load();
        }}
      >
        {t('songs.filter.all')}
      </Button>
    </Empty>{/if}
{/snippet}

{#if phone}
  <main class="phone">
    {#if skin.look.draw.list}<div
        class="skinned"
        style:background-image={`linear-gradient(rgb(6 6 7 / .62), rgb(6 6 7 / .62)), url("${skin.look.draw.list}")`}
      ></div>{/if}
    <header class="head">
      <h1>{t('order.title')}</h1>
      <Button variant="ghost" href="/playlists">
        <ListVideo size={20} />{t('playlists.title')}
      </Button>{#if canKeep()}<Button variant="ghost" href="/import">
          <Download size={20} />{t('common.import')}{#if reviews.mine.length}<span
              class="num"
              aria-label={t('import.review.count', { n: reviews.mine.length })}
            >
              {reviews.mine.length}
            </span>{/if}
        </Button>{/if}
    </header>
    <div class="stick"><Filters bind:input /></div>
    {#if lib.rows.length}
      {#if lib.web.length && lib.items.length}<h2 class="part">{t('order.library')}</h2>{/if}
      <ul>
        {#each lib.items as s, i (s.id)}
          {#if titles[i]}<li class="grp">{nameOf(titles[i]!)}</li>{/if}
          <li data-song={s.id}>
            <PhoneRow
              song={s}
              onclick={() => {
                if (lib.picking) lib.toggle(s);
                else sheet = s;
              }}
            />
            {#if !lib.picking}<AddPill
                title={s.title}
                spot={spotOf(s)}
                disabled={!canQueue(s)}
                onadd={() => askAdd.want(s, {}, (who) => room.enqueue(s, who))}
              />{/if}
          </li>
        {/each}
      </ul>
      <span bind:this={end}></span>
      {#if lib.web.length}
        <h2 class="part">{t('order.web')}<small>{t('order.web_note')}</small></h2>
        <ul>
          {#each lib.web as s (s.id)}{const h = $derived(hitOf(s)!)}
            <li data-song={s.id}>
              <PhoneRow song={s} onclick={() => (sheet = s)} /><AddPill
                title={s.title}
                spot={web.spot(h)}
                busy={web.busy(h)}
                disabled={!!web.why(h)}
                onadd={() => web.play(h)}
              />
            </li>{/each}
        </ul>
        {#if whole}<div class="whole">
            <span class="dim">{t('order.list.from_list')}</span><Button
              onclick={() => {
                const u = whole!;
                lib.q = '';
                lib.load();
                void pick.open([u]);
              }}
            >
              {t('order.list.open_list')}
            </Button>
          </div>{/if}
      {/if}
      {#if web.waiting}<p class="find" role="status">
          <LoaderCircle class="spin" size={20} aria-hidden="true" />{t(
            web.link ? 'order.list.reading_link' : 'songs.web.searching',
          )}
        </p>{:else if im.need.length && web.shown}<div class="tools">
          <Tools />
        </div>{:else if web.failed}<p class="find">{t('songs.web.failed_h', { p: web.failed })}</p>
        <Button onclick={() => web.again()} wide>{t('order.search_again')}</Button>{/if}
    {:else if !lib.loading}{@render empty()}{/if}
  </main>
  <dialog bind:this={dlg} class="full" aria-label={sheet?.title} onclose={() => (sheet = null)}>
    {#if sheet}<div
        class={['bg', { dark: !hitOf(sheet) && sheet.readiness.lyrics && !sheet.hide_lyrics }]}
        style:background-image={sheet.cover ? `url("${fileUrl(sheet.id, sheet.cover.path)}")` : ''}
        style:background-color={sheet.color}
      ></div>
      <div class="col">
        <header>
          <IconButton label={t('common.close')} onclick={() => (sheet = null)}>
            <ChevronDown size={28} />
          </IconButton>
        </header>
        {#if hitOf(sheet)}<WebInfo
            hit={hitOf(sheet)!}
            bind:title
            onadd={() => sheet && add(sheet)}
          />{:else}{#if sheet.readiness.playable && !sheet.away}<Listen
              song={sheet}
              {key}
              fill
            />{/if}<Info
            song={sheet}
            bind:key
            bind:title
            onadd={(n) => sheet && add(sheet, n)}
          />{/if}
      </div>{/if}
  </dialog>
{:else}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <main class={['wide', { leaving, peek }]} onpointerdown={press}>
    <Backdrop bind:el={back} {song} quiet={slow > 0 || leaving} />
    <div class="shade"></div>
    {#if lib.rows.length && song}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <section class="info" onpointerenter={() => wheel?.home()}>
        {#if hitOf(song)}<WebInfo
            hit={hitOf(song)!}
            bind:title
            main={false}
            onadd={() => add(song)}
          />{:else}<Info
            {song}
            bind:key
            bind:title
            brief={roomy}
            main={false}
            onadd={(n) => add(song, n)}
          />{/if}
      </section>
      <section class="list">
        <Wheel
          bind:this={wheel}
          song={lib.song}
          {leaving}
          bind:key
          bind:roomy
          bind:cover
          onconfirm={(s) => add(s)}
        />
      </section>
    {:else if !lib.loading}<div class="none">{@render empty()}</div>{/if}
    <div class="top"><Filters bind:input /></div>
    <div class="side"><Side /></div>
    {#if lib.rows.length}<p class="keys num">
        <span><kbd>↑</kbd><kbd>↓</kbd>{t('songs.keys.move')}</span><span>
          <kbd>←</kbd><kbd>→</kbd>{t('common.key')}
        </span>{#if lib.picking}<span><kbd>Space</kbd>{t('songs.pick.toggle')}</span>{:else}<span>
            <kbd>Enter</kbd>{t('songs.keys.add')}
          </span>{/if}{#if mayInsert() && !lib.picking}<span>
            <kbd>Shift</kbd><kbd>Enter</kbd>{t('songs.keys.next')}
          </span>{/if}<span>{lib.index + 1} / {lib.total + lib.web.length}</span>
      </p>{/if}
  </main>
  {#if target && !lib.picking}<div class={['main', { leaving, peek }]}>
      {#if hitOf(target)}{const h = $derived(hitOf(target)!)}{const sp = $derived(
          web.spot(h),
        )}<Action
          disc
          later
          label={sp ? (sp.at ? t('order.nth', { n: sp.at }) : t('order.playing')) : t('songs.add')}
          disabled={sp?.at === 0 || web.busy(h) || !!web.why(h)}
          onclick={() => add(target)}
        />{:else}<Action
          disc
          later={target.away}
          disabled={!canQueue(target)}
          onclick={() => add(target)}
        />{/if}
    </div>{/if}
{/if}

<PickSheet />
{#if !leaving}<SongMenu {phone} onadd={add} />{/if}

<style>
  .skinned {
    position: fixed;
    inset: 0;
    z-index: -1;
    background-size: cover;
    background-position: center;
  }
  .wide {
    position: fixed;
    inset: 0 0 0;
    overflow: clip;
  }
  .bg {
    position: absolute;
    background-size: cover;
    background-position: center;
  }
  .main {
    position: fixed;
    z-index: 21;
    right: calc(var(--gut) - 14px);
    bottom: calc(12px + var(--job-h, 0px));
  }
  .first {
    display: grid;
    justify-items: center;
    gap: 20px;
  }
  .shade {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(90deg, rgb(6 6 7 / 0.66), rgb(6 6 7 / 0.14) 44%, rgb(6 6 7 / 0.56) 72%),
      linear-gradient(0deg, rgb(6 6 7 / 0.9), rgb(6 6 7 / 0.5) 30%, transparent 58%);
  }
  /* 進場與退場：資訊從左邊、清單從右邊、篩選從上面。退場比進場快 */
  .side {
    transition: opacity 0.2s;
  }
  .info,
  .list,
  .top,
  .keys,
  .main {
    transition:
      translate 0.6s var(--ease),
      scale 0.5s var(--ease),
      opacity 0.2s;
  }
  .shade {
    transition: opacity 0.4s;
  }
  .info {
    animation: from-left 0.6s var(--ease);
  }
  .list {
    animation: from-right 0.6s var(--ease);
  }
  .top {
    animation: from-top 0.6s var(--ease);
  }
  .main {
    animation: pop 0.4s var(--ease);
  }
  @keyframes from-left {
    from {
      translate: -150px 0;
      opacity: 0;
    }
    50% {
      opacity: 1;
    }
  }
  @keyframes from-right {
    from {
      translate: 160px 0;
      opacity: 0;
    }
    50% {
      opacity: 1;
    }
  }
  @keyframes from-top {
    from {
      translate: 0 -48px;
      opacity: 0;
    }
  }
  @keyframes pop {
    from {
      scale: 0.2;
      opacity: 0;
    }
  }
  :global(.calm-motion) :is(.info, .list, .top, .main) {
    animation-name: calm;
  }
  @keyframes calm {
    from {
      opacity: 0;
    }
  }
  .info :global(article > *) {
    transition:
      translate 0.6s var(--ease),
      opacity 0.2s;
  }
  .leaving .info :global(article > :not(h1)) {
    translate: -150px 0;
    opacity: 0;
  }
  .leaving .top {
    translate: 0 -48px;
    opacity: 0;
  }
  .leaving :is(.keys, .side) {
    opacity: 0;
  }
  .main.leaving {
    scale: 0.5;
    opacity: 0;
    pointer-events: none;
  }
  .peek :is(.info, .list, .top, .keys, .side, .shade) {
    opacity: 0;
  }
  .peek .info {
    translate: -60px 0;
  }
  .peek .list {
    translate: 60px 0;
  }
  .main.peek {
    opacity: 0;
  }
  .info {
    position: absolute;
    left: var(--gut);
    bottom: calc(var(--bar-h) + 56px);
    width: min(46vw, 760px);
    max-height: calc(100dvh - var(--nav-h) - var(--bar-h) - 72px);
    display: grid;
    align-content: end;
  }
  .list {
    --foot: calc(var(--bar-h) - 10px);
  }
  .list {
    position: absolute;
    right: 0;
    top: 0;
    bottom: 0;
    width: 48vw;
    -webkit-mask: linear-gradient(
      transparent calc(var(--nav-h) + 100px * var(--scale)),
      #000 calc(var(--nav-h) + 150px * var(--scale)),
      #000 calc(100% - var(--foot) - 50px),
      transparent calc(100% - var(--foot))
    );
    mask: linear-gradient(
      transparent calc(var(--nav-h) + 100px * var(--scale)),
      #000 calc(var(--nav-h) + 150px * var(--scale)),
      #000 calc(100% - var(--foot) - 50px),
      transparent calc(100% - var(--foot))
    );
  }
  .top {
    position: absolute;
    right: var(--gut);
    top: calc(var(--nav-h) + 4px);
    width: calc(48vw - var(--gut) - 72px);
  }
  .none {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
  }
  .keys {
    position: absolute;
    left: var(--gut);
    bottom: calc(var(--bar-h) + 14px);
    display: flex;
    gap: 20px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .keys span {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  kbd {
    font: inherit;
    padding: 0 7px;
    border: 1px solid var(--fill-3);
    border-radius: 5px;
  }
  @media (hover: none) {
    .keys {
      display: none;
    }
  }
  /* 再窄時評級會碰到右下角的按鈕，清單在按鈕上方結束 */
  @media (max-width: 1400px) {
    .list {
      --foot: calc(20px + 136px * var(--scale));
    }
  }
  @media (max-width: 1100px) {
    .top {
      width: calc(48vw - var(--gut));
    }
  }
  /* 手機橫放：搜尋與篩選排成一列，選中的歌不會被蓋住 */
  @media (min-width: 760px) and (max-height: 520px) {
    .info {
      bottom: calc(var(--bar-h) + 12px);
      max-height: calc(100dvh - var(--nav-h) - var(--bar-h) - 72px);
    }
    .top {
      left: var(--gut);
      width: auto;
    }
    .keys {
      display: none;
    }
    .list {
      --foot: var(--bar-h);
    }
    .list {
      -webkit-mask: linear-gradient(
        transparent calc(var(--nav-h) + 52px),
        #000 calc(var(--nav-h) + 72px),
        #000 calc(100% - var(--foot) - 24px),
        transparent calc(100% - var(--foot))
      );
      mask: linear-gradient(
        transparent calc(var(--nav-h) + 52px),
        #000 calc(var(--nav-h) + 72px),
        #000 calc(100% - var(--foot) - 24px),
        transparent calc(100% - var(--foot))
      );
    }
  }
  .phone {
    padding: calc(18px + env(safe-area-inset-top)) var(--gut)
      calc(170px + env(safe-area-inset-bottom));
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: -4px -12px 6px 0;
  }
  .head h1 {
    flex: 1;
  }
  .head > :global(.b) {
    padding: 0 12px;
  }
  .stick {
    position: sticky;
    top: 0;
    z-index: 5;
    background: var(--bg);
    padding: 6px 0 8px;
    margin: 0 calc(var(--gut) * -1);
    padding-inline: var(--gut);
  }
  li {
    position: relative;
    display: flex;
    align-items: center;
    content-visibility: auto;
    contain-intrinsic-size: auto 72px;
    gap: 12px;
  }
  .grp {
    padding: 18px 0 8px;
    font-weight: 700;
    contain-intrinsic-size: auto 50px;
  }
  .stick + ul .grp:first-child {
    padding-top: 8px;
  }
  .part {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 14px;
    margin: 18px 0 4px;
    font-size: var(--t);
  }
  .part small {
    font-size: var(--t-sm);
    font-weight: 400;
    color: var(--ink-2);
  }
  .part:not(:first-child) {
    margin-top: 26px;
  }
  .whole {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 12px 0;
  }
  .tools {
    padding: 18px 0;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 18px 0;
    color: var(--ink-2);
  }
  .full {
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--bg);
    color: inherit;
    overflow: hidden;
  }
  .full[open] {
    animation: up 0.32s var(--ease);
  }
  @keyframes up {
    from {
      transform: translateY(100%);
    }
  }
  .full .bg {
    inset: 0 0 42%;
    -webkit-mask: linear-gradient(#000 40%, transparent);
    mask: linear-gradient(#000 40%, transparent);
  }
  .full .dark {
    filter: brightness(0.45);
  }
  /* 歌詞佔了高度，矮的畫面要捲動；點歌一直看得到 */
  @media (max-width: 759px) and (max-height: 760px) {
    .dark + .col :global(article .range) {
      display: none;
    }
  }
  .col :global(article .act) {
    position: sticky;
    z-index: 1;
    bottom: calc(-28px - env(safe-area-inset-bottom) + 14px);
    margin-inline: calc(var(--gut) * -1);
    padding: 12px var(--gut) calc(14px + env(safe-area-inset-bottom));
    margin-bottom: calc(-14px - env(safe-area-inset-bottom));
    background: linear-gradient(transparent, var(--bg) 14px);
  }
  .col {
    position: relative;
    height: 100%;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: calc(8px + env(safe-area-inset-top)) var(--gut)
      calc(28px + env(safe-area-inset-bottom));
    overflow-y: auto;
  }
  .col header {
    justify-self: start;
    align-self: flex-start;
    margin-left: -8px;
    border-radius: 50%;
    background: rgb(12 12 15 / 0.6);
  }
</style>
