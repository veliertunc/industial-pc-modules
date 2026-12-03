// Tiny DOM helpers - no framework needed for this app.

type Child = Node | string | number | null | undefined | false;
type Attrs = Record<string, unknown>;

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Attrs = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") {
      el.addEventListener(k.slice(2).toLowerCase(), v as EventListener);
    } else if (k === "class") {
      el.className = String(v);
    } else if (k === "style" && typeof v === "object") {
      Object.assign(el.style, v);
    } else if (k in el && typeof v !== "string") {
      (el as unknown as Record<string, unknown>)[k] = v;
    } else {
      el.setAttribute(k, v === true ? "" : String(v));
    }
  }
  for (const c of children) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

export function clear(el: Element) {
  while (el.firstChild) el.removeChild(el.firstChild);
}

export function fmtBytes(b: number | null | undefined): string {
  if (b === null || b === undefined) return "–";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = b;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 || i === 0 ? 0 : 1)} ${u[i]}`;
}

export function fmtBits(bps: number): string {
  if (bps >= 1e9) return `${(bps / 1e9).toFixed(2)} Gb/s`;
  if (bps >= 1e6) return `${(bps / 1e6).toFixed(1)} Mb/s`;
  if (bps >= 1e3) return `${(bps / 1e3).toFixed(0)} kb/s`;
  return `${bps} b/s`;
}

export function fmtDuration(s: number): string {
  const d = Math.floor(s / 86400);
  const hh = Math.floor((s % 86400) / 3600);
  const mm = Math.floor((s % 3600) / 60);
  return d > 0 ? `${d}d ${hh}h` : hh > 0 ? `${hh}h ${mm}m` : `${mm}m`;
}

export function fmtTime(ms: number): string {
  return new Date(ms).toLocaleString();
}

export function toast(msg: string, kind: "info" | "error" | "ok" = "info") {
  const t = h("div", { class: `toast ${kind}` }, msg);
  document.getElementById("toasts")!.append(t);
  setTimeout(() => t.remove(), kind === "error" ? 8000 : 4000);
}

export function errMsg(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** Run an async action, toasting errors; returns undefined on failure. */
export async function guard<T>(p: Promise<T>, okMsg?: string): Promise<T | undefined> {
  try {
    const r = await p;
    if (okMsg) toast(okMsg, "ok");
    return r;
  } catch (e) {
    toast(errMsg(e), "error");
    return undefined;
  }
}

/** Minimal sparkline/area chart on a canvas. */
export function sparkline(values: number[], opts: { max?: number; color?: string; height?: number } = {}) {
  const c = h("canvas", { class: "spark" }) as HTMLCanvasElement;
  const W = 360;
  const H = opts.height ?? 70;
  const dpr = window.devicePixelRatio || 1;
  c.width = W * dpr;
  c.height = H * dpr;
  c.style.height = `${H}px`;
  const g = c.getContext("2d")!;
  g.scale(dpr, dpr);
  if (values.length < 2) return c;
  const max = opts.max ?? Math.max(...values, 1);
  const color = opts.color ?? "#4cc2ff";
  const x = (i: number) => (i / (values.length - 1)) * W;
  const y = (v: number) => H - 2 - (Math.min(v, max) / max) * (H - 4);
  g.beginPath();
  g.moveTo(0, H);
  values.forEach((v, i) => g.lineTo(x(i), y(v)));
  g.lineTo(W, H);
  g.closePath();
  g.fillStyle = color + "33";
  g.fill();
  g.beginPath();
  values.forEach((v, i) => (i ? g.lineTo(x(i), y(v)) : g.moveTo(x(i), y(v))));
  g.strokeStyle = color;
  g.lineWidth = 1.5;
  g.stroke();
  return c;
}

export function bar(pct: number, warnAt = 80, critAt = 92) {
  const cls = pct >= critAt ? "crit" : pct >= warnAt ? "warn" : "";
  return h("div", { class: "bar" }, h("div", { class: `fill ${cls}`, style: { width: `${Math.min(100, pct)}%` } }));
}

/** Periodic refresher that stops when the view is torn down. */
export function poll(fn: () => Promise<void> | void, ms: number): () => void {
  let alive = true;
  let timer: number | undefined;
  const tick = async () => {
    if (!alive) return;
    try {
      await fn();
    } finally {
      if (alive) timer = window.setTimeout(tick, ms);
    }
  };
  tick();
  return () => {
    alive = false;
    if (timer) clearTimeout(timer);
  };
}
