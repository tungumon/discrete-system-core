import React, { useState } from "react";
import type { VizBundle } from "../types/vizBundle";
import {
  validateVerificationReport,
  type VerificationReport,
  type VerificationStatus,
} from "../types/verificationReport";
import { validateBundle } from "../engine/replayEngine";

interface BundleLoaderProps {
  onLoad: (bundle: VizBundle) => void;
  onLoadReport?: (report: VerificationReport) => void;
  currentName?: string;
  verificationStatus?: VerificationStatus | null;
  externalError?: string | null;
}

export const BundleLoader: React.FC<BundleLoaderProps> = ({
  onLoad,
  onLoadReport,
  currentName,
  verificationStatus = null,
  externalError = null,
}) => {
  const [url, setUrl] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const handleFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setError(null);
    setLoading(true);
    try {
      const text = await file.text();
      onLoad(validateBundle(JSON.parse(text)));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const handleReportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file || !onLoadReport) return;
    setError(null);
    setLoading(true);
    try {
      const text = await file.text();
      onLoadReport(validateVerificationReport(JSON.parse(text)));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const handleFetchUrl = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!url.trim()) return;
    setError(null);
    setLoading(true);
    try {
      const res = await fetch(url.trim());
      if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${url}`);
      const json = await res.json();
      onLoad(validateBundle(json));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const displayError = error ?? externalError;

  return (
    <header className="loader-bar">
      <div className="brand">
        <span className="brand-dot" />
        <strong>discrete-system-core</strong>
        {currentName && <span className="model-pill">{currentName}</span>}
        {verificationStatus && (
          <span
            data-testid="overall-verify-badge"
            className={`verify-pill verify-${verificationStatus}`}
          >
            {verificationStatus.toUpperCase()}
          </span>
        )}
      </div>
      <div className="loader-controls">
        <label className="btn-secondary">
          Open .desviz.json
          <input type="file" accept=".json,.desviz.json" onChange={handleFile} hidden />
        </label>
        {onLoadReport && (
          <label className="btn-secondary">
            Open Verification Report
            <input
              type="file"
              accept=".json"
              aria-label="Open Verification Report"
              onChange={handleReportFile}
              hidden
            />
          </label>
        )}
        <form onSubmit={handleFetchUrl} className="url-form">
          <input
            type="url"
            placeholder="Load bundle URL..."
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
          <button type="submit" disabled={loading}>
            {loading ? "Loading…" : "Load"}
          </button>
        </form>
      </div>
      {displayError && (
        <div role="alert" className="error-banner">
          {displayError}
        </div>
      )}
    </header>
  );
};
