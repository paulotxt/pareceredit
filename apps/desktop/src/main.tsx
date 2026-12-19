import "./styles/globals.css";
import "./i18n";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { commands, type ProbeRequest } from "./bindings";
import { AppShell } from "./features/layout/AppShell";
import { ErrorBoundary } from "./features/layout/ErrorBoundary";
import { runFlowProbe } from "./features/probe/flowProbe";
import { reportLayout } from "./features/probe/layoutProbe";
import { runStressProbe } from "./features/probe/stressProbe";
import { CaptionsProbe } from "./features/probe/CaptionsProbe";
import { PreviewProbe } from "./features/probe/PreviewProbe";
import { SequenceProbe } from "./features/probe/SequenceProbe";
import type { StageDump } from "./features/probe/StageMeasurement";
import { connect, reportFailure } from "./lib/backend";

// What no code catches still reaches the user and the log.
window.addEventListener("error", (event) => {
  reportFailure("unexpected", event.message);
});
window.addEventListener("unhandledrejection", (event) => {
  const reason: unknown = event.reason;
  if (reason instanceof DOMException && reason.name === "AbortError") return;
  reportFailure(
    "unexpected",
    reason instanceof Error ? `${reason.name}: ${reason.message}` : String(reason),
  );
});

const container = document.getElementById("root");
if (container === null) throw new Error("missing #root element");
const root = createRoot(container);

// Anything but "none" means `cargo xtask accept` started the app to check it.
// Outside Tauri (web build) the call fails and the app starts as usual.
const none: ProbeRequest = { kind: "none" };
const probe = await commands.probeRequest().catch(() => none);

if (probe.kind === "preview") {
  // No StrictMode: its double-mounted effects would start the probe twice.
  root.render(<PreviewProbe config={probe} />);
} else if (probe.kind === "captions") {
  root.render(<CaptionsProbe config={probe} />);
} else if (probe.kind === "sequence") {
  root.render(<SequenceProbe config={probe} />);
} else if ("__stageDump" in window) {
  // The S14-A3 measurement (`e2e/sequence-colour.spec.ts`) runs the web build
  // with what the app read for a real project; the app never does.
  const { StageMeasurement } = await import("./features/probe/StageMeasurement");
  const dump = (window as unknown as { __stageDump: StageDump }).__stageDump;
  root.render(<StageMeasurement dump={dump} />);
} else if ("__colourMeasurement" in window) {
  // The S9-A3 measurement (`e2e/colour-parity.spec.ts`) runs the web build
  // and asks for the colour renderer of the preview; the app never does.
  const { exposeColourProbe } = await import("./features/probe/colourProbe");
  exposeColourProbe();
} else {
  root.render(
    <StrictMode>
      <ErrorBoundary>
        <AppShell />
      </ErrorBoundary>
    </StrictMode>,
  );
  await connect();
  if (probe.kind === "layout") reportLayout();
  if (probe.kind === "flow") await runFlowProbe(probe);
  if (probe.kind === "stress") await runStressProbe(probe);
}
