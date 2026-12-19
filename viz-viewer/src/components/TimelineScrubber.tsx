import React, { useEffect, useState } from "react";
import type { CalendarAnchor } from "../types/vizBundle";

interface TimelineScrubberProps {
  endTick: number;
  currentTick: number;
  onSeek: (tick: number) => void;
  calendarAnchor?: CalendarAnchor | null;
}

const MS_PER_UNIT: Record<string, number> = {
  microsecond: 0.001,
  millisecond: 1,
  second: 1000,
  minute: 60_000,
  hour: 3_600_000,
};

function formatWallClock(tick: number, anchor?: CalendarAnchor | null): string | null {
  if (!anchor) return null;
  const start = Date.parse(anchor.start_utc);
  if (Number.isNaN(start)) return null;
  const dtMs = tick * (MS_PER_UNIT[anchor.tick_unit] ?? 1000);
  return new Date(start + dtMs).toISOString().replace(".000Z", "Z");
}

export const TimelineScrubber: React.FC<TimelineScrubberProps> = ({
  endTick,
  currentTick,
  onSeek,
  calendarAnchor,
}) => {
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [jumpText, setJumpText] = useState(String(currentTick));

  useEffect(() => {
    setJumpText(String(Math.round(currentTick)));
  }, [currentTick]);

  useEffect(() => {
    if (!playing) return;
    let raf = 0;
    let last = performance.now();
    const tickRate = Math.max(1, endTick / 30);

    const step = (now: number) => {
      const dtSec = (now - last) / 1000;
      last = now;
      const next = currentTick + dtSec * tickRate * speed;
      if (next >= endTick) {
        onSeek(endTick);
        setPlaying(false);
        return;
      }
      onSeek(Math.round(next));
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [playing, speed, currentTick, endTick, onSeek]);

  const wall = formatWallClock(currentTick, calendarAnchor);

  const handleJump = (e: React.FormEvent) => {
    e.preventDefault();
    const parsed = Number(jumpText);
    if (!Number.isNaN(parsed)) {
      onSeek(Math.max(0, Math.min(endTick, Math.round(parsed))));
    }
  };

  return (
    <footer className="scrubber-bar">
      <button type="button" className="btn-primary" onClick={() => setPlaying((p) => !p)}>
        {playing ? "Pause" : "Play"}
      </button>
      <select
        aria-label="Playback speed"
        value={speed}
        onChange={(e) => setSpeed(Number(e.target.value))}
      >
        {[0.5, 1, 2, 5, 10].map((s) => (
          <option key={s} value={s}>
            {s}×
          </option>
        ))}
      </select>
      <input
        aria-label="Timeline scrubber"
        type="range"
        min={0}
        max={Math.max(1, endTick)}
        value={currentTick}
        onChange={(e) => onSeek(Number(e.target.value))}
        className="scrubber-range"
      />
      <form onSubmit={handleJump} className="jump-form">
        <input
          aria-label="Jump to tick"
          type="number"
          min={0}
          max={endTick}
          value={jumpText}
          onChange={(e) => setJumpText(e.target.value)}
        />
        <button type="submit">Go</button>
      </form>
      <div className="tick-readout">
        <span>
          t = {currentTick} / {endTick}
        </span>
        {wall && <span className="wall-clock">{wall}</span>}
      </div>
    </footer>
  );
};
