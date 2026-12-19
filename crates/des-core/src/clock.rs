//! Integer-tick simulation clock with optional UTC calendar anchor.

use chrono::{DateTime, Duration, Utc};
use des_ir::{CalendarAnchor, Tick, TickUnit};
use thiserror::Error;

/// Error returned when parsing or converting wall-clock timestamps against a [`CalendarAnchor`].
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum ClockError {
    /// Anchor or query timestamp is not valid RFC 3339.
    #[error("invalid RFC 3339 timestamp: {0}")]
    InvalidTimestamp(String),
    /// No calendar anchor is configured on the clock.
    #[error("cannot convert wall-clock timestamp without a CalendarAnchor")]
    MissingAnchor,
    /// Query timestamp precedes tick `0`.
    #[error("timestamp {0} precedes calendar anchor start")]
    BeforeStart(String),
}

/// Monotonically non-decreasing integer tick clock owned privately by the kernel.
#[derive(Clone, Debug)]
pub struct SimClock {
    now: Tick,
    anchor: Option<(DateTime<Utc>, TickUnit)>,
}

impl SimClock {
    /// Creates a new simulation clock starting at `Tick(0)`.
    pub fn new(anchor: Option<&CalendarAnchor>) -> Result<Self, ClockError> {
        let parsed = match anchor {
            Some(a) => {
                let dt = DateTime::parse_from_rfc3339(&a.start_utc)
                    .map_err(|_| ClockError::InvalidTimestamp(a.start_utc.clone()))?
                    .with_timezone(&Utc);
                Some((dt, a.tick_unit))
            }
            None => None,
        };
        Ok(Self {
            now: Tick(0),
            anchor: parsed,
        })
    }

    /// Returns the current simulation tick.
    pub fn now(&self) -> Tick {
        self.now
    }

    /// Advances the clock directly to `target` tick (asserting monotonicity).
    pub fn advance_to(&mut self, target: Tick) {
        assert!(
            target >= self.now,
            "simulation clock cannot move backwards ({:?} -> {:?})",
            self.now,
            target
        );
        self.now = target;
    }

    /// Returns the configured UTC anchor and tick unit, if any.
    pub fn anchor(&self) -> Option<(DateTime<Utc>, TickUnit)> {
        self.anchor
    }

    /// Converts an RFC 3339 UTC timestamp into an exact integer [`Tick`].
    pub fn wall_clock_to_tick(&self, rfc3339: &str) -> Result<Tick, ClockError> {
        let (start, unit) = self.anchor.ok_or(ClockError::MissingAnchor)?;
        let dt = DateTime::parse_from_rfc3339(rfc3339)
            .map_err(|_| ClockError::InvalidTimestamp(rfc3339.to_string()))?
            .with_timezone(&Utc);
        let delta = dt - start;
        let micros = delta
            .num_microseconds()
            .ok_or_else(|| ClockError::InvalidTimestamp("timestamp offset overflow".to_string()))?;
        if micros < 0 {
            return Err(ClockError::BeforeStart(rfc3339.to_string()));
        }
        let unit_micros = unit.micros_per_tick() as i64;
        Ok(Tick((micros / unit_micros) as u64))
    }

    /// Converts an integer [`Tick`] back to a UTC `DateTime<Utc>`, if anchored.
    pub fn tick_to_datetime(&self, tick: Tick) -> Option<DateTime<Utc>> {
        let (start, unit) = self.anchor?;
        let micros = (tick.0 as i128).saturating_mul(unit.micros_per_tick() as i128);
        let clamped = micros.min(i64::MAX as i128) as i64;
        Some(start + Duration::microseconds(clamped))
    }

    /// Converts an integer [`Tick`] to an RFC 3339 UTC string, if anchored.
    pub fn tick_to_wall_clock(&self, tick: Tick) -> Option<String> {
        self.tick_to_datetime(tick).map(|dt| dt.to_rfc3339())
    }
}
