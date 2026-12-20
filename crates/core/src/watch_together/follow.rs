use super::protocol::{Phase, Room};

pub const TICK_MS: i64 = 500;
const SEEK_COOLDOWN_MS: i64 = 2000;
const SEEK_MARGIN_MS: i64 = 250;
const SEEK_MARGIN_MAX_MS: i64 = 5000;
const CATCH_UP_RETRIES: i64 = 3;
const CATCH_UP_BACKOFF_MS: i64 = 5000;
const CATCH_UP_BACKOFF_MAX_MS: i64 = 30_000;
const CATCH_UP_WAIT_MAX_MS: i64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerCommand {
    Pause,
    SetRate(f64),
    Seek(i64),
    Play,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerFeed {
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub paused: bool,
    pub buffering: bool,
    pub loading: bool,
    pub can_set_rate: bool,
    pub seek_accuracy_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub actions: Vec<PlayerCommand>,
    pub nudging: bool,
    pub play_in_ms: Option<i64>,
    pub catching_up: bool,
    pub catch_ups: i64,
}

pub struct StepIn<'a> {
    pub room: &'a Room,
    pub duration_ms: i64,
    pub relay_now: i64,
    pub offset_ms: i64,
    pub player: &'a PlayerFeed,
    pub applied_rate: Option<f64>,
    pub nudging: bool,
    pub since_seek_ms: Option<i64>,
    pub seek_took_ms: Option<i64>,
    pub play_took_ms: Option<i64>,
    pub catching_up: bool,
    pub catch_ups: i64,
}

pub fn round_rate(rate: f64) -> f64 {
    (rate * 1e6).round() / 1e6
}

pub fn hold_at(
    room: &Room,
    relay_now: i64,
    offset_ms: i64,
    player_duration: Option<i64>,
) -> Option<(i64, Option<i64>)> {
    let anchor = room.position_ms + offset_ms;
    let play_in = match room.phase {
        Phase::Idle => return None,
        Phase::Paused | Phase::Waiting => None,
        Phase::Playing => {
            let lead = if anchor < 0 {
                -anchor as f64 / room.rate
            } else {
                0.0
            };
            let start_at = room.at_ms as f64 + lead;
            if (relay_now as f64) >= start_at {
                return None;
            }
            Some((start_at - relay_now as f64).ceil() as i64)
        }
    };
    Some((clamp(anchor, end_of(player_duration)), play_in))
}

pub fn far(room: &Room, duration_ms: i64, relay_now: i64, offset_ms: i64, p: &PlayerFeed) -> bool {
    let target = target(room, duration_ms, relay_now, offset_ms);
    !at_end(target, p) && (p.position_ms - target).abs() > seek_threshold(p)
}

fn target(room: &Room, duration_ms: i64, relay_now: i64, offset_ms: i64) -> i64 {
    (room.position_at(relay_now, duration_ms) + offset_ms).max(0)
}

fn at_end(target: i64, p: &PlayerFeed) -> bool {
    end_of(p.duration_ms).is_some_and(|e| target >= e && p.position_ms >= e)
}

fn seek_threshold(p: &PlayerFeed) -> i64 {
    p.seek_accuracy_ms
        .max(if p.can_set_rate { 2000 } else { 1000 })
}

fn end_of(duration: Option<i64>) -> Option<i64> {
    duration.filter(|d| *d > 0).map(|d| (d - 1000).max(0))
}

fn clamp(x: i64, end: Option<i64>) -> i64 {
    end.map_or(x.max(0), |e| x.max(0).min(e))
}

pub fn step(s: &StepIn) -> Step {
    let (room, p) = (s.room, s.player);
    let mut out = Step::default();
    if room.phase == Phase::Idle {
        return out;
    }
    let accuracy = p.seek_accuracy_ms.max(0);
    let took = s.seek_took_ms.unwrap_or(0);
    let play = s.play_took_ms.unwrap_or(0);
    let lead = took + play + ((took + play) / 4).clamp(SEEK_MARGIN_MS, SEEK_MARGIN_MAX_MS);
    let cooldown = if s.catch_ups < CATCH_UP_RETRIES {
        SEEK_COOLDOWN_MS
    } else {
        let doublings = (s.catch_ups - CATCH_UP_RETRIES).min(3);
        took + (CATCH_UP_BACKOFF_MS << doublings).min(CATCH_UP_BACKOFF_MAX_MS)
    };
    let cooled = s.since_seek_ms.is_none_or(|t| t >= cooldown);
    let end = end_of(p.duration_ms);
    let set_rate = |actions: &mut Vec<PlayerCommand>, want: f64| {
        if p.can_set_rate && s.applied_rate.is_none_or(|a| (a - want).abs() > 0.001) {
            actions.push(PlayerCommand::SetRate(round_rate(want)));
        }
    };

    if let Some((hold, play_in)) = hold_at(room, s.relay_now, s.offset_ms, p.duration_ms) {
        if !p.paused {
            out.actions.push(PlayerCommand::Pause);
        }
        set_rate(&mut out.actions, room.rate);
        if (p.position_ms - hold).abs() > accuracy.max(500) && cooled {
            out.actions.push(PlayerCommand::Seek(hold));
        }
        out.play_in_ms = play_in;
        return out;
    }

    let target = target(room, s.duration_ms, s.relay_now, s.offset_ms);
    let mut nudging = s.nudging && p.can_set_rate;
    if at_end(target, p) {
        set_rate(&mut out.actions, room.rate);
        if p.paused && p.duration_ms.is_some_and(|d| p.position_ms < d) {
            out.actions.push(PlayerCommand::Play);
        }
        return out;
    }
    let drift = p.position_ms - target;
    out.catch_ups = s.catch_ups;
    if s.catching_up && p.paused && drift > 0 && p.position_ms <= s.duration_ms + s.offset_ms {
        let wait = (drift as f64 / room.rate).ceil() as i64 - play;
        if wait <= CATCH_UP_WAIT_MAX_MS {
            set_rate(&mut out.actions, room.rate);
            if wait > 0 {
                out.play_in_ms = Some(wait);
                out.catching_up = true;
            } else {
                out.actions.push(PlayerCommand::Play);
            }
            return out;
        }
    }
    if p.buffering {
        out.nudging = nudging;
        return out;
    }
    let far = drift.abs() > seek_threshold(p);
    if far {
        nudging = false;
    } else if nudging {
        nudging = drift.abs() >= 150;
    } else if p.can_set_rate && drift.abs() > 350 {
        nudging = true;
    }
    if far && cooled {
        let landing = clamp(
            room.position_at(s.relay_now + lead, s.duration_ms) + s.offset_ms,
            end,
        );
        let landing_at_end = end == Some(landing);
        if !p.paused && !landing_at_end {
            out.actions.push(PlayerCommand::Pause);
        }
        set_rate(&mut out.actions, room.rate);
        out.actions.push(PlayerCommand::Seek(landing));
        if p.paused && landing_at_end {
            out.actions.push(PlayerCommand::Play);
        }
        out.catching_up = !landing_at_end;
        out.catch_ups += 1;
        return out;
    }
    if !far && !p.paused {
        out.catch_ups = 0;
    }
    let want = if nudging {
        room.rate * if drift > 0 { 0.96 } else { 1.04 }
    } else {
        room.rate
    };
    set_rate(&mut out.actions, want);
    if p.paused {
        out.actions.push(PlayerCommand::Play);
    }
    out.nudging = nudging;
    out
}

pub fn backoff_ms(attempt: u32, u: f64) -> i64 {
    let base = (500i64 << attempt.saturating_sub(1).min(5)).min(8000);
    (base as f64 * (0.5 + 0.5 * u)).floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch_together::protocol::tests::{test_room, vectors};
    use serde_json::{Value, json};

    #[test]
    fn reconcile_vectors() {
        let cases = vectors("reconcile");
        assert!(cases.len() > 120);
        for case in cases {
            let i = &case["input"];
            let pl = &i["player"];
            let player = PlayerFeed {
                position_ms: pl["positionMs"].as_i64().unwrap(),
                duration_ms: pl["durationMs"].as_i64(),
                paused: pl["paused"].as_bool().unwrap(),
                buffering: pl["buffering"].as_bool().unwrap(),
                loading: false,
                can_set_rate: pl["canSetRate"].as_bool().unwrap(),
                seek_accuracy_ms: pl["seekAccuracyMs"].as_i64().unwrap_or(0),
            };
            let room = test_room(&i["room"]);
            let got = step(&StepIn {
                room: &room,
                duration_ms: i["durationMs"].as_i64().unwrap(),
                relay_now: i["serverNowMs"].as_i64().unwrap(),
                offset_ms: i["offsetMs"].as_i64().unwrap(),
                player: &player,
                applied_rate: pl["rate"].as_f64(),
                nudging: i["nudging"].as_bool().unwrap(),
                since_seek_ms: i["sinceSeekMs"].as_i64(),
                seek_took_ms: i["seekTookMs"].as_i64(),
                play_took_ms: i["playTookMs"].as_i64(),
                catching_up: i["catchingUp"].as_bool().unwrap(),
                catch_ups: i["catchUps"].as_i64().unwrap(),
            });
            let actions: Vec<Value> = got
                .actions
                .iter()
                .map(|a| match a {
                    PlayerCommand::Pause => json!({"do": "pause"}),
                    PlayerCommand::Play => json!({"do": "play"}),
                    PlayerCommand::Seek(p) => json!({"do": "seek", "positionMs": p}),
                    PlayerCommand::SetRate(r) => json!({"do": "setRate", "rate": r}),
                })
                .collect();
            let mut expect = case["expect"].clone();
            for a in expect["actions"].as_array_mut().unwrap() {
                if let Some(r) = a.get("rate").and_then(Value::as_f64) {
                    a["rate"] = json!(round_rate(r));
                }
            }
            assert_eq!(
                json!({"actions": actions, "nudging": got.nudging, "playInMs": got.play_in_ms, "catchingUp": got.catching_up, "catchUps": got.catch_ups}),
                expect,
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn backoff_doubles_to_eight_seconds_with_jitter() {
        let full: Vec<i64> = (1..=7).map(|n| backoff_ms(n, 1.0 - f64::EPSILON)).collect();
        assert_eq!(full, [499, 999, 1999, 3999, 7999, 7999, 7999]);
        assert_eq!(backoff_ms(1, 0.0), 250);
        assert_eq!(backoff_ms(40, 0.0), 4000);
    }
}
