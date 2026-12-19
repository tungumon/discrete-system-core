//! Analytical event-driven schedule controller with zero polling.

use chrono::{Datelike, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use des_ir::{ScheduleRule, ScheduleSpec, Tick, Weekday};

use crate::clock::SimClock;

/// Effective availability and optional capacity override produced by a [`ScheduleController`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ScheduleState {
    /// Whether the scheduled block or resource pool is available at the evaluated tick.
    pub available: bool,
    /// Optional shift-driven capacity override when available.
    pub capacity_override: Option<u32>,
}

/// Event-driven schedule evaluator computing exact next transition ticks analytically.
#[derive(Clone, Debug)]
pub struct ScheduleController {
    spec: ScheduleSpec,
    blackout_dates: Vec<NaiveDate>,
}

impl ScheduleController {
    /// Creates a new controller from a validated [`ScheduleSpec`].
    pub fn new(spec: ScheduleSpec) -> Self {
        let blackout_dates = spec
            .rules
            .iter()
            .filter_map(|r| match r {
                ScheduleRule::BlackoutDate { date } => NaiveDate::parse_from_str(date, "%Y-%m-%d").ok(),
                _ => None,
            })
            .collect();
        Self {
            spec,
            blackout_dates,
        }
    }

    /// Returns the schedule identifier.
    pub fn id(&self) -> &str {
        &self.spec.id
    }

    /// Evaluates the exact `(available, capacity_override)` state at `tick`.
    ///
    /// Rule precedence: `BlackoutDate/BlackoutRange > WeeklyBreak > WeeklyShift > PeriodicInterval > default_available`.
    pub fn state_at(&self, tick: Tick, clock: &SimClock) -> ScheduleState {
        let dt = clock.tick_to_datetime(tick);

        // 1. Check BlackoutRange (tick-based).
        for rule in &self.spec.rules {
            if let ScheduleRule::BlackoutRange { start_tick, end_tick } = rule {
                if tick.0 >= *start_tick && tick.0 < *end_tick {
                    return ScheduleState {
                        available: false,
                        capacity_override: None,
                    };
                }
            }
        }

        // 2. Check BlackoutDate & WeeklyBreak & WeeklyShift if calendar anchored.
        if let Some(dt) = dt {
            let date = dt.date_naive();
            if self.blackout_dates.contains(&date) {
                return ScheduleState {
                    available: false,
                    capacity_override: None,
                };
            }

            let wd = chrono_to_weekday(date.weekday());
            let minute = (dt.hour() * 60 + dt.minute()) as u16;

            for rule in &self.spec.rules {
                if let ScheduleRule::WeeklyBreak {
                    days,
                    start_minute,
                    end_minute,
                } = rule
                {
                    if days.contains(&wd) && minute_in_range(minute, *start_minute, *end_minute) {
                        return ScheduleState {
                            available: false,
                            capacity_override: None,
                        };
                    }
                }
            }

            let mut has_shift_rules = false;
            for rule in &self.spec.rules {
                if let ScheduleRule::WeeklyShift {
                    days,
                    start_minute,
                    end_minute,
                    capacity,
                } = rule
                {
                    has_shift_rules = true;
                    if days.contains(&wd) && minute_in_range(minute, *start_minute, *end_minute) {
                        return ScheduleState {
                            available: true,
                            capacity_override: *capacity,
                        };
                    }
                }
            }
            if has_shift_rules {
                return ScheduleState {
                    available: false,
                    capacity_override: None,
                };
            }
        }

        // 3. Check PeriodicInterval (tick-relative, works without CalendarAnchor).
        for rule in &self.spec.rules {
            if let ScheduleRule::PeriodicInterval {
                active_ticks,
                off_ticks,
                offset_ticks,
            } = rule
            {
                let period = active_ticks.saturating_add(*off_ticks);
                if period > 0 {
                    let pos = tick.0.wrapping_add(*offset_ticks) % period;
                    return ScheduleState {
                        available: pos < *active_ticks,
                        capacity_override: None,
                    };
                }
            }
        }

        ScheduleState {
            available: self.spec.default_available,
            capacity_override: None,
        }
    }

    /// Analytically computes the earliest tick `t > now` where [`ScheduleState`] changes.
    ///
    /// Scans discrete rule boundary events only (never tick-by-tick polling).
    pub fn next_transition_after(&self, now: Tick, clock: &SimClock) -> Option<Tick> {
        let current = self.state_at(now, clock);
        let mut best: Option<Tick> = None;

        // Tick-based candidates: BlackoutRange & PeriodicInterval.
        for rule in &self.spec.rules {
            match rule {
                ScheduleRule::BlackoutRange { start_tick, end_tick } => {
                    for &t in &[*start_tick, *end_tick] {
                        if t > now.0 && self.state_at(Tick(t), clock) != current {
                            best = Some(best.map_or(Tick(t), |b| b.min(Tick(t))));
                        }
                    }
                }
                ScheduleRule::PeriodicInterval {
                    active_ticks,
                    off_ticks,
                    offset_ticks,
                } => {
                    let period = active_ticks.saturating_add(*off_ticks);
                    if period > 0 {
                        let shifted = now.0.wrapping_add(*offset_ticks);
                        let pos = shifted % period;
                        let delta = if pos < *active_ticks {
                            active_ticks - pos
                        } else {
                            period - pos
                        };
                        let cand = Tick(now.0.saturating_add(delta));
                        if cand > now && self.state_at(cand, clock) != current {
                            best = Some(best.map_or(cand, |b| b.min(cand)));
                        }
                    }
                }
                _ => {}
            }
        }

        // Calendar boundary candidates across up to 366 days forward.
        if let Some(dt) = clock.tick_to_datetime(now) {
            let start_date = dt.date_naive();
            let minute_boundaries = self.collect_minute_boundaries();
            for day_offset in 0..=366_i64 {
                let Some(date) = start_date.checked_add_signed(chrono::Duration::days(day_offset)) else {
                    break;
                };
                if let Some(b) = best {
                    let midnight_utc = Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0)?);
                    if let Ok(mid_tick) = clock.wall_clock_to_tick(&midnight_utc.to_rfc3339()) {
                        if mid_tick >= b {
                            break;
                        }
                    }
                }
                for &min in &minute_boundaries {
                    let (target_date, target_min) = if min == 1440 {
                        (date.succ_opt().unwrap_or(date), 0)
                    } else {
                        (date, min)
                    };
                    let h = (target_min / 60) as u32;
                    let m = (target_min % 60) as u32;
                    let Some(time) = NaiveTime::from_hms_opt(h, m, 0) else {
                        continue;
                    };
                    let cand_dt = Utc.from_utc_datetime(&target_date.and_time(time));
                    let Ok(cand_tick) = clock.wall_clock_to_tick(&cand_dt.to_rfc3339()) else {
                        continue;
                    };
                    if cand_tick <= now {
                        continue;
                    }
                    if self.state_at(cand_tick, clock) != current {
                        best = Some(best.map_or(cand_tick, |b| b.min(cand_tick)));
                        return best;
                    }
                }
            }
        }

        best
    }

    fn collect_minute_boundaries(&self) -> Vec<u16> {
        let mut mins = vec![0, 1440];
        for rule in &self.spec.rules {
            match rule {
                ScheduleRule::WeeklyShift {
                    start_minute,
                    end_minute,
                    ..
                }
                | ScheduleRule::WeeklyBreak {
                    start_minute,
                    end_minute,
                    ..
                } => {
                    mins.push(*start_minute);
                    mins.push(*end_minute);
                }
                _ => {}
            }
        }
        mins.sort_unstable();
        mins.dedup();
        mins
    }
}

fn minute_in_range(minute: u16, start: u16, end: u16) -> bool {
    if start < end {
        minute >= start && minute < end
    } else {
        // Overnight shift wrapping midnight.
        minute >= start || minute < end
    }
}

fn chrono_to_weekday(wd: chrono::Weekday) -> Weekday {
    match wd {
        chrono::Weekday::Mon => Weekday::Mon,
        chrono::Weekday::Tue => Weekday::Tue,
        chrono::Weekday::Wed => Weekday::Wed,
        chrono::Weekday::Thu => Weekday::Thu,
        chrono::Weekday::Fri => Weekday::Fri,
        chrono::Weekday::Sat => Weekday::Sat,
        chrono::Weekday::Sun => Weekday::Sun,
    }
}
