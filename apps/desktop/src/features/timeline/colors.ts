/** The colours of the theme, read once from the CSS variables, for the canvas of a timeline. */
export interface Colors {
  surface: string;
  border: string;
  foreground: string;
  muted: string;
  accent: string;
  success: string;
  warning: string;
  danger: string;
}

export function readColors(element: Element): Colors {
  const style = getComputedStyle(element);
  const color = (name: string, fallback: string): string =>
    style.getPropertyValue(`--color-${name}`).trim() || fallback;
  return {
    surface: color("surface", "#16181c"),
    border: color("border", "#2a2e35"),
    foreground: color("foreground", "#e7e9ee"),
    muted: color("muted", "#8b919c"),
    accent: color("accent", "#adadfb"),
    success: color("success", "#71dd8c"),
    warning: color("warning", "#ffb55b"),
    danger: color("danger", "#ff4747"),
  };
}
