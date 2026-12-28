//! "Sing together" in an online room: waiting room → countdown once everyone is ready → all sing
//! the same song at once → scores and tonight's totals → waiting room for the next song.
//! The song, position and speed are shared by the whole room and only the host can change them; key
//! and mix are each person's own choice.
use super::*;

/// How long to count down after everyone is ready.
pub(super) const COUNT_MS: f64 = 4000.0;
/// The score screen stays at least this long, so there is time to see the ranking and listen to the
/// combined singing.
const RESULT_MS: f64 = 20_000.0;
const LOADED: u8 = 100;
fn performs(k: ClientKind) -> bool {
    matches!(k, ClientKind::Stage | ClientKind::Singer)
}

impl RoomInner {
    pub(super) fn together(&self) -> bool {
        self.room.mode == RoomMode::Together
    }
    /// Whether to move on to the next song by itself. Singing together already stops at the waiting
    /// room, so "auto play" need not be turned on separately.
    pub(super) fn flows(&self, ctx: &Ctx) -> bool {
        ctx.party.autoplay || self.together()
    }
    pub(super) fn result_ms(&self, ctx: &Ctx) -> f64 {
        let ms = ctx.party.show_result_ms as f64;
        if self.together() { ms.max(RESULT_MS) } else { ms }
    }

    /// Who will sing the next song, in joining order. The same person with both a computer and a
    /// phone open counts once, using the one with the stage open.
    fn people(&self) -> Vec<Id> {
        let mut v: Vec<&Member> = self
            .room
            .members
            .iter()
            .filter(|m| m.connected && !m.watching && m.kind != ClientKind::Viewer)
            .collect();
        v.sort_by_key(|m| (!performs(m.kind), !m.ready, m.order));
        let mut seen = HashSet::new();
        v.retain(|m| m.profile.as_ref().is_none_or(|p| seen.insert(p.id.clone())));
        v.sort_by_key(|m| m.order);
        v.into_iter().map(|m| m.id.clone()).collect()
    }
    /// People who are singing and still connected.
    pub(super) fn singing_now(&self) -> Vec<Id> {
        self.room
            .current
            .iter()
            .flat_map(|c| &c.singers)
            .filter_map(|s| s.member_id.clone())
            .filter(|i| self.member(i).is_some_and(|m| m.connected && performs(m.kind)))
            .collect()
    }
    /// When a phone remote changes the key, it changes it on the device the same person is singing
    /// on.
    fn singing_as(&self, id: &str) -> Id {
        let who = self
            .member(id)
            .filter(|m| !performs(m.kind))
            .and_then(|m| m.profile.as_ref())
            .map(|p| &p.id);
        who.and_then(|w| {
            self.room.members.iter().find(|m| {
                m.connected && performs(m.kind) && m.profile.as_ref().is_some_and(|p| &p.id == w)
            })
        })
        .map_or_else(|| id.into(), |m| m.id.clone())
    }
    fn slot_of(&self, id: &str) -> Option<Part> {
        self.room
            .current
            .as_ref()?
            .singers
            .iter()
            .find(|s| s.member_id.as_deref() == Some(id))
            .map(|s| s.part)
    }
    /// One part per person, so the colors stay distinct. People already on the list are not
    /// swapped.
    fn cast(&self, old: &[SingerSlot], people: &[Id]) -> Vec<SingerSlot> {
        let mut out: Vec<SingerSlot> = old
            .iter()
            .filter(|s| s.member_id.as_ref().is_some_and(|m| people.contains(m)))
            .cloned()
            .collect();
        for id in people {
            let profile = self.member(id).and_then(|m| m.profile.clone());
            if let Some(s) = out.iter_mut().find(|s| s.member_id.as_ref() == Some(id)) {
                s.profile = profile;
                continue;
            }
            let Some(part) = Part::EACH.into_iter().find(|p| out.iter().all(|s| s.part != *p))
            else {
                break;
            };
            out.push(SingerSlot { part, profile, mic_id: None, member_id: Some(id.clone()) });
        }
        out
    }

    /// Song change: everyone gets ready again.
    pub(super) fn new_round(&mut self) {
        if !self.together() {
            return;
        }
        for m in &mut self.room.members {
            (m.ready, m.loaded, m.key) = (false, None, None);
        }
        self.room.starts_at = None;
        self.back.clear();
        self.before = self.room.tonight.clone();
    }
    /// A song enters the waiting room. The key chosen by the requester applies only to them.
    pub(super) fn open_round(&mut self, item: &mut QueueItem) {
        item.relay = None;
        let key = std::mem::take(&mut item.key);
        let by = item.requested_by.as_ref().map(|p| p.id.clone());
        if key != 0 {
            for m in self
                .room
                .members
                .iter_mut()
                .filter(|m| by.is_some() && m.profile.as_ref().map(|p| &p.id) == by.as_ref())
            {
                m.key = Some(key);
            }
        }
        let mut people = self.people();
        people.truncate(MAX_TOGETHER);
        item.singers = self.cast(&[], &people);
        // A song cut off midway but with a ranking also counts.
        self.room.round =
            self.history.iter().filter(|h| !h.skipped || !h.performances.is_empty()).count() as u32
                + 1;
    }
    /// The waiting room list updates with who is in the room; the countdown starts when everyone is
    /// ready and stops if someone changes their mind. Call after every action.
    pub fn sync_round(&mut self, ctx: &Ctx, fx: &mut Vec<Effect>) {
        if !self.together() {
            return;
        }
        let mut hit = false;
        if self.room.phase == RoomPhase::Ready
            && let Some(mut c) = self.room.current.take()
        {
            let mut people = self.people();
            for id in people.split_off(people.len().min(MAX_TOGETHER)) {
                if let Some(m) = self.member_mut(&id) {
                    (m.watching, m.ready, hit) = (true, false, true);
                }
            }
            let cast = self.cast(&c.singers, &people);
            if cast != c.singers {
                c.singers = cast;
                hit = true;
            }
            self.room.current = Some(c);
            let all = !people.is_empty()
                && people
                    .iter()
                    .all(|i| self.member(i).is_some_and(|m| m.ready && m.loaded == Some(LOADED)));
            match (all, self.room.starts_at) {
                (true, at) if at.is_none() || self.timer.is_none() => {
                    let at = ctx.now + COUNT_MS;
                    (self.room.starts_at, self.timer, hit) =
                        (Some(at), Some((Timer::Start, at)), true);
                }
                (false, Some(_)) => {
                    (self.room.starts_at, self.timer, hit) = (None, None, true);
                }
                _ => {}
            }
        }
        // The list changed; check in the database whether newly joined people consent to recording.
        let now: Option<(Id, Vec<Id>)> = self.room.current.as_ref().map(|c| {
            (
                c.id.clone(),
                c.singers.iter().filter_map(|s| s.profile.as_ref().map(|p| p.id.clone())).collect(),
            )
        });
        if now != self.asked {
            if now.as_ref().is_some_and(|n| !n.1.is_empty()) {
                fx.push(Effect::Cast);
            }
            self.asked = now;
        }
        if hit {
            self.changed();
        }
    }
    /// Who gets recorded: people who have it on in their singing settings, and those who turned it
    /// on for this song. Each person decides only for themselves.
    pub fn consent(&mut self, ctx: &Ctx) {
        if !self.together() {
            return;
        }
        let Some(mut c) = self.room.current.take() else { return };
        let p = self.prefs_of(&c.id);
        let yes = |x: &Id| {
            !p.refused.contains(x)
                && !ctx.notes.unknown.contains(x)
                && (p.accepted.contains(x) || ctx.notes.agreed.contains(x))
        };
        let ids: Vec<Id> =
            c.singers.iter().filter_map(|s| s.profile.as_ref().map(|p| p.id.clone())).collect();
        let was = (c.record, std::mem::take(&mut c.unrecorded));
        c.record = ctx.recording && keeps(&c, &ctx.party) && ids.iter().any(&yes);
        c.unrecorded = ids.into_iter().filter(|x| !yes(x)).collect();
        let hit = was != (c.record, c.unrecorded.clone());
        self.room.current = Some(c);
        if hit {
            self.changed();
        }
    }
    /// Tonight's totals: the previous ones plus this song.
    pub(super) fn tally(&mut self) {
        if !self.together() {
            return;
        }
        let mut v: Vec<Standing> =
            self.before.iter().map(|s| Standing { was: Some(s.rank), ..s.clone() }).collect();
        for p in &self.results {
            let (Some(id), Some(score)) = (&p.profile_id, &p.score) else { continue };
            if let Some(s) = v.iter_mut().find(|s| &s.profile.id == id) {
                s.total += score.total;
                s.songs += 1;
                continue;
            }
            let Some(profile) = self
                .room
                .current
                .iter()
                .flat_map(|c| &c.singers)
                .filter_map(|s| s.profile.as_ref())
                .find(|x| &x.id == id)
            else {
                continue;
            };
            v.push(Standing {
                profile: profile.clone(),
                total: score.total,
                songs: 1,
                rank: 0,
                was: None,
            });
        }
        v.sort_by(|a, b| b.total.total_cmp(&a.total));
        for i in 0..v.len() {
            v[i].rank =
                if i > 0 && v[i].total == v[i - 1].total { v[i - 1].rank } else { i as u32 + 1 };
        }
        self.room.tonight = v;
    }

    /// Ready, watching, loading progress and one's own key. `other` is someone else the host wants
    /// to change.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn set_round_member(
        &mut self,
        id: &str,
        other: Option<&str>,
        ready: Option<bool>,
        watching: Option<bool>,
        loaded: Option<u8>,
        key: Option<i8>,
        ctx: &Ctx,
    ) -> Res<()> {
        if !self.together()
            || (ready.is_none() && watching.is_none() && loaded.is_none() && key.is_none())
        {
            return Ok(());
        }
        if other.is_some() {
            self.need_admin(id)?;
            if ready.is_some() || loaded.is_some() || key.is_some() || watching == Some(false) {
                return err(ErrorCode::Forbidden, "only the member can change this");
            }
        }
        let id = other.unwrap_or(id).to_string();
        let Some(m) = self.member(&id) else { return err(ErrorCode::NotFound, "member not found") };
        if watching == Some(false) && m.watching {
            if m.kind == ClientKind::Viewer {
                return err(ErrorCode::Forbidden, "viewers cannot sing");
            }
            if self.people().len() >= MAX_TOGETHER {
                return err(ErrorCode::RoomFull, "everyone who fits is already singing");
            }
        }
        if ready == Some(true) && !performs(m.kind) {
            return err(ErrorCode::Conflict, "open the stage first");
        }
        let Some(m) = self.member_mut(&id) else { return Ok(()) };
        if let Some(w) = watching {
            m.watching = w;
            if w {
                m.ready = false;
            }
        }
        if let Some(r) = ready {
            m.ready = r && !m.watching;
        }
        if let Some(l) = loaded {
            m.loaded = Some(l.min(LOADED));
        }
        if let Some(k) = key {
            m.key = Some(k.clamp(-12, 12));
        }
        // Switched to watching midway: leave this song. If the last person also left, move to the
        // next song.
        if watching == Some(true)
            && self.room.phase == RoomPhase::Singing
            && self.slot_of(&id).is_some()
        {
            if let Some(c) = &mut self.room.current {
                c.singers.retain(|s| s.member_id.as_ref() != Some(&id));
            }
            if self.singing_now().is_empty() {
                self.advance(ctx, false);
            }
        }
        Ok(())
    }
    /// Commands with different rules when singing together. Returns the commands that still need
    /// the normal rules.
    pub(super) fn apply_together(
        &mut self,
        id: &str,
        m: ClientMessage,
        ctx: &Ctx,
    ) -> Res<Option<ClientMessage>> {
        use ClientMessage as M;
        let phase = self.room.phase;
        let mine = |s: &Self| {
            s.room.current.as_ref().and_then(|c| c.requested_by.as_ref()).is_some_and(|p| {
                s.member(id).and_then(|m| m.profile.as_ref()).is_some_and(|x| x.id == p.id)
            })
        };
        match m {
            // The host stops waiting: those ready sing first, and the others watch this song.
            M::Play if phase == RoomPhase::Ready => {
                self.need_admin(id)?;
                let go: Vec<Id> = self
                    .people()
                    .into_iter()
                    .filter(|i| self.member(i).is_some_and(|m| m.ready))
                    .collect();
                if go.is_empty() {
                    return err(ErrorCode::Conflict, "nobody is ready");
                }
                if let Some(c) = &mut self.room.current {
                    c.singers.retain(|s| s.member_id.as_ref().is_some_and(|m| go.contains(m)));
                }
                self.start(ctx.now);
                self.changed();
            }
            M::Play | M::Skip
                if phase == RoomPhase::Result
                    || (phase == RoomPhase::Idle && matches!(m, M::Play)) =>
            {
                if phase == RoomPhase::Result {
                    self.need_admin(id)?;
                }
                self.advance(ctx, true);
                self.changed();
            }
            M::PlayNow { item_id } => {
                self.need_admin(id)?;
                let i = self.find(&item_id)?;
                if self.room.queue[i].job_id.is_some() {
                    return err(ErrorCode::SongNotReady, "song is still being prepared");
                }
                let item = self.room.queue.remove(i);
                self.room.queue.insert(0, item);
                // When switching to another song midway, show the score first and then return to
                // the waiting room.
                if !self.cut_short(ctx) {
                    self.advance(ctx, true);
                }
                self.changed();
            }
            // The requester can replace their own song if it has not started.
            M::Skip if phase == RoomPhase::Ready && mine(self) => {
                self.advance(ctx, false);
                self.changed();
            }
            M::Pause if phase == RoomPhase::Ready => {
                return err(ErrorCode::Conflict, "the song starts when everyone is ready");
            }
            M::Play
            | M::Pause
            | M::Restart
            | M::Skip
            | M::Seek { .. }
            | M::SetRate { .. }
            | M::SetLoop { .. } => {
                self.need_admin(id)?;
                return Ok(Some(m));
            }
            // Only you return to the waiting room; once everyone has, move to the next song.
            M::DismissResult => {
                if phase != RoomPhase::Result {
                    return Ok(None);
                }
                self.back.insert(id.into());
                if self
                    .room
                    .members
                    .iter()
                    .filter(|m| m.connected && performs(m.kind))
                    .all(|m| self.back.contains(&m.id))
                {
                    self.advance(ctx, false);
                    self.changed();
                }
            }
            M::SetKey { key } => {
                let at = self.singing_as(id);
                self.set_round_member(&at, None, None, None, None, Some(key), ctx)?;
                self.changed();
            }
            // Volume, vocal assist and guide vocals are on each person's own device and do not
            // affect others.
            M::SetMix { .. } | M::SetFillIn { .. } | M::SetGuideVoice { .. } => {}
            M::SetRecord { item_id, on, profile_id } if self.is_current(&item_id) => {
                let me = self.member(id).and_then(|m| m.profile.as_ref()).map(|p| p.id.clone());
                let Some(who) = profile_id.or(me.clone()) else {
                    return err(ErrorCode::Unauthorized, "sign in first");
                };
                if Some(&who) != me.as_ref() && (on || self.need_admin(id).is_err()) {
                    return err(ErrorCode::Forbidden, "only the singer can agree to be recorded");
                }
                if on && !ctx.recording {
                    return err(ErrorCode::FeatureDisabled, "recording is disabled in settings");
                }
                if on && self.room.current.as_ref().is_some_and(|c| !keeps(c, &ctx.party)) {
                    return err(ErrorCode::Conflict, "this song is deleted after singing");
                }
                let p = self.prefs.entry(item_id).or_default();
                if on {
                    p.refused.remove(&who);
                    p.accepted.insert(who);
                } else {
                    p.accepted.remove(&who);
                    p.refused.insert(who);
                }
                self.consent(ctx);
            }
            M::SetRelay { item_id, .. } if self.is_current(&item_id) => {
                return err(ErrorCode::Conflict, "everyone sings the whole song in this room");
            }
            M::UpdateItem { item_id, key, rate, scoring, reactions, keep, .. }
                if self.is_current(&item_id) =>
            {
                if let Some(k) = key {
                    let at = self.singing_as(id);
                    self.set_round_member(&at, None, None, None, None, Some(k), ctx)?;
                    self.changed();
                }
                if rate.is_none() && scoring.is_none() && reactions.is_none() && keep.is_none() {
                    return Ok(None);
                }
                if rate.is_some() || !mine(self) {
                    self.need_admin(id)?;
                }
                return Ok(Some(M::UpdateItem {
                    item_id,
                    key: None,
                    rate,
                    scoring,
                    singers: None,
                    reactions,
                    keep,
                }));
            }
            // People not taking part cannot send scores. Pitch is visible only to watchers and need
            // not be sent to those singing.
            M::Live { mut score } => {
                let Some(part) = self.slot_of(id) else { return Ok(None) };
                score.part = part;
                return Ok(Some(M::Live { score }));
            }
            M::Pitch { mut frames, .. } => {
                let Some(part) = self.slot_of(id) else { return Ok(None) };
                clean(&mut frames);
                if frames.is_empty() {
                    return Ok(None);
                }
                let m = encode(&ServerMessage::Pitch { member_id: Some(id.into()), part, frames });
                for (i, c) in &self.conns {
                    if c.lost_at.is_none() && self.slot_of(i).is_none() {
                        c.out.lossy(m.clone());
                    }
                }
            }
            m => return Ok(Some(m)),
        }
        Ok(None)
    }
    /// Switch to singing together, or back to another mode. It cannot be switched midway, or scores
    /// would not match.
    pub(super) fn switch_together(&mut self, mode: RoomMode, ctx: &Ctx) -> Res<()> {
        let old = self.room.mode;
        if old == mode || (old != RoomMode::Together && mode != RoomMode::Together) {
            self.room.mode = mode;
            return Ok(());
        }
        if self.room.phase == RoomPhase::Singing {
            return err(ErrorCode::Conflict, "finish the song first");
        }
        self.room.mode = mode;
        self.room.starts_at = None;
        if self.room.phase == RoomPhase::Ready {
            (self.timer, self.hold) = (None, false);
        }
        if mode == RoomMode::Together {
            self.new_round();
        }
        match self.room.phase {
            RoomPhase::Ready => {
                if let Some(mut c) = self.room.current.take() {
                    if mode != RoomMode::Together {
                        let by = c.requested_by.clone();
                        let member_id =
                            by.as_ref().and_then(|p| self.present(&p.id)).map(|m| m.id.clone());
                        c.singers = vec![SingerSlot {
                            part: Part::A,
                            profile: by,
                            mic_id: None,
                            member_id,
                        }];
                    }
                    self.make_current(c);
                    self.arm_start(ctx.now);
                }
            }
            RoomPhase::Idle if mode == RoomMode::Together => self.advance(ctx, false),
            _ => {}
        }
        Ok(())
    }
}
