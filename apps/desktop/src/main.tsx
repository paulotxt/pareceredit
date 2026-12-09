import "./styles/globals.css";
import "./i18n";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { AppShell } from "./features/layout/AppShell";

const root = document.getElementById("root");
if (root === null) throw new Error("missing #root element");

createRoot(root).render(
  <StrictMode>
    <AppShell />
  </StrictMode>,
);
