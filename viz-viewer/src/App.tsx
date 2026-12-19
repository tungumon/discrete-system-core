import React, { useEffect, useMemo, useState } from "react";
import type { DiagramView, VizBundle } from "./types/vizBundle";
import {
  validateVerificationReport,
  type VerificationReport,
} from "./types/verificationReport";
import { seekToTick, validateBundle } from "./engine/replayEngine";
import { BundleLoader } from "./components/BundleLoader";
import { FlowCanvas } from "./components/FlowCanvas";
import { TimelineScrubber } from "./components/TimelineScrubber";
import { KpiPanel } from "./components/KpiPanel";

interface AppProps {
  initialBundle?: VizBundle | null;
  initialReport?: VerificationReport | null;
}

export const App: React.FC<AppProps> = ({
  initialBundle = null,
  initialReport = null,
}) => {
  const [bundle, setBundle] = useState<VizBundle | null>(initialBundle);
  const [report, setReport] = useState<VerificationReport | null>(
    initialReport ?? initialBundle?.verification ?? null
  );
  const [urlError, setUrlError] = useState<string | null>(null);
  const [currentTick, setCurrentTick] = useState(initialBundle?.scope.start_tick ?? 0);
  const [currentModule, setCurrentModule] = useState("root");
  const [view, setView] = useState<DiagramView>("module");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedKind, setSelectedKind] = useState<"block" | "composite" | "pool" | null>(null);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const bundleUrl = params.get("bundle");
    const reportUrl = params.get("report");
    const watchMode = params.get("watch") === "1" || params.get("watch") === "true";

    const loadBundleFromUrl = (url: string, resetView: boolean) => {
      fetch(url, { cache: "no-store" })
        .then((res) => {
          if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${url}`);
          return res.json();
        })
        .then((data) => {
          const valid = validateBundle(data);
          setUrlError(null);
          setBundle(valid);
          if (valid.verification) {
            setReport(validateVerificationReport(valid.verification));
          }
          if (resetView) {
            setCurrentTick(valid.scope.start_tick);
            setCurrentModule("root");
          }
        })
        .catch((err) => {
          setUrlError(err instanceof Error ? err.message : String(err));
        });
    };

    if (!bundle && bundleUrl) {
      setUrlError(null);
      loadBundleFromUrl(bundleUrl, true);
    }

    if (!report && reportUrl) {
      fetch(reportUrl, { cache: "no-store" })
        .then((res) => {
          if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${reportUrl}`);
          return res.json();
        })
        .then((data) => {
          setReport(validateVerificationReport(data));
        })
        .catch((err) => {
          setUrlError(err instanceof Error ? err.message : String(err));
        });
    }

    if (watchMode && bundleUrl) {
      const timer = window.setInterval(() => {
        loadBundleFromUrl(bundleUrl, false);
      }, 1500);
      return () => window.clearInterval(timer);
    }
    return undefined;
  }, [bundle, report]);

  const handleLoad = (next: VizBundle) => {
    setUrlError(null);
    setBundle(next);
    if (next.verification) {
      setReport(validateVerificationReport(next.verification));
    }
    setCurrentTick(next.scope.start_tick);
    setCurrentModule("root");
    setSelectedId(null);
    setSelectedKind(null);
  };

  const replayState = useMemo(() => {
    if (!bundle) return null;
    return seekToTick(bundle, currentTick);
  }, [bundle, currentTick]);

  return (
    <div className="app-shell">
      <BundleLoader
        onLoad={handleLoad}
        onLoadReport={(nextReport) => {
          setUrlError(null);
          setReport(nextReport);
        }}
        currentName={bundle?.model_name}
        verificationStatus={report?.overall_status ?? null}
        externalError={urlError}
      />
      {!bundle || !replayState ? (
        <main className="empty-state">
          <h1>Level 2 Replay Viewer</h1>
          <p>
            Open a local <code>.desviz.json</code> bundle or pass <code>?bundle=&lt;url&gt;</code>{" "}
            (and optional <code>&amp;report=&lt;url&gt;</code>) to inspect flows, composite
            drill-downs, breakdowns, requirements scorecards, and bottleneck heat-maps.
          </p>
        </main>
      ) : (
        <>
          <main className="workspace">
            <FlowCanvas
              bundle={bundle}
              state={replayState}
              currentModule={currentModule}
              view={view}
              onChangeView={setView}
              selectedId={selectedId}
              verificationReport={report}
              onSelect={(id, kind) => {
                setSelectedId(id);
                setSelectedKind(kind);
              }}
              onDrillDown={(mod) => {
                setCurrentModule(mod);
                setSelectedId(null);
                setSelectedKind(null);
              }}
            />
            <KpiPanel
              bundle={bundle}
              state={replayState}
              selectedId={selectedId}
              selectedKind={selectedKind}
              verificationReport={report}
              onSelectPool={(key) => {
                setSelectedId(key);
                setSelectedKind("pool");
              }}
            />
          </main>
          <TimelineScrubber
            endTick={bundle.end_tick}
            currentTick={currentTick}
            onSeek={setCurrentTick}
            calendarAnchor={bundle.calendar_anchor}
          />
        </>
      )}
    </div>
  );
};

export default App;
