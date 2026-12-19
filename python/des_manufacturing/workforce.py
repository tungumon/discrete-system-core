"""ShiftWorkforce helper pairing a staffing Schedule with a named ResourcePool configuration."""

from __future__ import annotations

from des_framework import WEEKDAYS_WORK, Schedule, TransitionPolicy
from des_framework.sealed import SealedMeta


class ShiftWorkforce(metaclass=SealedMeta):
    """Defines a recurring shift/break/vacation schedule and matching pool capacity."""

    def __init__(
        self,
        name: str,
        *,
        operators: int,
        shift_start_minute: int = 9 * 60,
        shift_end_minute: int = 17 * 60,
        break_start_minute: int | None = 12 * 60,
        break_end_minute: int | None = 13 * 60,
        days: list[str] | None = None,
        blackout_dates: list[str] | None = None,
        transition_policy: str = TransitionPolicy.DRAIN,
    ) -> None:
        self.name = name
        self.operators = int(operators)
        self.transition_policy = transition_policy
        work_days = list(days if days is not None else WEEKDAYS_WORK)
        sched = Schedule(f"{name}_schedule", default_available=False)
        sched.weekly_shift(shift_start_minute, shift_end_minute, days=work_days, capacity=self.operators)
        if break_start_minute is not None and break_end_minute is not None:
            sched.weekly_break(break_start_minute, break_end_minute, days=work_days)
        for dt in blackout_dates or []:
            sched.blackout_date(dt)
        self.schedule = sched

    def register(self, model) -> ShiftWorkforce:
        """Register both the workforce schedule and its backing resource pool on ``model``."""
        model.schedule(self.schedule)
        model.pool(
            self.name,
            capacity=self.operators,
            schedule=self.schedule.id,
            transition_policy=self.transition_policy,
        )
        return self
