import "./styles/globals.css";
import "./i18n";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { commands, type ProbeRequest } from "./bindings";
import { AppShell } from "./features/layout/AppShell";
import { runFlowProbe } from "./features/probe/flowProbe";
import { reportLayout } from "./features/probe/layoutProbe";
import { runStressProbe } from "./features/probe/stressProbe";
import { CaptionsProbe } from "./features/probe/CaptionsProbe";
import { PreviewProbe } from "./features/probe/PreviewProbe";
import { connect } from "./lib/backend";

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
} else {
  root.render(
    <StrictMode>
      <AppShell />
    </StrictMode>,
  );
  await connect();
  if (probe.kind === "layout") reportLayout();
  if (probe.kind === "flow") await runFlowProbe(probe);
  if (probe.kind === "stress") await runStressProbe(probe);
}
