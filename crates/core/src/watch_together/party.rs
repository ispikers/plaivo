use super::clock::Clock;
use super::follow::{self, PlayerCommand, PlayerFeed, StepIn};
use super::media::Media;
use super::protocol::*;
use super::relays::normalize_code;
use serde_json::Value;

pub const CONNECT_TIMEOUT_MS: i64 = 10_000;
const SILENCE_MS: i64 = 15_000;
const RESUME_WINDOW_MS: i64 = 300_000;
const HEARTBEAT_MS: i64 = 15_000;
const SPACING_MS: i64 = 250;
const HOLD_MS: i64 = 2000;
const LANE_MS: i64 = 2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Left,
    Ended,
    Kicked,
    Expired,
    Replaced,
    Lost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyError {
    pub code: ErrorCode,
    pub message: String,
    pub re: Option<MsgType>,
}

impl PartyError {
    pub(crate) fn local(code: ErrorCode) -> Self {
        Self {
            code,
            message: String::new(),
            re: None,
        }
    }

    pub fn room_gone(&self) -> bool {
        self.code == ErrorCode::RoomNotFound && self.re == Some(MsgType::Join)
    }
}

impl From<WireError> for PartyError {
    fn from(e: WireError) -> Self {
        Self {
            code: e.code,
            message: e.message,
            re: e.re,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartyState {
    pub connection: Connection,
    pub peer_id: Option<String>,
    pub room: Option<Room>,
    pub media: Option<Media>,
    pub match_: Option<Match>,
    pub offset_ms: i64,
    pub player: PlayerState,
    pub start_pending: bool,
}

impl PartyState {
    pub fn me(&self) -> Option<&Participant> {
        self.room.as_ref()?.participant(self.peer_id.as_deref()?)
    }

    pub fn is_host(&self) -> bool {
        self.me().is_some_and(|p| p.host)
    }

    pub fn can_control(&self) -> bool {
        self.everyone_may(|r| r.control)
    }

    pub fn can_set_media(&self) -> bool {
        self.everyone_may(|r| r.media_control)
    }

    fn everyone_may(&self, setting: impl FnOnce(&Room) -> Control) -> bool {
        self.is_host()
            || (self.me().is_some()
                && self
                    .room
                    .as_ref()
                    .is_some_and(|r| setting(r) == Control::Everyone))
    }

    pub fn in_room(&self) -> bool {
        matches!(
            self.connection,
            Connection::Connected | Connection::Reconnecting
        )
    }

    pub fn offset_adjustable(&self) -> bool {
        self.media.is_some()
            && self.match_.is_some_and(|m| match m.state {
                MatchState::Mismatched => true,
                MatchState::Matched => self.offset_ms != 0,
                MatchState::Searching | MatchState::Unavailable => false,
            })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Action {
        kind: String,
        by: Option<String>,
        by_me: bool,
    },
    ParticipantJoined(Participant),
    ParticipantLeft(Participant),
    Error(PartyError),
    Ended {
        reason: EndReason,
        error: Option<ErrorCode>,
    },
    Failed(PartyError),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Send(String),
    Connect(String),
    Close(u16),
    Player(PlayerCommand),
    Refused(PartyError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Create,
    Join { code: String, create: bool },
}

struct Link {
    code: String,
    peer_id: String,
    token: String,
}

#[derive(Clone, Copy, PartialEq)]
struct Status {
    epoch: i64,
    hold_rev: Option<i64>,
    player: PlayerState,
    match_: Option<Match>,
    offset_ms: i64,
}

#[derive(Clone, Copy)]
enum Held {
    Pause,
    Seek(i64),
    Rate(f64),
}

impl Held {
    fn re(self) -> MsgType {
        match self {
            Held::Pause => MsgType::Pause,
            Held::Seek(_) => MsgType::Seek,
            Held::Rate(_) => MsgType::Rate,
        }
    }
}

struct Hold {
    until: i64,
    held: Held,
    played: bool,
}

pub struct Party {
    name: String,
    client: String,
    state: PartyState,
    request: Option<Request>,
    link: Option<Link>,
    url: Option<String>,
    open: bool,
    answer_by: Option<i64>,
    sample_by: Option<i64>,
    cancel_by: Option<i64>,
    tried: Vec<String>,
    clock: Option<Clock>,
    old_clock: Option<Clock>,
    rev: i64,
    epoch: Option<i64>,
    own_media: Option<Media>,
    ending: bool,
    pending_media: Option<(Media, i64, bool)>,
    waiting_media: Option<(Media, i64, bool)>,
    feed: Option<(PlayerFeed, i64)>,
    away: bool,
    bound: bool,
    applied_rate: Option<f64>,
    nudging: bool,
    nudged: bool,
    catching_up: bool,
    catch_ups: i64,
    last_seek_at: Option<i64>,
    seek_started: Option<i64>,
    play_started: Option<i64>,
    seek_took: Option<i64>,
    play_took: Option<i64>,
    lane_until: Option<i64>,
    seek_in_lane: bool,
    hold: Option<Hold>,
    next_step_at: i64,
    step_now: bool,
    play_at: Option<i64>,
    last_status: Option<(Status, i64)>,
    dropped_at: i64,
    attempt: u32,
    attempt_at: Option<i64>,
    last_recv: i64,
    rng: u64,
    out: Vec<Output>,
    events: Vec<Event>,
}

impl Party {
    pub fn new(name: &str, client: &str, seed: u64) -> Result<Self, PartyError> {
        if !valid_text(name, NAME_MAX) || !valid_client(client) {
            return Err(PartyError::local(ErrorCode::InvalidMessage));
        }
        Ok(Self {
            name: name.into(),
            client: client.into(),
            state: PartyState::default(),
            request: None,
            link: None,
            url: None,
            open: false,
            answer_by: None,
            sample_by: None,
            cancel_by: None,
            tried: Vec::new(),
            clock: None,
            old_clock: None,
            rev: 0,
            epoch: None,
            own_media: None,
            ending: false,
            pending_media: None,
            waiting_media: None,
            feed: None,
            away: false,
            bound: false,
            applied_rate: None,
            nudging: false,
            nudged: false,
            catching_up: false,
            catch_ups: 0,
            last_seek_at: None,
            seek_started: None,
            play_started: None,
            seek_took: None,
            play_took: None,
            lane_until: None,
            seek_in_lane: false,
            hold: None,
            next_step_at: 0,
            step_now: false,
            play_at: None,
            last_status: None,
            dropped_at: 0,
            attempt: 0,
            attempt_at: None,
            last_recv: 0,
            rng: seed | 1,
            out: Vec::new(),
            events: Vec::new(),
        })
    }

    pub fn state(&self) -> &PartyState {
        &self.state
    }

    pub fn request(&self) -> Option<&Request> {
        self.request.as_ref()
    }

    pub fn tried(&self) -> &[String] {
        &self.tried
    }

    pub fn cancelling(&self) -> bool {
        self.cancel_by.is_some()
    }

    pub fn next_deadline(&self) -> Option<i64> {
        let reconnecting = self.state.connection == Connection::Reconnecting;
        let window = reconnecting.then_some(self.dropped_at + RESUME_WINDOW_MS);
        let blocked = [self.hold.as_ref().map(|h| h.until), self.lane_until]
            .into_iter()
            .flatten()
            .max();
        let step = (reconnecting && self.bound)
            .then_some(blocked.map_or(self.next_step_at, |t| t.max(self.next_step_at)));
        let play = self.play_at.filter(|_| reconnecting && self.bound);
        [
            self.answer_by,
            self.attempt_at,
            self.cancel_by,
            window,
            step,
            play,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub fn take_outputs(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.out)
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn relay_now(&self, now: i64) -> Option<i64> {
        self.clock
            .as_ref()
            .and_then(|c| c.relay_now(now))
            .or_else(|| self.old_clock.as_ref()?.relay_now(now))
    }

    pub fn start(&mut self, request: Request, now: i64) -> Result<(), PartyError> {
        if matches!(
            self.state.connection,
            Connection::Connecting | Connection::Connected | Connection::Reconnecting
        ) {
            return Err(PartyError::local(ErrorCode::AlreadyInRoom));
        }
        let request = match request {
            Request::Join { code, create } => Request::Join {
                code: normalize_code(&code)
                    .ok_or_else(|| PartyError::local(ErrorCode::InvalidCode))?,
                create,
            },
            Request::Create => Request::Create,
        };
        self.reset();
        self.away = false;
        self.state.connection = Connection::Connecting;
        self.request = Some(request);
        self.tried.clear();
        self.answer_by = Some(now + CONNECT_TIMEOUT_MS);
        Ok(())
    }

    pub fn on_open(&mut self, url: &str, now: i64, clock: Option<Clock>) {
        let msg = match (self.state.connection, &self.request, &self.link) {
            (Connection::Connecting, Some(Request::Create), _) => ClientMsg::Create {
                name: self.name.clone(),
                client: self.client.clone(),
            },
            (Connection::Connecting, Some(Request::Join { code, create }), _) => ClientMsg::Join {
                code: code.clone(),
                name: self.name.clone(),
                client: self.client.clone(),
                create: *create,
            },
            (Connection::Reconnecting, _, Some(l)) if !self.open => ClientMsg::Resume {
                code: l.code.clone(),
                peer_id: l.peer_id.clone(),
                token: l.token.clone(),
            },
            _ => {
                self.out.push(Output::Close(1000));
                return;
            }
        };
        if self.state.connection == Connection::Connecting {
            self.tried.push(url.into());
        }
        self.url = Some(url.into());
        self.open = true;
        self.attempt_at = None;
        self.clock = Some(clock.unwrap_or_else(|| Clock::new(now)));
        self.rev = 0;
        self.last_recv = now;
        self.answer_by = Some(now + CONNECT_TIMEOUT_MS);
        self.send(msg);
        self.ping(now);
    }

    pub fn on_connect_failed(&mut self, now: i64) {
        match self.state.connection {
            Connection::Connecting => self.fail(PartyError::local(ErrorCode::Unreachable)),
            Connection::Reconnecting if self.answer_by.is_some() && !self.open => {
                self.attempt_failed(now);
            }
            _ => {}
        }
    }

    pub fn on_drop(&mut self, now: i64, code: Option<u16>) {
        if !self.open {
            return;
        }
        self.open = false;
        match self.state.connection {
            Connection::Connecting => self.fail(PartyError::local(ErrorCode::Unreachable)),
            Connection::Connected if code == Some(4000) => self.end(EndReason::Replaced, None),
            Connection::Connected => {
                self.state.connection = Connection::Reconnecting;
                self.sample_by = None;
                self.dropped_at = now;
                self.attempt = 0;
                if let Some(clock) = self.clock.take().filter(|c| c.best().is_some()) {
                    self.old_clock = Some(clock);
                }
                self.last_status = None;
                self.schedule_attempt(now);
            }
            Connection::Reconnecting => self.attempt_failed(now),
            _ => {}
        }
    }

    pub fn on_text(&mut self, now: i64, text: &str) {
        self.last_recv = now;
        if self.cancel_by.is_some() {
            return self.on_cancelled_answer(text);
        }
        match parse(text) {
            ServerMsg::Pong { id, server_time } => {
                if let (Some(clock), Some(id)) = (self.clock.as_mut(), id.as_u64()) {
                    clock.on_pong(id, server_time, now);
                }
            }
            ServerMsg::Joined(j) => self.on_joined(*j, now),
            ServerMsg::Malformed(kind) if kind == "joined" => match self.state.connection {
                Connection::Connecting => {
                    self.send(ClientMsg::Leave);
                    self.fail(PartyError::local(ErrorCode::InvalidMessage));
                }
                Connection::Reconnecting => self.attempt_failed(now),
                _ => {}
            },
            ServerMsg::Room {
                room,
                action,
                media,
            } if self.state.connection == Connection::Connected => {
                self.on_room(*room, action, media, now);
            }
            ServerMsg::Error(e) => self.on_error(e.into(), now),
            ServerMsg::Closed(reason) if self.state.connection == Connection::Connected => {
                let reason = match reason.as_str() {
                    "ended" if self.ending && self.state.is_host() => EndReason::Left,
                    "kicked" => EndReason::Kicked,
                    "expired" => EndReason::Expired,
                    _ => EndReason::Ended,
                };
                self.end(reason, None);
            }
            _ => {}
        }
    }

    fn on_cancelled_answer(&mut self, text: &str) {
        match parse(text) {
            ServerMsg::Joined(_) => self.send(ClientMsg::Leave),
            ServerMsg::Error(e)
                if matches!(
                    e.re,
                    Some(MsgType::Create | MsgType::Join | MsgType::Resume)
                ) => {}
            _ => return,
        }
        self.close_cancelled();
    }

    fn close_cancelled(&mut self) {
        self.cancel_by = None;
        self.close_socket();
    }

    fn close_socket(&mut self) {
        if self.open {
            self.open = false;
            self.out.push(Output::Close(1000));
        }
    }

    fn on_joined(&mut self, j: Joined, now: i64) {
        let resumed = match self.state.connection {
            Connection::Connecting => false,
            Connection::Reconnecting if self.open => true,
            _ => return,
        };
        self.sample_by = self.answer_by.take().filter(|_| !self.synced());
        self.request = None;
        self.link = Some(Link {
            code: j.code,
            peer_id: j.you.peer_id.clone(),
            token: j.you.token,
        });
        self.state.connection = Connection::Connected;
        self.state.peer_id = Some(j.you.peer_id);
        self.rev = j.room.rev;
        let epoch = j.room.epoch;
        let before = self.state.room.replace(j.room);
        if resumed {
            self.diff_participants(before.as_ref());
        }
        let new_epoch = !resumed || self.epoch != Some(epoch) || j.media != self.state.media;
        if new_epoch {
            self.start_epoch(j.media);
        }
        if new_epoch
            && self
                .pending_media
                .as_ref()
                .is_some_and(|(m, ..)| Some(m) == self.state.media.as_ref())
        {
            self.pending_media = None;
        }
        self.attempt = 0;
        self.attempt_at = None;
        self.last_status = None;
        self.step_now = true;
        self.next_step_at = now;
        self.state.player = self.derive_player(now);
        self.pace_status(now);
        match self.pending_media.take() {
            Some((media, position_ms, autoplay)) if self.state.can_set_media() => {
                self.send_media(media, position_ms, autoplay);
            }
            Some(_) => {
                self.waiting_media = None;
                self.rebind();
            }
            None => self.send_waiting(),
        }
    }

    fn on_room(&mut self, room: Room, action: Option<Action>, media: Option<Value>, now: i64) {
        if room.rev <= self.rev {
            return;
        }
        let new_epoch = self.epoch != Some(room.epoch);
        let media = match (new_epoch, media) {
            (false, _) | (true, None) => None,
            (true, Some(Value::Null)) => Some(None),
            (true, Some(v)) => Media::parse(v).map(Some),
        };
        if new_epoch && media.is_none() {
            self.send(ClientMsg::Leave);
            self.end(EndReason::Lost, Some(ErrorCode::InvalidMessage));
            return;
        }
        self.rev = room.rev;
        let before = self.state.room.replace(room);
        if let Some(media) = media {
            self.start_epoch(media);
        }
        self.diff_participants(before.as_ref());
        if let Some(a) = action {
            let by_me = a.by.is_some() && a.by == self.state.peer_id;
            if by_me && self.ends_hold(&a.kind) {
                self.hold = None;
            }
            if by_me && new_epoch && a.kind == "media" && self.state.media.is_some() {
                self.pending_media = None;
                self.send_waiting();
            }
            self.events.push(Event::Action {
                kind: a.kind,
                by: a.by,
                by_me,
            });
        }
        self.step_now = true;
        self.tick(now);
    }

    fn on_error(&mut self, err: PartyError, now: i64) {
        let re = err.re.as_ref();
        match self.state.connection {
            Connection::Connecting if matches!(re, Some(MsgType::Create | MsgType::Join)) => {
                self.answer_by = None;
                self.out.push(Output::Refused(err));
            }
            Connection::Reconnecting if self.open && re == Some(&MsgType::Resume) => {
                if matches!(err.code, ErrorCode::ResumeFailed | ErrorCode::ClientBlocked) {
                    self.end(EndReason::Lost, Some(err.code));
                } else {
                    self.attempt_failed(now);
                }
            }
            Connection::Connected => {
                if re == Some(&MsgType::SetMedia) {
                    self.pending_media = None;
                    self.send_waiting();
                }
                if self.hold.as_ref().is_some_and(|h| {
                    re == Some(&h.held.re()) || (h.played && re == Some(&MsgType::Play))
                }) {
                    self.hold = None;
                    self.step_now = true;
                }
                self.events.push(Event::Error(err));
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, now: i64) {
        if self.cancel_by.is_some_and(|t| now >= t) {
            self.close_cancelled();
        }
        match self.state.connection {
            Connection::Connecting if self.answer_by.is_some_and(|t| now >= t) => {
                return self.fail(PartyError::local(ErrorCode::Unreachable));
            }
            Connection::Reconnecting => {
                if now - self.dropped_at >= RESUME_WINDOW_MS {
                    return self.end(EndReason::Lost, Some(ErrorCode::Unreachable));
                }
                if self.answer_by.is_some_and(|t| now >= t) {
                    self.attempt_failed(now);
                }
                if self.link.is_some()
                    && let Some(url) = &self.url
                    && !self.open
                    && self.attempt_at.is_some_and(|t| now >= t)
                {
                    self.attempt_at = None;
                    self.answer_by = Some(now + CONNECT_TIMEOUT_MS);
                    self.out.push(Output::Connect(url.clone()));
                }
            }
            // SDK.md §7.1: a member that can't learn relay time in the connect timeout counts as dropped.
            Connection::Connected
                if now - self.last_recv >= SILENCE_MS
                    || (self.sample_by.is_some_and(|t| now >= t) && !self.synced()) =>
            {
                self.out.push(Output::Close(1000));
                self.on_drop(now, None);
            }
            Connection::Idle | Connection::Ended => return,
            _ => {}
        }
        self.ping(now);
        if !self.state.in_room() {
            return;
        }
        if self.state.connection == Connection::Connected && self.synced() {
            self.old_clock = None;
            self.sample_by = None;
        }
        if self.hold.as_ref().is_some_and(|h| now >= h.until) {
            self.hold = None;
            self.step_now = true;
        }
        if self.lane_until.is_some_and(|t| now >= t) {
            self.lane_until = None;
            self.seek_in_lane = false;
            self.seek_started = None;
            self.play_started = None;
        }
        if self.play_at.is_some_and(|t| now >= t) {
            self.play_at = None;
            self.step_now = true;
        }
        if self.step_now || now >= self.next_step_at {
            self.run_step(now);
        }
        self.state.player = self.derive_player(now);
        self.state.start_pending = self.play_at.is_some()
            || (self.bound
                && self
                    .state
                    .room
                    .as_ref()
                    .is_some_and(|r| r.phase == Phase::Waiting && r.autoplay));
        if self.state.connection == Connection::Connected {
            self.pace_status(now);
        }
    }

    pub fn set_player(&mut self, epoch: i64, feed: PlayerFeed, now: i64) {
        if self.epoch != Some(epoch) {
            return;
        }
        let changed = self.feed.is_none_or(|(f, _)| {
            (f.paused, f.buffering, f.loading) != (feed.paused, feed.buffering, feed.loading)
        });
        self.feed = Some((feed, now));
        self.away = false;
        if self.lane_until.take().is_some() {
            self.seek_took = self.seek_started.take().map(|t| now - t).or(self.seek_took);
            self.play_took = self.play_started.take().map(|t| now - t).or(self.play_took);
        }
        self.step_now |= changed || std::mem::take(&mut self.seek_in_lane);
        if !feed.can_set_rate {
            self.applied_rate = None;
        }
        self.rebind();
    }

    pub fn detach_player(&mut self) {
        self.release();
        self.away = true;
    }

    pub fn set_match(&mut self, epoch: i64, m: Match) {
        if self.state.media.is_some() && self.epoch == Some(epoch) {
            self.state.match_ = Some(m);
            self.rebind();
        }
    }

    pub fn set_offset(&mut self, offset_ms: i64) -> Result<(), PartyError> {
        if !(-MAX_DURATION_MS..=MAX_DURATION_MS).contains(&offset_ms) {
            return Err(PartyError::local(ErrorCode::InvalidMessage));
        }
        self.state.offset_ms = offset_ms;
        self.end_catch_up();
        self.step_now = true;
        Ok(())
    }

    pub fn play(&mut self) -> Result<(), PartyError> {
        self.controller()?;
        self.send(ClientMsg::Play);
        if let Some(h) = &mut self.hold {
            h.played = true;
        }
        Ok(())
    }

    pub fn pause(&mut self, now: i64) -> Result<(), PartyError> {
        self.controller()?;
        let position_ms = self
            .bound
            .then(|| (self.player_position(now) - self.state.offset_ms).max(0));
        if self.bound {
            self.command(PlayerCommand::Pause, now);
        }
        self.send(ClientMsg::Pause { position_ms });
        self.hold_for(Held::Pause, now);
        Ok(())
    }

    pub fn seek(&mut self, position_ms: i64, now: i64) -> Result<(), PartyError> {
        self.controller()?;
        if !(0..=MAX_INT).contains(&position_ms) {
            return Err(PartyError::local(ErrorCode::InvalidMessage));
        }
        if self.bound {
            self.end_catch_up();
            self.command(PlayerCommand::Seek(position_ms), now);
        }
        let sent = (position_ms - self.state.offset_ms).max(0);
        self.send(ClientMsg::Seek { position_ms: sent });
        self.hold_for(Held::Seek(sent), now);
        Ok(())
    }

    pub fn set_rate(&mut self, rate: f64, now: i64) -> Result<(), PartyError> {
        self.controller()?;
        if !(0.5..=2.0).contains(&rate) {
            return Err(PartyError::local(ErrorCode::InvalidMessage));
        }
        if self.bound && self.feed.is_some_and(|(f, _)| f.can_set_rate) {
            self.command(PlayerCommand::SetRate(follow::round_rate(rate)), now);
            self.nudged = false;
        }
        self.send(ClientMsg::Rate { rate });
        self.hold_for(Held::Rate(rate), now);
        Ok(())
    }

    pub fn set_media(
        &mut self,
        media: Media,
        position_ms: i64,
        autoplay: bool,
    ) -> Result<(), PartyError> {
        let queue = match self.state.connection {
            Connection::Reconnecting => self.state.can_set_media(),
            Connection::Connecting => self.request == Some(Request::Create),
            _ => false,
        };
        if !queue {
            self.member()?;
            if !self.state.can_set_media() {
                return Err(PartyError::local(ErrorCode::Forbidden));
            }
        }
        if media.check(true).is_err() || !(0..=MAX_INT).contains(&position_ms) {
            return Err(PartyError::local(ErrorCode::InvalidMessage));
        }
        if queue || self.pending_media.is_some() {
            self.waiting_media = Some((media, position_ms, autoplay));
        } else {
            self.send_media(media, position_ms, autoplay);
        }
        self.rebind();
        Ok(())
    }

    fn send_media(&mut self, media: Media, position_ms: i64, autoplay: bool) {
        self.own_media = Some(media.clone());
        self.send(ClientMsg::SetMedia {
            media: Box::new(media.clone()),
            position_ms,
            autoplay,
        });
        self.pending_media = Some((media, position_ms, autoplay));
    }

    fn send_waiting(&mut self) {
        if let Some((media, position_ms, autoplay)) = self.waiting_media.take()
            && self.state.can_set_media()
        {
            self.send_media(media, position_ms, autoplay);
        }
        self.rebind();
    }

    fn hold_for(&mut self, held: Held, now: i64) {
        self.hold = Some(Hold {
            until: now + HOLD_MS,
            held,
            played: false,
        });
    }

    fn ends_hold(&self, kind: &str) -> bool {
        let (Some(h), Some(room)) = (&self.hold, &self.state.room) else {
            return false;
        };
        match (h.held, kind) {
            (_, "play") => h.played,
            (Held::Pause, "pause") => true,
            (Held::Seek(sent), "seek") => {
                let duration = self.state.media.as_ref().map_or(sent, |m| m.duration_ms);
                room.position_ms == sent.min(duration)
            }
            (Held::Rate(sent), "rate") => room.rate == sent,
            _ => false,
        }
    }

    fn end_catch_up(&mut self) {
        self.catching_up = false;
        self.catch_ups = 0;
    }

    fn synced(&self) -> bool {
        self.clock.as_ref().is_some_and(|c| c.best().is_some())
    }

    pub fn set_control(&mut self, mode: Control) -> Result<(), PartyError> {
        self.host_send(ClientMsg::SetControl { mode })
    }

    pub fn set_media_control(&mut self, mode: Control) -> Result<(), PartyError> {
        self.host_send(ClientMsg::SetMediaControl { mode })
    }

    pub fn lock(&mut self, locked: bool) -> Result<(), PartyError> {
        self.host_send(ClientMsg::Lock { locked })
    }

    pub fn end_room(&mut self) -> Result<(), PartyError> {
        self.host_send(ClientMsg::End)?;
        self.ending = true;
        Ok(())
    }

    pub fn transfer_host(&mut self, peer_id: &str) -> Result<(), PartyError> {
        self.known_peer(peer_id)?;
        self.host_send(ClientMsg::TransferHost {
            peer_id: peer_id.into(),
        })
    }

    pub fn kick(&mut self, peer_id: &str) -> Result<(), PartyError> {
        self.known_peer(peer_id)?;
        self.host_send(ClientMsg::Kick {
            peer_id: peer_id.into(),
        })
    }

    pub fn leave(&mut self) {
        match self.state.connection {
            Connection::Connected => {
                self.send(ClientMsg::Leave);
                self.end(EndReason::Left, None);
            }
            Connection::Reconnecting if self.open => {
                self.keep_for_answer(|p| p.end(EndReason::Left, None));
            }
            Connection::Reconnecting => self.end(EndReason::Left, None),
            Connection::Connecting if self.open => {
                self.keep_for_answer(|p| p.fail(PartyError::local(ErrorCode::Cancelled)));
            }
            Connection::Connecting => self.fail(PartyError::local(ErrorCode::Cancelled)),
            _ => {}
        }
    }

    // SDK §14 and §7.2: a sent create, join or resume keeps its socket so a late joined gets a leave.
    fn keep_for_answer(&mut self, finish: impl FnOnce(&mut Self)) {
        let cancel_by = self.answer_by.take();
        self.open = false;
        finish(self);
        self.open = true;
        self.cancel_by = cancel_by;
    }

    pub fn retry(&mut self, now: i64) {
        self.close_socket();
        self.clock = None;
        self.answer_by = Some(now + CONNECT_TIMEOUT_MS);
    }

    pub fn fail(&mut self, err: PartyError) {
        self.reset();
        self.request = None;
        self.state.connection = Connection::Idle;
        self.events.push(Event::Failed(err));
    }

    fn end(&mut self, reason: EndReason, error: Option<ErrorCode>) {
        self.release();
        self.reset();
        self.own_media = None;
        self.state.connection = Connection::Ended;
        self.events.push(Event::Ended { reason, error });
    }

    fn reset(&mut self) {
        self.cancel_by = None;
        self.close_socket();
        self.state = PartyState {
            connection: self.state.connection,
            ..PartyState::default()
        };
        self.link = None;
        self.url = None;
        self.answer_by = None;
        self.sample_by = None;
        self.clock = None;
        self.old_clock = None;
        self.rev = 0;
        self.ending = false;
        self.epoch = None;
        self.pending_media = None;
        self.waiting_media = None;
        self.bound = false;
        self.nudging = false;
        self.hold = None;
        self.play_at = None;
        self.lane_until = None;
        self.seek_in_lane = false;
        self.last_status = None;
        self.attempt = 0;
        self.attempt_at = None;
    }

    fn release(&mut self) {
        if self.nudged
            && let Some(room) = &self.state.room
        {
            self.out
                .push(Output::Player(PlayerCommand::SetRate(follow::round_rate(
                    room.rate,
                ))));
        }
        self.feed = None;
        self.bound = false;
        self.nudging = false;
        self.nudged = false;
        self.end_catch_up();
        self.play_at = None;
        self.lane_until = None;
        self.seek_in_lane = false;
        self.last_seek_at = None;
        self.seek_started = None;
        self.play_started = None;
        self.seek_took = None;
        self.play_took = None;
    }

    fn start_epoch(&mut self, media: Option<Media>) {
        self.epoch = self.state.room.as_ref().map(|r| r.epoch);
        self.state.offset_ms = 0;
        self.last_seek_at = None;
        let own = media.is_some() && media == self.own_media;
        self.state.match_ = match &media {
            None => None,
            Some(_) if own => Some(Match {
                state: MatchState::Matched,
                delta_ms: Some(0),
            }),
            Some(_) => Some(Match {
                state: MatchState::Searching,
                delta_ms: None,
            }),
        };
        self.state.media = media;
        self.bound = false;
        if !own && self.feed.is_some() {
            self.out.push(Output::Player(PlayerCommand::Pause));
            self.release();
        }
        self.rebind();
    }

    fn rebind(&mut self) {
        let matched = self
            .state
            .match_
            .is_some_and(|m| matches!(m.state, MatchState::Matched | MatchState::Mismatched));
        let bound = matched
            && self.feed.is_some()
            && self.state.media.is_some()
            && self.pending_media.is_none()
            && self.waiting_media.is_none();
        if bound != self.bound {
            self.end_catch_up();
        }
        if bound && !self.bound {
            self.nudging = false;
            self.applied_rate = None;
            if let (Some((feed, _)), Some(room)) = (self.feed, &self.state.room)
                && feed.can_set_rate
            {
                let rate = follow::round_rate(room.rate);
                self.applied_rate = Some(rate);
                self.nudged = false;
                self.out.push(Output::Player(PlayerCommand::SetRate(rate)));
            }
            self.step_now = true;
        }
        if !bound {
            self.play_at = None;
        }
        self.bound = bound;
    }

    fn player_position(&self, now: i64) -> i64 {
        self.feed.map_or(0, |(f, at)| {
            let moving = !f.paused && !f.buffering && !f.loading;
            if moving {
                f.position_ms + ((now - at) as f64 * self.applied_rate.unwrap_or(1.0)) as i64
            } else {
                f.position_ms
            }
        })
    }

    fn run_step(&mut self, now: i64) {
        if self.hold.is_some() || self.lane_until.is_some() {
            return;
        }
        self.step_now = false;
        self.next_step_at = now + follow::TICK_MS;
        let (Some((feed, _)), Some(room), Some(media), Some(relay_now)) = (
            self.feed,
            &self.state.room,
            &self.state.media,
            self.relay_now(now),
        ) else {
            return;
        };
        if !self.bound {
            return;
        }
        let player = PlayerFeed {
            position_ms: self.player_position(now),
            ..feed
        };
        let step = follow::step(&StepIn {
            room,
            duration_ms: media.duration_ms,
            relay_now,
            offset_ms: self.state.offset_ms,
            player: &player,
            applied_rate: self.applied_rate,
            nudging: self.nudging,
            since_seek_ms: self.last_seek_at.map(|t| now - t),
            seek_took_ms: self.seek_took,
            play_took_ms: self.play_took,
            catching_up: self.catching_up,
            catch_ups: self.catch_ups,
        });
        self.nudging = step.nudging;
        self.catching_up = step.catching_up;
        self.catch_ups = step.catch_ups;
        self.play_at = step.play_in_ms.map(|d| now + d);
        for action in step.actions {
            match action {
                PlayerCommand::SetRate(_) => self.nudged = step.nudging,
                PlayerCommand::Play => self.play_started = Some(now),
                _ => {}
            }
            self.command(action, now);
        }
    }

    fn command(&mut self, action: PlayerCommand, now: i64) {
        match action {
            PlayerCommand::SetRate(r) => self.applied_rate = Some(r),
            PlayerCommand::Seek(_) => {
                self.last_seek_at = Some(now);
                self.seek_started = Some(now);
                self.seek_in_lane = true;
            }
            _ => {}
        }
        self.lane_until = Some(now + LANE_MS);
        self.out.push(Output::Player(action));
    }

    fn derive_player(&self, now: i64) -> PlayerState {
        let (Some(room), Some(media)) = (&self.state.room, &self.state.media) else {
            return PlayerState::Idle;
        };
        if self
            .state
            .match_
            .is_some_and(|m| m.state == MatchState::Unavailable)
            || self.away
        {
            return PlayerState::Idle;
        }
        let Some((feed, _)) = self.feed.filter(|_| self.bound) else {
            return PlayerState::Loading;
        };
        let relay_now = self.relay_now(now);
        if feed.loading
            || self.seek_in_lane
            || self.catching_up
            || (room.phase == Phase::Playing && relay_now.is_none())
        {
            return PlayerState::Loading;
        }
        let relay_now = relay_now.unwrap_or(0);
        let held = follow::hold_at(room, relay_now, self.state.offset_ms, feed.duration_ms);
        if held.is_some_and(|(at, _)| {
            (self.player_position(now) - at).abs() > feed.seek_accuracy_ms.max(500)
        }) {
            return PlayerState::Loading;
        }
        let following = held.is_none() && room.running(relay_now);
        let player = PlayerFeed {
            position_ms: self.player_position(now),
            ..feed
        };
        match (feed.buffering, following) {
            (true, true) => PlayerState::Buffering,
            (true, false) => PlayerState::Loading,
            (false, true)
                if follow::far(
                    room,
                    media.duration_ms,
                    relay_now,
                    self.state.offset_ms,
                    &player,
                ) =>
            {
                PlayerState::Loading
            }
            _ => PlayerState::Ready,
        }
    }

    fn pace_status(&mut self, now: i64) {
        let Some(epoch) = self.epoch else { return };
        let hold_rev = self.state.room.as_ref().and_then(|r| r.hold_rev);
        let status = Status {
            epoch,
            hold_rev,
            player: self.state.player,
            match_: self.state.match_,
            offset_ms: self.state.offset_ms,
        };
        let due = match self.last_status {
            None => true,
            Some((last, _)) if (last.epoch, last.hold_rev) != (epoch, hold_rev) => true,
            Some((last, at)) if last != status => now - at >= SPACING_MS,
            Some((_, at)) => now - at >= HEARTBEAT_MS,
        };
        if due {
            let rtt_ms = self.clock.as_ref().and_then(Clock::best).map(|b| b.rtt_ms);
            self.send(ClientMsg::Status {
                epoch,
                player: status.player,
                match_: status.match_,
                offset_ms: status.offset_ms,
                rtt_ms,
                hold_rev,
            });
            self.last_status = Some((status, now));
        }
    }

    fn diff_participants(&mut self, before: Option<&Room>) {
        let (Some(before), Some(after)) = (before, &self.state.room) else {
            return;
        };
        let joined = after
            .participants
            .iter()
            .filter(|p| before.participant(&p.peer_id).is_none());
        let left = before
            .participants
            .iter()
            .filter(|p| after.participant(&p.peer_id).is_none());
        self.events
            .extend(joined.cloned().map(Event::ParticipantJoined));
        self.events
            .extend(left.cloned().map(Event::ParticipantLeft));
    }

    fn ping(&mut self, now: i64) {
        if let Some(id) = self
            .clock
            .as_mut()
            .filter(|_| self.open)
            .and_then(|c| c.due_ping(now))
        {
            self.send(ClientMsg::Ping { id: id.into() });
        }
    }

    fn schedule_attempt(&mut self, now: i64) {
        self.attempt += 1;
        let u = self.random();
        self.attempt_at = Some(now + follow::backoff_ms(self.attempt, u));
    }

    fn attempt_failed(&mut self, now: i64) {
        self.close_socket();
        self.answer_by = None;
        self.clock = None;
        self.schedule_attempt(now);
    }

    fn random(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    fn send(&mut self, msg: ClientMsg) {
        self.out.push(Output::Send(msg.to_json()));
    }

    fn member(&self) -> Result<(), PartyError> {
        if self.state.connection == Connection::Connected {
            Ok(())
        } else {
            Err(PartyError::local(ErrorCode::NotInRoom))
        }
    }

    fn controller(&self) -> Result<(), PartyError> {
        self.member()?;
        if self.state.media.is_none() {
            return Err(PartyError::local(ErrorCode::InvalidMessage));
        }
        if self.state.can_control() {
            Ok(())
        } else {
            Err(PartyError::local(ErrorCode::Forbidden))
        }
    }

    fn host(&self) -> Result<(), PartyError> {
        self.member()?;
        if self.state.is_host() {
            Ok(())
        } else {
            Err(PartyError::local(ErrorCode::Forbidden))
        }
    }

    fn host_send(&mut self, msg: ClientMsg) -> Result<(), PartyError> {
        self.host()?;
        self.send(msg);
        Ok(())
    }

    fn known_peer(&self, peer_id: &str) -> Result<(), PartyError> {
        self.host()?;
        match self
            .state
            .room
            .as_ref()
            .and_then(|r| r.participant(peer_id))
        {
            Some(_) => Ok(()),
            None => Err(PartyError::local(ErrorCode::InvalidMessage)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OFFSET: i64 = 1_000_000;
    const URL: &str = "wss://relay.test/v1/ws";
    const DURATION: i64 = 6_960_000;

    #[derive(Default)]
    struct Drained {
        sent: Vec<Value>,
        commands: Vec<PlayerCommand>,
        other: Vec<Output>,
    }

    fn drain(p: &mut Party, now: i64) -> Drained {
        let mut d = Drained::default();
        loop {
            let outputs = p.take_outputs();
            if outputs.is_empty() {
                return d;
            }
            for o in outputs {
                match o {
                    Output::Send(text) => {
                        let v: Value = serde_json::from_str(&text).unwrap();
                        if v["type"] == "ping" {
                            p.on_text(
                                now,
                                &json!({"type": "pong", "id": v["id"], "serverTime": now + OFFSET})
                                    .to_string(),
                            );
                        } else {
                            d.sent.push(v);
                        }
                    }
                    Output::Player(c) => d.commands.push(c),
                    o => d.other.push(o),
                }
            }
        }
    }

    fn snapshot(rev: i64, epoch: i64, phase: &str, position: i64, at: i64, host: bool) -> Value {
        let participant = |id: &str, host: bool| json!({"peerId": id, "name": id, "client": "Test/1", "host": host, "connected": true, "player": "idle", "match": null, "offsetMs": 0});
        json!({
            "rev": rev, "code": "K7MQ2X", "epoch": epoch, "phase": phase, "positionMs": position, "atMs": at, "rate": 1.0,
            "control": "host", "locked": false, "waitingOn": [], "participants": [participant("p1", host), participant("p2", !host)]
        })
    }

    fn movie() -> Value {
        json!({"kind": "movie", "title": "Arrival", "durationMs": DURATION})
    }

    fn room_msg(mut room: Value, media: Option<Value>, action: Option<Value>) -> String {
        room["type"] = "room".into();
        if let Some(m) = media {
            room["media"] = m;
        }
        if let Some(a) = action {
            room["action"] = a;
        }
        room.to_string()
    }

    fn ended(p: &mut Party) -> Option<EndReason> {
        p.take_events().into_iter().find_map(|e| match e {
            Event::Ended { reason, .. } => Some(reason),
            _ => None,
        })
    }

    fn joined(now: i64, room: Value, media: Value) -> Party {
        let mut p = Party::new("Tester", "Plaivo/0.1.0", 7).unwrap();
        p.start(
            Request::Join {
                code: "k7m-q2x".into(),
                create: false,
            },
            now,
        )
        .unwrap();
        p.on_open(URL, now, None);
        let d = drain(&mut p, now);
        assert_eq!(
            d.sent[0],
            json!({"type": "join", "code": "K7MQ2X", "name": "Tester", "client": "Plaivo/0.1.0"})
        );
        let token = "a".repeat(43);
        p.on_text(now, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": room, "media": media, "serverTime": 0}).to_string());
        assert_eq!(p.state().connection, Connection::Connected);
        p
    }

    struct Sim {
        pos: f64,
        paused: bool,
        rate: f64,
        ignore_play_until: i64,
    }

    impl Sim {
        fn apply(&mut self, c: PlayerCommand, now: i64) {
            match c {
                PlayerCommand::Pause => self.paused = true,
                PlayerCommand::Play if now >= self.ignore_play_until => self.paused = false,
                PlayerCommand::Play => {}
                PlayerCommand::Seek(p) => self.pos = p as f64,
                PlayerCommand::SetRate(r) => self.rate = r,
            }
        }

        fn feed(&self) -> PlayerFeed {
            PlayerFeed {
                position_ms: self.pos as i64,
                duration_ms: Some(DURATION),
                paused: self.paused,
                buffering: false,
                loading: false,
                can_set_rate: true,
                seek_accuracy_ms: 0,
            }
        }
    }

    fn run(
        p: &mut Party,
        sim: &mut Sim,
        now: &mut i64,
        ms: i64,
        log: &mut Vec<(i64, PlayerCommand)>,
    ) {
        for _ in 0..ms / 100 {
            if !sim.paused {
                sim.pos += 100.0 * sim.rate;
            }
            *now += 100;
            p.set_player(1, sim.feed(), *now);
            p.tick(*now);
            for c in drain(p, *now).commands {
                log.push((*now, c));
                sim.apply(c, *now);
            }
        }
    }

    #[test]
    fn follows_a_playing_room_with_a_simulated_player() {
        let mut now = 10_000;
        let start = now + OFFSET + 1000;
        let mut p = joined(
            now,
            snapshot(5, 1, "playing", 60_000, start, false),
            movie(),
        );
        assert_eq!(p.state().match_.unwrap().state, MatchState::Searching);
        p.set_match(
            1,
            Match {
                state: MatchState::Matched,
                delta_ms: Some(0),
            },
        );
        let mut sim = Sim {
            pos: 0.0,
            paused: true,
            rate: 1.0,
            ignore_play_until: now + 3600,
        };
        let mut log = Vec::new();
        run(&mut p, &mut sim, &mut now, 900, &mut log);
        assert!(
            log.iter().any(|(_, c)| *c == PlayerCommand::Seek(60_000)),
            "{log:?}"
        );
        assert!(sim.paused);
        assert_eq!(p.state().player, PlayerState::Ready);
        assert!(p.state().start_pending);

        run(&mut p, &mut sim, &mut now, 8000, &mut log);
        assert!(!p.state().start_pending);
        let target = |now: i64| 60_000 + (now + OFFSET - start);
        assert!(
            log.iter()
                .any(|(_, c)| matches!(c, PlayerCommand::Seek(s) if *s > 62_000)),
            "late start is caught up by a seek: {log:?}"
        );
        assert!(
            (sim.pos as i64 - target(now)).abs() <= 350,
            "drift {}",
            sim.pos as i64 - target(now)
        );

        log.clear();
        sim.pos -= 600.0;
        run(&mut p, &mut sim, &mut now, 20_000, &mut log);
        let rates: Vec<f64> = log
            .iter()
            .filter_map(|(_, c)| {
                if let PlayerCommand::SetRate(r) = c {
                    Some(*r)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(rates, [1.04, 1.0], "{log:?}");
        assert!((sim.pos as i64 - target(now)).abs() < 150);
        assert!(!log.iter().any(|(_, c)| matches!(c, PlayerCommand::Seek(_))));

        let pause_at = now + OFFSET;
        let position = target(now);
        p.on_text(
            now,
            &room_msg(
                snapshot(6, 1, "paused", position, pause_at, false),
                None,
                Some(json!({"kind": "pause", "by": "p2"})),
            ),
        );
        let events = p.take_events();
        assert_eq!(
            events,
            [Event::Action {
                kind: "pause".into(),
                by: Some("p2".into()),
                by_me: false
            }]
        );
        log.clear();
        run(&mut p, &mut sim, &mut now, 1000, &mut log);
        assert!(sim.paused);
        assert!((sim.pos as i64 - position).abs() <= 500);

        p.on_text(
            now,
            &room_msg(
                snapshot(7, 1, "paused", 1_200_000, now + OFFSET, false),
                None,
                Some(json!({"kind": "seek", "by": "p2"})),
            ),
        );
        run(&mut p, &mut sim, &mut now, 3000, &mut log);
        assert_eq!(sim.pos as i64, 1_200_000);
        assert!(sim.paused);
    }

    #[test]
    fn status_is_spaced_250_ms_with_a_15_s_heartbeat() {
        let mut now = 0;
        let mut p = joined(now, snapshot(1, 1, "paused", 0, 0, false), movie());
        let statuses = |p: &mut Party, now: i64| {
            drain(p, now)
                .sent
                .into_iter()
                .filter(|m| m["type"] == "status")
                .collect::<Vec<_>>()
        };
        let first = statuses(&mut p, now);
        assert_eq!(
            first,
            [
                json!({"type": "status", "epoch": 1, "player": "loading", "match": {"state": "searching"}, "offsetMs": 0, "rttMs": 0})
            ]
        );
        let mut sent_at = Vec::new();
        for step in 1..=1600 {
            now = step * 10;
            match now {
                50 => p.set_match(
                    1,
                    Match {
                        state: MatchState::Mismatched,
                        delta_ms: Some(4200),
                    },
                ),
                100 => p.set_offset(4200).unwrap(),
                260 => p.set_offset(4100).unwrap(),
                _ => {}
            }
            p.tick(now);
            if !statuses(&mut p, now).is_empty() {
                sent_at.push(now);
            }
        }
        assert_eq!(sent_at, [250, 500, 15_500]);
    }

    #[test]
    fn own_media_matches_itself_and_others_media_pauses_the_player() {
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, true), Value::Null);
        assert!(p.state().is_host());
        let media = Media::parse(movie()).unwrap();
        p.set_media(media.clone(), 0, true).unwrap();
        assert_eq!(drain(&mut p, 0).sent.last().unwrap()["type"], "setMedia");
        p.on_text(
            10,
            &room_msg(
                snapshot(2, 1, "waiting", 0, 0, true),
                Some(movie()),
                Some(json!({"kind": "media", "by": "p1"})),
            ),
        );
        assert_eq!(
            p.state().match_,
            Some(Match {
                state: MatchState::Matched,
                delta_ms: Some(0)
            })
        );
        assert_eq!(p.state().media.as_ref(), Some(&media));
        assert!(matches!(
            p.take_events()[..],
            [Event::Action { by_me: true, .. }]
        ));

        p.set_player(
            1,
            PlayerFeed {
                paused: true,
                duration_ms: Some(DURATION),
                ..Default::default()
            },
            20,
        );
        p.tick(20);
        drain(&mut p, 20);
        let other = json!({"kind": "movie", "title": "Dune", "durationMs": 9_000_000});
        p.on_text(
            30,
            &room_msg(snapshot(3, 2, "waiting", 0, 0, true), Some(other), None),
        );
        assert_eq!(p.state().match_.unwrap().state, MatchState::Searching);
        assert_eq!(drain(&mut p, 30).commands, [PlayerCommand::Pause]);
        assert_eq!(p.state().player, PlayerState::Loading);

        p.on_text(
            40,
            &room_msg(
                snapshot(4, 3, "waiting", 0, 0, true),
                Some(json!({"kind": "show"})),
                None,
            ),
        );
        assert_eq!(ended(&mut p), Some(EndReason::Lost));
    }

    #[test]
    fn reconnects_with_backoff_and_resumes() {
        let mut now = 0;
        let mut p = joined(now, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        drain(&mut p, now);
        p.on_drop(now, Some(1006));
        assert_eq!(p.state().connection, Connection::Reconnecting);
        let mut attempts = Vec::new();
        let mut last = now;
        while attempts.len() < 3 {
            now += 10;
            p.tick(now);
            if drain(&mut p, now)
                .other
                .contains(&Output::Connect(URL.into()))
            {
                attempts.push(now - last);
                last = now;
                if attempts.len() < 3 {
                    p.on_connect_failed(now);
                }
            }
        }
        assert!((250..=510).contains(&attempts[0]), "{attempts:?}");
        assert!((500..=1010).contains(&attempts[1]), "{attempts:?}");
        assert!((1000..=2010).contains(&attempts[2]), "{attempts:?}");
        assert!(p.play().is_err());

        p.on_open(URL, now, None);
        let sent = drain(&mut p, now).sent;
        assert_eq!(
            sent,
            [json!({"type": "resume", "code": "K7MQ2X", "peerId": "p1", "token": "a".repeat(43)})]
        );
        let mut room = snapshot(4, 0, "idle", 0, 0, false);
        room["participants"][1]["peerId"] = "p3".into();
        p.on_text(now, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": "a".repeat(43)}, "room": room, "media": null, "serverTime": 0}).to_string());
        assert_eq!(p.state().connection, Connection::Connected);
        assert_eq!(drain(&mut p, now).sent[0]["type"], "status");
        let events = p.take_events();
        assert!(
            matches!(&events[..], [Event::ParticipantJoined(a), Event::ParticipantLeft(b)] if a.peer_id == "p3" && b.peer_id == "p2"),
            "{events:?}"
        );
    }

    #[test]
    fn leave_during_a_resume_answers_a_late_joined_with_leave() {
        let mut now = 0;
        let mut p = joined(now, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        drain(&mut p, now);
        p.on_drop(now, Some(1006));
        while !drain(&mut p, now)
            .other
            .contains(&Output::Connect(URL.into()))
        {
            now += 10;
            p.tick(now);
        }
        p.on_open(URL, now, None);
        assert_eq!(drain(&mut p, now).sent[0]["type"], "resume");
        p.leave();
        assert_eq!(ended(&mut p), Some(EndReason::Left));
        assert!(!drain(&mut p, now).other.contains(&Output::Close(1000)));
        p.on_text(now, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": "a".repeat(43)}, "room": snapshot(2, 0, "idle", 0, 0, false), "media": null, "serverTime": 0}).to_string());
        let d = drain(&mut p, now);
        assert_eq!(d.sent, [json!({"type": "leave"})]);
        assert!(d.other.contains(&Output::Close(1000)));
        assert_eq!(p.state().connection, Connection::Ended);
    }

    #[test]
    fn media_queued_while_reconnecting_survives_a_resume_into_a_new_epoch() {
        let token = "a".repeat(43);
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, true), Value::Null);
        p.set_media(Media::parse(movie()).unwrap(), 0, true)
            .unwrap();
        drain(&mut p, 0);
        p.on_drop(0, None);
        let dune = json!({"kind": "movie", "title": "Dune", "durationMs": 9_000_000});
        p.set_media(Media::parse(dune).unwrap(), 0, true).unwrap();
        p.on_open(URL, 600, None);
        drain(&mut p, 600);
        p.on_text(600, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(2, 1, "waiting", 0, 0, true), "media": movie(), "serverTime": 0}).to_string());
        let sent = drain(&mut p, 600).sent;
        assert!(
            sent.iter()
                .any(|m| m["type"] == "setMedia" && m["media"]["title"] == "Dune"),
            "{sent:?}"
        );
    }

    #[test]
    fn a_drop_before_the_first_pong_keeps_the_synced_clock() {
        let token = "a".repeat(43);
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        drain(&mut p, 0);
        assert!(p.relay_now(0).is_some());
        p.on_drop(0, None);
        p.on_open(URL, 600, None);
        p.take_outputs();
        p.on_text(600, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(2, 0, "idle", 0, 0, false), "media": null, "serverTime": 0}).to_string());
        assert_eq!(p.state().connection, Connection::Connected);
        p.on_drop(700, None);
        assert!(p.relay_now(700).is_some());
    }

    #[test]
    fn media_set_while_reconnecting_or_creating_is_sent_on_join() {
        let token = "a".repeat(43);
        let media = Media::parse(movie()).unwrap();
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, true), Value::Null);
        drain(&mut p, 0);
        p.on_drop(0, None);
        p.set_media(media.clone(), 500, true).unwrap();
        assert!(drain(&mut p, 0).sent.is_empty());
        p.on_open(URL, 600, None);
        drain(&mut p, 600);
        p.on_text(600, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(2, 0, "idle", 0, 0, true), "media": null, "serverTime": 0}).to_string());
        let sent = drain(&mut p, 600).sent;
        assert!(
            sent.iter()
                .any(|m| m["type"] == "setMedia" && m["positionMs"] == 500),
            "{sent:?}"
        );

        let mut p = Party::new("Tester", "Plaivo/0.1.0", 7).unwrap();
        assert_eq!(
            p.set_media(media.clone(), 0, true).unwrap_err().code,
            ErrorCode::NotInRoom
        );
        p.start(Request::Create, 0).unwrap();
        p.set_media(media.clone(), 0, true).unwrap();
        p.on_open(URL, 0, None);
        assert!(
            !drain(&mut p, 0)
                .sent
                .iter()
                .any(|m| m["type"] == "setMedia")
        );
        p.on_text(10, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(1, 0, "idle", 0, 0, true), "media": null, "serverTime": 0}).to_string());
        assert!(
            drain(&mut p, 10)
                .sent
                .iter()
                .any(|m| m["type"] == "setMedia")
        );

        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        p.on_drop(0, None);
        assert_eq!(
            p.set_media(media, 0, true).unwrap_err().code,
            ErrorCode::NotInRoom
        );
    }

    #[test]
    fn media_control_decides_who_sets_media_and_autoplay_false_is_sent() {
        let media = Media::parse(movie()).unwrap();
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        assert!(!p.state().can_set_media());
        assert_eq!(
            p.set_media(media.clone(), 0, false).unwrap_err().code,
            ErrorCode::Forbidden
        );

        let mut room = snapshot(2, 0, "idle", 0, 0, false);
        room["mediaControl"] = json!("everyone");
        p.on_text(10, &room_msg(room, None, None));
        drain(&mut p, 10);
        assert!(p.state().can_set_media() && !p.state().can_control());
        p.set_media(media.clone(), 0, false).unwrap();
        let sent = drain(&mut p, 10).sent;
        let m = sent.last().unwrap();
        assert_eq!(
            (&m["type"], &m["autoplay"]),
            (&json!("setMedia"), &json!(false))
        );

        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, true), Value::Null);
        p.set_media(media, 0, true).unwrap();
        let sent = drain(&mut p, 0).sent;
        assert!(sent.last().unwrap().get("autoplay").is_none(), "{sent:?}");
        assert_eq!(p.set_media_control(Control::Everyone), Ok(()));
        assert_eq!(
            drain(&mut p, 0).sent.last().unwrap(),
            &json!({"type": "setMediaControl", "mode": "everyone"})
        );
    }

    #[test]
    fn resume_ends_after_refusal_window_or_takeover() {
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        p.on_drop(0, None);
        p.tick(600);
        p.on_open(URL, 600, None);
        p.on_text(
            700,
            r#"{"type":"error","code":"resume_failed","message":"","re":"resume"}"#,
        );
        assert!(
            matches!(&p.take_events()[..], [Event::Ended { reason: EndReason::Lost, error: Some(e) }] if *e == ErrorCode::ResumeFailed)
        );

        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        p.on_drop(0, None);
        let mut now = 0;
        while p.state().connection == Connection::Reconnecting {
            now += 100;
            p.tick(now);
            if drain(&mut p, now)
                .other
                .contains(&Output::Connect(URL.into()))
            {
                p.on_connect_failed(now);
            }
        }
        assert_eq!(now, RESUME_WINDOW_MS);
        assert!(
            matches!(&p.take_events()[..], [Event::Ended { reason: EndReason::Lost, error: Some(e) }] if *e == ErrorCode::Unreachable)
        );

        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        p.on_drop(0, Some(4000));
        assert_eq!(ended(&mut p), Some(EndReason::Replaced));
    }

    #[test]
    fn commands_check_membership_role_and_media() {
        let mut p = Party::new("Tester", "Plaivo/0.1.0", 1).unwrap();
        assert_eq!(p.play().unwrap_err().code, ErrorCode::NotInRoom);
        assert_eq!(
            p.start(
                Request::Join {
                    code: "nope".into(),
                    create: false
                },
                0
            )
            .unwrap_err()
            .code,
            ErrorCode::InvalidCode
        );
        assert!(Party::new("Tester", "Plaivo", 1).is_err());

        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        assert_eq!(p.play().unwrap_err().code, ErrorCode::InvalidMessage);
        assert_eq!(p.kick("p2").unwrap_err().code, ErrorCode::Forbidden);
        let mut p = joined(0, snapshot(1, 1, "paused", 0, 0, false), movie());
        assert_eq!(p.pause(0).unwrap_err().code, ErrorCode::Forbidden);
        let mut p = joined(0, snapshot(1, 1, "paused", 0, 0, true), movie());
        assert_eq!(p.kick("p9").unwrap_err().code, ErrorCode::InvalidMessage);
        assert_eq!(
            p.set_rate(2.5, 0).unwrap_err().code,
            ErrorCode::InvalidMessage
        );
        p.set_offset(1000).unwrap();
        drain(&mut p, 0);
        p.seek(5000, 0).unwrap();
        assert_eq!(
            drain(&mut p, 0).sent,
            [json!({"type": "seek", "positionMs": 4000})]
        );
        p.leave();
        assert_eq!(drain(&mut p, 0).sent, [json!({"type": "leave"})]);
        assert_eq!(ended(&mut p), Some(EndReason::Left));
    }

    #[test]
    fn closed_reasons_map_to_end_reasons() {
        for (reason, end) in [
            ("ended", EndReason::Ended),
            ("expired", EndReason::Expired),
            ("kicked", EndReason::Kicked),
            ("maintenance", EndReason::Ended),
        ] {
            let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
            p.on_text(5, &json!({"type": "closed", "reason": reason}).to_string());
            assert_eq!(ended(&mut p), Some(end), "{reason}");
        }
    }

    #[test]
    fn ending_the_room_yourself_counts_as_leaving() {
        let closed = r#"{"type":"closed","reason":"ended"}"#;
        let mut host = joined(0, snapshot(1, 0, "idle", 0, 0, true), Value::Null);
        host.end_room().unwrap();
        host.on_text(5, closed);
        assert_eq!(ended(&mut host), Some(EndReason::Left));

        let mut guest = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        assert!(guest.end_room().is_err());
        guest.on_text(5, closed);
        assert_eq!(ended(&mut guest), Some(EndReason::Ended));
    }

    #[test]
    fn closed_kicked_ends_the_party() {
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, false), Value::Null);
        p.on_text(5, r#"{"type":"closed","reason":"kicked"}"#);
        assert_eq!(p.state().connection, Connection::Ended);
        assert_eq!(ended(&mut p), Some(EndReason::Kicked));
        assert!(drain(&mut p, 5).other.contains(&Output::Close(1000)));
    }

    #[test]
    fn stale_match_and_feed_from_an_earlier_epoch_are_dropped() {
        let mut p = joined(0, snapshot(1, 1, "paused", 0, 0, false), movie());
        let other = json!({"kind": "movie", "title": "Dune", "durationMs": 9_000_000});
        p.on_text(
            10,
            &room_msg(snapshot(2, 2, "paused", 0, 0, false), Some(other), None),
        );
        p.set_match(
            1,
            Match {
                state: MatchState::Matched,
                delta_ms: Some(0),
            },
        );
        p.set_player(
            1,
            PlayerFeed {
                paused: true,
                ..Default::default()
            },
            20,
        );
        assert_eq!(p.state().match_.unwrap().state, MatchState::Searching);
        p.tick(30);
        assert!(drain(&mut p, 30).commands.is_empty());
        assert_eq!(p.state().player, PlayerState::Loading);
        p.set_match(
            2,
            Match {
                state: MatchState::Matched,
                delta_ms: Some(0),
            },
        );
        p.set_player(
            2,
            PlayerFeed {
                paused: true,
                can_set_rate: true,
                ..Default::default()
            },
            40,
        );
        assert!(p.bound);
    }

    #[test]
    fn cancelling_after_the_request_keeps_the_socket_until_the_answer() {
        let mut p = Party::new("Tester", "Plaivo/0.1.0", 1).unwrap();
        p.start(Request::Create, 0).unwrap();
        p.on_open(URL, 100, None);
        drain(&mut p, 100);
        p.leave();
        assert_eq!(p.state().connection, Connection::Idle);
        assert!(
            matches!(&p.take_events()[..], [Event::Failed(e)] if e.code == ErrorCode::Cancelled)
        );
        assert!(drain(&mut p, 100).other.is_empty());
        let token = "a".repeat(43);
        p.on_text(200, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(1, 0, "idle", 0, 0, true), "media": null, "serverTime": 0}).to_string());
        let d = drain(&mut p, 200);
        assert_eq!(d.sent, [json!({"type": "leave"})]);
        assert_eq!(d.other, [Output::Close(1000)]);
        assert_eq!(p.state().connection, Connection::Idle);

        let mut p = Party::new("Tester", "Plaivo/0.1.0", 1).unwrap();
        p.start(Request::Create, 0).unwrap();
        p.on_open(URL, 100, None);
        p.leave();
        drain(&mut p, 100);
        p.tick(100 + CONNECT_TIMEOUT_MS);
        assert_eq!(
            drain(&mut p, 100 + CONNECT_TIMEOUT_MS).other,
            [Output::Close(1000)]
        );
    }

    #[test]
    fn status_echoes_the_hold_revision_and_a_new_one_skips_the_spacing() {
        let mut p = joined(0, snapshot(1, 1, "paused", 0, 0, false), movie());
        assert!(drain(&mut p, 0).sent[0].get("holdRev").is_none());
        let mut room = snapshot(2, 1, "paused", 0, 0, false);
        room["holdRev"] = 4.into();
        p.on_text(100, &room_msg(room.clone(), None, None));
        let sent = drain(&mut p, 100).sent;
        assert_eq!(sent.last().unwrap()["holdRev"], 4, "{sent:?}");
        room["rev"] = 3.into();
        room["holdRev"] = 5.into();
        p.on_text(150, &room_msg(room, None, None));
        assert_eq!(drain(&mut p, 150).sent.last().unwrap()["holdRev"], 5);
    }

    #[test]
    fn a_command_hold_ends_only_on_this_partys_answer_to_it() {
        let mut p = joined(0, snapshot(1, 1, "paused", 0, 0, true), movie());
        p.seek(5000, 0).unwrap();
        let mut room = snapshot(2, 1, "paused", 3000, 0, true);
        p.on_text(
            10,
            &room_msg(
                room.clone(),
                None,
                Some(json!({"kind": "seek", "by": "p2"})),
            ),
        );
        assert!(p.hold.is_some());
        room["rev"] = 3.into();
        p.on_text(
            20,
            &room_msg(
                room.clone(),
                None,
                Some(json!({"kind": "seek", "by": "p1"})),
            ),
        );
        assert!(p.hold.is_some(), "an earlier seek of another position");
        room["rev"] = 4.into();
        room["positionMs"] = 5000.into();
        p.on_text(
            30,
            &room_msg(
                room.clone(),
                None,
                Some(json!({"kind": "seek", "by": "p1"})),
            ),
        );
        assert!(p.hold.is_none());

        p.pause(40).unwrap();
        p.play().unwrap();
        room["rev"] = 5.into();
        room["phase"] = "playing".into();
        p.on_text(
            50,
            &room_msg(room, None, Some(json!({"kind": "play", "by": "p1"}))),
        );
        assert!(p.hold.is_none(), "the play after a no-op pause answers it");
    }

    #[test]
    fn one_set_media_is_in_flight_and_only_its_own_epoch_answers_it() {
        let mut p = joined(0, snapshot(1, 0, "idle", 0, 0, true), Value::Null);
        drain(&mut p, 0);
        let dune = json!({"kind": "movie", "title": "Dune", "durationMs": 9_000_000});
        let alien = json!({"kind": "movie", "title": "Alien", "durationMs": 7_000_000});
        p.set_media(Media::parse(movie()).unwrap(), 0, true)
            .unwrap();
        p.set_media(Media::parse(dune.clone()).unwrap(), 0, true)
            .unwrap();
        p.set_media(Media::parse(alien).unwrap(), 0, true).unwrap();
        let titles = |p: &mut Party, now| {
            drain(p, now)
                .sent
                .into_iter()
                .filter(|m| m["type"] == "setMedia")
                .map(|m| m["media"]["title"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(&mut p, 0), ["Arrival"]);
        p.on_text(
            10,
            &room_msg(
                snapshot(2, 1, "waiting", 0, 0, true),
                Some(dune),
                Some(json!({"kind": "media", "by": "p2"})),
            ),
        );
        assert!(titles(&mut p, 10).is_empty(), "another host's epoch");
        p.on_text(
            20,
            &room_msg(
                snapshot(3, 2, "waiting", 0, 0, true),
                Some(movie()),
                Some(json!({"kind": "media", "by": "p1"})),
            ),
        );
        assert_eq!(p.state().match_.unwrap().state, MatchState::Matched);
        assert_eq!(titles(&mut p, 20), ["Alien"]);
    }

    #[test]
    fn a_resume_into_other_media_at_the_same_epoch_starts_a_new_epoch() {
        let token = "a".repeat(43);
        let mut p = joined(0, snapshot(1, 1, "paused", 0, 0, false), movie());
        p.set_offset(1500).unwrap();
        p.on_drop(0, None);
        p.on_open(URL, 600, None);
        drain(&mut p, 600);
        let dune = json!({"kind": "movie", "title": "Dune", "durationMs": 9_000_000});
        p.on_text(600, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(2, 1, "paused", 0, 0, false), "media": dune, "serverTime": 0}).to_string());
        assert_eq!(p.state().media.as_ref().unwrap().title, "Dune");
        assert_eq!(p.state().offset_ms, 0);
    }

    #[test]
    fn a_join_without_a_clock_sample_in_the_connect_timeout_drops() {
        let mut p = Party::new("Tester", "Plaivo/0.1.0", 1).unwrap();
        p.start(Request::Create, 0).unwrap();
        p.on_open(URL, 0, None);
        p.take_outputs();
        let token = "a".repeat(43);
        p.on_text(100, &json!({"type": "joined", "code": "K7MQ2X", "you": {"peerId": "p1", "token": token}, "room": snapshot(1, 0, "idle", 0, 0, true), "media": null, "serverTime": 0}).to_string());
        p.tick(CONNECT_TIMEOUT_MS - 1);
        assert_eq!(p.state().connection, Connection::Connected);
        p.tick(CONNECT_TIMEOUT_MS);
        assert_eq!(p.state().connection, Connection::Reconnecting);
    }

    #[test]
    fn a_running_room_far_from_the_player_reads_loading_before_the_seek() {
        let start = OFFSET;
        let mut p = joined(0, snapshot(1, 1, "playing", 0, start, false), movie());
        p.set_match(
            1,
            Match {
                state: MatchState::Matched,
                delta_ms: Some(0),
            },
        );
        let feed = |position_ms| PlayerFeed {
            position_ms,
            duration_ms: Some(DURATION),
            can_set_rate: true,
            ..Default::default()
        };
        p.set_player(1, feed(10_000), 100);
        p.hold_for(Held::Pause, 100);
        p.tick(100);
        assert_eq!(p.state().player, PlayerState::Loading);
        p.hold = None;
        p.set_player(1, feed(100), 100);
        p.tick(100);
        drain(&mut p, 100);
        assert_eq!(p.state().player, PlayerState::Ready);
    }

    #[test]
    fn connecting_has_one_overall_deadline() {
        let mut p = Party::new("Tester", "Plaivo/0.1.0", 1).unwrap();
        p.start(Request::Create, 0).unwrap();
        assert_eq!(p.next_deadline(), Some(CONNECT_TIMEOUT_MS));
        p.tick(CONNECT_TIMEOUT_MS);
        assert!(
            matches!(&p.take_events()[..], [Event::Failed(e)] if e.code == ErrorCode::Unreachable)
        );
        assert_eq!(p.next_deadline(), None);
    }
}
