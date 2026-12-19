import React from "react";
import type { VizBundle } from "../types/vizBundle";
import { conformanceBadge, findingsFor } from "../types/conformance";
import type { VerificationReport } from "../types/verificationReport";
import { computeModuleRollup, type ReplayState } from "../engine/replayEngine";

interface KpiPanelProps {
  bundle: VizBundle;
  state: ReplayState;
  selectedId: string | null;
  selectedKind: "block" | "composite" | "pool" | null;
  verificationReport?: VerificationReport | null;
  onSelectPool: (key: string) => void;
}

function pct(v: number): string {
  return `${(v * 100).toFixed(1)}%`;
}

const Sparkline: React.FC<{
  title: string;
  values: { tick: number; value: number }[];
  endTick: number;
  currentTick: number;
  color: string;
  formatValue: (v: number) => string;
}> = ({ title, values, endTick, currentTick, color, formatValue }) => {
  const maxVal = Math.max(0.0001, ...values.map((p) => p.value));
  const w = 260;
  const h = 58;
  const pts = values
    .map((p) => {
      const x = endTick > 0 ? (p.tick / endTick) * w : 0;
      const y = h - 4 - (p.value / maxVal) * (h - 10);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
  const cursorX = endTick > 0 ? (currentTick / endTick) * w : 0;
  const latest =
    [...values].reverse().find((p) => p.tick <= currentTick)?.value ?? values[0]?.value ?? 0;

  return (
    <div className="spark-card">
      <div className="spark-head">
        <span>{title}</span>
        <strong>{formatValue(latest)}</strong>
      </div>
      <svg width="100%" viewBox={`0 0 ${w} ${h}`} className="spark-svg">
        {pts && <polyline fill="none" stroke={color} strokeWidth={2} points={pts} />}
        <line x1={cursorX} y1={0} x2={cursorX} y2={h} stroke="#f8fafc" strokeDasharray="3 3" />
      </svg>
    </div>
  );
};

export const KpiPanel: React.FC<KpiPanelProps> = ({
  bundle,
  state,
  selectedId,
  selectedKind,
  verificationReport = null,
  onSelectPool,
}) => {
  const series = bundle.kpi_series;
  const selectedBlock = selectedKind === "block" && selectedId ? state.blocks[selectedId] : null;
  const selectedModule =
    selectedKind === "composite" && selectedId
      ? computeModuleRollup(state, bundle, selectedId)
      : null;
  const selectedPool = selectedKind === "pool" && selectedId ? state.pools[selectedId] : null;
  const selectedMeta = selectedKind === "composite"
    ? bundle.module_tree.find((module) => module.path === selectedId)
    : bundle.topology.blocks.find((block) => block.path === selectedId);
  const binding = selectedMeta?.reality_binding ?? (selectedMeta?.code_ref
    ? { kind: "code" as const, ...selectedMeta.code_ref } : null);
  const conformance = bundle.conformance;
  const findings = selectedId ? findingsFor(conformance, selectedId) : [];
  const evidence = conformance?.agent_audits?.filter((audit) => audit.target === selectedId) ?? [];

  return (
    <aside className="kpi-panel">
      {conformance && (
        <section className="verify-section" aria-label="Reality conformance">
          <div className="verify-header">
            <h3>Reality Conformance</h3>
            <span className="verify-pill">{conformance.overall_status.replaceAll("_", " ")}</span>
          </div>
          <dl className="kpi-grid inspector-box">
            <dt>Code coverage</dt><dd>{pct(conformance.code_coverage_ratio)}</dd>
            <dt>Static / Agent / Human verified</dt>
            <dd>{conformance.summary.static_verified} / {conformance.summary.agent_verified} / {conformance.summary.human_verified}</dd>
            <dt>Needs human review</dt><dd>{conformance.summary.needs_human_review}</dd>
            <dt>Drifted / unanchored</dt><dd>{conformance.summary.drifted} / {conformance.summary.unanchored}</dd>
          </dl>
        </section>
      )}
      {verificationReport && (
        <section data-testid="verification-scorecard" className="verify-section">
          <div className="verify-header">
            <h3>Requirements Verification</h3>
            <span className={`verify-pill verify-${verificationReport.overall_status}`}>
              {verificationReport.overall_status.toUpperCase()}
            </span>
          </div>
          <div className="inspector-box">
            <div className="verify-meta">
              <span>{verificationReport.spec_name || "Requirements"}</span>
              <span>
                Must: {verificationReport.summary.must_passed}/
                {verificationReport.summary.must_passed + verificationReport.summary.must_failed}
              </span>
            </div>
            {verificationReport.lead_time_summary && (
              <dl className="kpi-grid verify-lt">
                <dt>Lead time avg / p95</dt>
                <dd>
                  {verificationReport.lead_time_summary.lead_time_avg != null
                    ? verificationReport.lead_time_summary.lead_time_avg.toFixed(1)
                    : "—"}{" "}
                  /{" "}
                  {verificationReport.lead_time_summary.lead_time_p95 != null
                    ? verificationReport.lead_time_summary.lead_time_p95.toFixed(1)
                    : "—"}
                </dd>
                <dt>Value-Add / Wait</dt>
                <dd>
                  {verificationReport.lead_time_summary.value_add_ratio != null
                    ? pct(verificationReport.lead_time_summary.value_add_ratio)
                    : "—"}{" "}
                  /{" "}
                  {verificationReport.lead_time_summary.wait_ratio != null
                    ? pct(verificationReport.lead_time_summary.wait_ratio)
                    : "—"}
                </dd>
              </dl>
            )}
            <ul className="req-list">
              {verificationReport.results.map((r) => (
                <li key={r.id} className={`req-item req-${r.status}`}>
                  <div className="req-top">
                    <strong>{r.id}</strong>
                    <span className={`verify-pill verify-${r.status}`}>
                      {r.status.toUpperCase()}
                    </span>
                  </div>
                  <div className="req-desc">{r.description}</div>
                  <div className="req-nums">
                    Obs: {r.observed_mean != null ? r.observed_mean.toFixed(2) : "—"} · Target:{" "}
                    {r.target_value}
                  </div>
                </li>
              ))}
            </ul>
            {verificationReport.bottlenecks.length > 0 && (
              <>
                <h4 className="bottleneck-title">Ranked Bottlenecks</h4>
                <ul className="bottleneck-list">
                  {verificationReport.bottlenecks.map((b) => (
                    <li key={`${b.kind}-${b.path}`} className="bottleneck-item">
                      <div className="req-top">
                        <code>{b.path}</code>
                        <span>{Math.round(b.severity_score * 100)}%</span>
                      </div>
                      <div className="req-desc">{b.recommendation}</div>
                    </li>
                  ))}
                </ul>
              </>
            )}
          </div>
        </section>
      )}

      <h3>Selection Inspector</h3>
      <div className="inspector-box">
        {!selectedId && <p className="muted">Click any block, composite, or pool to inspect stats at t={state.tick}.</p>}
        {(selectedMeta?.description || binding) && (
          <div data-testid="code-ref-card" className="code-ref-card">
            {selectedMeta?.description && <p className="req-desc">{selectedMeta.description}</p>}
            {binding && <dl className="kpi-grid" aria-label="Reality binding">
              {binding.kind === "code" && <>
                {binding.file && <><dt>Code file</dt><dd><code>{binding.file}</code></dd></>}
                {binding.symbol && <><dt>Symbol</dt><dd><code>{binding.symbol}</code></dd></>}
                {binding.route_or_event && <><dt>Route / Event</dt><dd><code>{binding.route_or_event}</code></dd></>}
                {binding.notes && <><dt>Notes</dt><dd>{binding.notes}</dd></>}
              </>}
              {binding.kind === "physical" && <>
                <dt>Asset</dt><dd>{binding.asset_id}</dd>
                {binding.telemetry_topic && <><dt>Telemetry</dt><dd><code>{binding.telemetry_topic}</code></dd></>}
                {binding.calibration_notes && <><dt>Calibration</dt><dd>{binding.calibration_notes}</dd></>}
              </>}
              {binding.kind === "human" && <>
                <dt>Role</dt><dd>{binding.role}</dd>
                <dt>Procedure</dt><dd>{binding.sop_doc}</dd>
                {binding.notes && <><dt>Notes</dt><dd>{binding.notes}</dd></>}
              </>}
            </dl>}
          </div>
        )}
        {findings.length > 0 && (
          <ul className="req-list" aria-label="Conformance findings">
            {findings.map((finding, index) => (
              <li key={index} className="req-item">
                <span className={`verify-pill conformance-${finding.status}`}>{conformanceBadge(finding)}</span>
                <p className="req-desc">{finding.message}</p>
                {finding.file && <code>{finding.file}</code>}
              </li>
            ))}
            {evidence.filter((audit) => audit.files_checked.length > 0).map((audit, index) => (
              <li key={`files-${index}`} className="req-item">
                <div className="req-desc">{audit.claim}</div>
                {audit.files_checked.map((file, i) => <div key={i}><code>{file}</code></div>)}
              </li>
            ))}
          </ul>
        )}
        {selectedBlock && (() => {
          return (
            <>
              <dl className="kpi-grid">
                <dt>Block</dt><dd>{selectedBlock.path}</dd>
                <dt>State</dt><dd>{selectedBlock.state}</dd>
                <dt>Occupancy</dt><dd>{selectedBlock.occupancy}{selectedBlock.capacity != null ? ` / ${selectedBlock.capacity}` : ""}</dd>
                <dt>Entries / Exits</dt><dd>{selectedBlock.entries} / {selectedBlock.exits}</dd>
                <dt>Utilization</dt><dd>{pct(selectedBlock.utilization)}</dd>
                <dt>Effective efficiency</dt><dd>{pct(selectedBlock.effective_efficiency)}</dd>
                <dt>Availability</dt><dd>{pct(selectedBlock.availability)}</dd>
                <dt>OEE</dt><dd>{pct(selectedBlock.oee)}</dd>
                <dt>Blocked ratio</dt><dd>{pct(selectedBlock.blocked_ratio)}</dd>
                <dt>Starved ratio</dt><dd>{pct(selectedBlock.starved_ratio)}</dd>
                <dt>Down ratio</dt><dd>{pct(selectedBlock.down_ratio)}</dd>
                <dt>Avg latency</dt><dd>{selectedBlock.latency_avg != null ? selectedBlock.latency_avg.toFixed(1) : "—"}</dd>
              </dl>
            </>
          );
        })()}
        {selectedModule && (() => {
          return (
            <>
              <dl className="kpi-grid">
                <dt>Composite</dt><dd>{selectedModule.path}</dd>
                <dt>Blocks</dt><dd>{selectedModule.blockCount}</dd>
                <dt>Dominant state</dt><dd>{selectedModule.dominantState}</dd>
                <dt>Total WIP</dt><dd>{selectedModule.totalOccupancy}</dd>
                <dt>Avg utilization</dt><dd>{pct(selectedModule.avgUtilization)}</dd>
                <dt>Avg effective efficiency</dt><dd>{pct(selectedModule.avgEffectiveEfficiency)}</dd>
                <dt>Avg OEE</dt><dd>{pct(selectedModule.avgOee)}</dd>
                <dt>Max blocked ratio</dt><dd>{pct(selectedModule.maxBlockedRatio)}</dd>
              </dl>
            </>
          );
        })()}
        {selectedPool && (
          <dl className="kpi-grid">
            <dt>Pool</dt><dd>{selectedPool.key}</dd>
            <dt>Capacity</dt><dd>{selectedPool.capacity}</dd>
            <dt>In use</dt><dd>{selectedPool.in_use}</dd>
            <dt>Waiting</dt><dd>{selectedPool.waiting}</dd>
          </dl>
        )}
      </div>

      <h3>KPI Trends (Full Run)</h3>
      <Sparkline
        title="Throughput / tick"
        values={series.map((p) => ({ tick: p.tick, value: p.throughput_per_tick }))}
        endTick={bundle.end_tick}
        currentTick={state.tick}
        color="#38bdf8"
        formatValue={(v) => v.toFixed(4)}
      />
      <Sparkline
        title="Total WIP"
        values={series.map((p) => ({ tick: p.tick, value: p.total_wip }))}
        endTick={bundle.end_tick}
        currentTick={state.tick}
        color="#a78bfa"
        formatValue={(v) => String(Math.round(v))}
      />
      <Sparkline
        title="Avg Effective Efficiency"
        values={series.map((p) => ({ tick: p.tick, value: p.avg_effective_efficiency }))}
        endTick={bundle.end_tick}
        currentTick={state.tick}
        color="#34d399"
        formatValue={pct}
      />
      <Sparkline
        title="Avg OEE"
        values={series.map((p) => ({ tick: p.tick, value: p.avg_oee }))}
        endTick={bundle.end_tick}
        currentTick={state.tick}
        color="#fbbf24"
        formatValue={pct}
      />

      {Object.keys(state.pools).length > 0 && (
        <>
          <h3>Resource Pools</h3>
          <ul className="pool-list">
            {Object.values(state.pools).map((pool) => (
              <li key={pool.key}>
                <button type="button" onClick={() => onSelectPool(pool.key)}>
                  <span>{pool.key}</span>
                  <span>
                    {pool.in_use}/{pool.capacity} (w:{pool.waiting})
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </aside>
  );
};
