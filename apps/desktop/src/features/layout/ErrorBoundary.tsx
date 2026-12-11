import { Component, type ErrorInfo, type ReactNode } from "react";

import { Button } from "@/components/ui/button";
import i18n from "@/i18n";
import { logInterfaceError } from "@/lib/backend";

interface State {
  failed: boolean;
}

/**
 * Catches an error while the interface draws, which would otherwise leave a
 * blank window: it is written to the log and the user can try again.
 */
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  override state: State = { failed: false };

  static getDerivedStateFromError(): State {
    return { failed: true };
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error(error);
    logInterfaceError(`render: ${error.name}: ${error.message}${info.componentStack ?? ""}`);
  }

  override render(): ReactNode {
    if (!this.state.failed) return this.props.children;
    return (
      <div role="alert" className="flex h-full flex-col items-center justify-center gap-3 p-6">
        <p className="text-sm">{i18n.t("errors.render")}</p>
        <Button size="sm" onClick={() => this.setState({ failed: false })}>
          {i18n.t("errors.retry")}
        </Button>
      </div>
    );
  }
}
