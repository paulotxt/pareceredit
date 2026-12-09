import "./styles/globals.css";
import "./i18n";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { commands } from "./bindings";
import { AppShell } from "./features/layout/AppShell";
import { PreviewProbe } from "./features/probe/PreviewProbe";

const root = document.getElementById("root");
if (root === null) throw new Error("missing #root element");

// Non-null only when `cargo xtask accept` started the app to measure the
// preview. Outside Tauri (web build) the call fails and the app starts as usual.
const probe = await commands.previewProbeConfig().catch(() => null);

createRoot(root).render(
  probe === null ? (
    <StrictMode>
      <AppShell />
    </StrictMode>
  ) : (
    // No StrictMode: its double-mounted effects would start the probe twice.
    <PreviewProbe config={probe} />
  ),
);
