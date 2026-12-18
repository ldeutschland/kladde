use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const PAUSE_SECONDS: [u64; 5] = [1, 2, 4, 8, 15];

struct Gate {
    until: Option<Instant>,
    step: usize,
}

static GATE: Mutex<Gate> = Mutex::new(Gate {
    until: None,
    step: 0,
});

pub(super) fn pause_at(step: usize) -> Duration {
    let last = PAUSE_SECONDS.len() - 1;

    Duration::from_secs(PAUSE_SECONDS[step.min(last)])
}

fn remaining(now: Instant) -> Option<Duration> {
    let gate = GATE.lock().ok()?;

    gate.until?
        .checked_duration_since(now)
        .filter(|left| !left.is_zero())
}

pub async fn pass() {
    while let Some(left) = remaining(Instant::now()) {
        tokio::time::sleep(left).await;
    }
}

fn note_busy(now: Instant) {
    let Ok(mut gate) = GATE.lock() else {
        return;
    };

    if gate.until.is_some_and(|until| until > now) {
        return;
    }

    gate.until = Some(now + pause_at(gate.step));
    gate.step += 1;
}

fn note_served(now: Instant) {
    let Ok(mut gate) = GATE.lock() else {
        return;
    };

    if gate.until.is_none_or(|until| until <= now) {
        gate.until = None;
        gate.step = 0;
    }
}

pub fn note(status: reqwest::StatusCode) {
    let now = Instant::now();

    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return note_busy(now);
    }

    if status.is_success() {
        note_served(now);
    }
}
