//! `ShiftWorkforceBuilder` pairing a staffing [`ScheduleSpec`] with a named [`ResourcePoolSpec`].

use des_ir::{ResourcePoolSpec, ScheduleRule, ScheduleSpec, TransitionPolicy, Weekday};

/// Builder producing a matching `(ScheduleSpec, ResourcePoolSpec)` pair for shift-based operators.
#[derive(Clone, Debug)]
pub struct ShiftWorkforceBuilder {
    name: String,
    operators: u32,
    shift_start_minute: u16,
    shift_end_minute: u16,
    break_window: Option<(u16, u16)>,
    days: Vec<Weekday>,
    blackout_dates: Vec<String>,
    transition_policy: TransitionPolicy,
}

impl ShiftWorkforceBuilder {
    /// Creates a weekday 09:00-17:00 shift with a 12:00-13:00 break for `operators` units.
    pub fn new(name: impl Into<String>, operators: u32) -> Self {
        Self {
            name: name.into(),
            operators,
            shift_start_minute: 9 * 60,
            shift_end_minute: 17 * 60,
            break_window: Some((12 * 60, 13 * 60)),
            days: vec![
                Weekday::Mon,
                Weekday::Tue,
                Weekday::Wed,
                Weekday::Thu,
                Weekday::Fri,
            ],
            blackout_dates: Vec::new(),
            transition_policy: TransitionPolicy::Drain,
        }
    }

    /// Sets the shift start and end minutes from midnight.
    pub fn shift_minutes(mut self, start_minute: u16, end_minute: u16) -> Self {
        self.shift_start_minute = start_minute;
        self.shift_end_minute = end_minute;
        self
    }

    /// Sets an optional daily break window (`None` for no break).
    pub fn break_minutes(mut self, window: Option<(u16, u16)>) -> Self {
        self.break_window = window;
        self
    }

    /// Sets the active weekdays for this workforce shift.
    pub fn days(mut self, days: Vec<Weekday>) -> Self {
        self.days = days;
        self
    }

    /// Adds ISO `YYYY-MM-DD` vacation/holiday blackout dates.
    pub fn blackout_dates(mut self, dates: Vec<String>) -> Self {
        self.blackout_dates = dates;
        self
    }

    /// Sets the capacity shrink transition policy.
    pub fn transition_policy(mut self, policy: TransitionPolicy) -> Self {
        self.transition_policy = policy;
        self
    }

    /// Builds the `(ScheduleSpec, ResourcePoolSpec)` pair.
    pub fn build(self) -> (ScheduleSpec, ResourcePoolSpec) {
        let sched_id = format!("{}_schedule", self.name);
        let mut rules = vec![ScheduleRule::WeeklyShift {
            days: self.days.clone(),
            start_minute: self.shift_start_minute,
            end_minute: self.shift_end_minute,
            capacity: Some(self.operators),
        }];
        if let Some((b_start, b_end)) = self.break_window {
            rules.push(ScheduleRule::WeeklyBreak {
                days: self.days,
                start_minute: b_start,
                end_minute: b_end,
            });
        }
        for dt in self.blackout_dates {
            rules.push(ScheduleRule::BlackoutDate { date: dt });
        }

        let schedule = ScheduleSpec {
            id: sched_id.clone(),
            default_available: false,
            rules,
        };
        let pool = ResourcePoolSpec {
            name: self.name,
            capacity: self.operators,
            schedule: Some(sched_id),
            failures: Vec::new(),
            transition_policy: self.transition_policy,
        };
        (schedule, pool)
    }
}
