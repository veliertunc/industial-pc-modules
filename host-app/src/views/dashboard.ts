import { api, DeviceInfo, DeviceView, IoStatus, Metrics } from "../api";
import { bar, errMsg, fmtBits, fmtBytes, fmtDuration, h, poll, sparkline } from "../ui";
import { card } from "./util";

export function renderDashboard(root: HTMLElement, dev: DeviceView) {
  const infoBox = h("div", { class: "info-grid" }, "loading…");
  const cards = h("div", { class: "cards" });
  const charts = h("div", { class: "charts" });
  const tables = h("div", { class: "two-col" });
  const err = h("div", { class: "error-banner hidden" });
  root.append(err, infoBox, cards, charts, tables);

  api.get<DeviceInfo>(dev.id, "/info").then(
    (i) => {
      infoBox.replaceChildren(
        ...([
          ["Variant", i.variant], ["Serial", i.serial], ["Display", i.display], ["Hostname", i.hostname],
          ["OS", i.os], ["Kernel", i.kernel], ["Agent", i.agent_version], ["Software", i.software_version ?? "–"],
          ["Supervisor FW", i.mcu_fw ?? "offline"], ["Board ID", i.board_id ?? "–"], ["LLM backends", i.llm_backends.join(", ")],
        ] as [string, string][]).map(([k, v]) => h("div", {}, h("span", { class: "k" }, k), h("span", { class: "v" }, v))),
      );
    },
    (e) => infoBox.replaceChildren(h("span", { class: "muted" }, errMsg(e))),
  );

  const stopMetrics = poll(async () => {
    try {
      const [m, io] = await Promise.all([
        api.get<Metrics>(dev.id, "/metrics"),
        api.get<IoStatus>(dev.id, "/io").catch(() => null),
      ]);
      err.classList.add("hidden");
      renderCards(cards, m, io);
      renderTables(tables, m);
    } catch (e) {
      err.textContent = `Device unreachable: ${errMsg(e)}`;
      err.classList.remove("hidden");
    }
  }, 3000);

  const stopHistory = poll(async () => {
    const hist = await api.get<Metrics[]>(dev.id, "/metrics/history?minutes=60").catch(() => []);
    const temp = hist.map((m) => Math.max(0, ...m.temps.map((t) => t.celsius)));
    const mem = hist.map((m) => (m.mem_total_kb ? 100 * (1 - m.mem_avail_kb / m.mem_total_kb) : 0));
    const gpu = hist.map((m) => m.gpu?.busy_pct ?? 0);
    charts.replaceChildren(
      h("div", { class: "chart" }, h("div", { class: "card-title" }, "CPU % (60 min)"), sparkline(hist.map((m) => m.cpu_pct), { max: 100 })),
      h("div", { class: "chart" }, h("div", { class: "card-title" }, "Memory % (60 min)"), sparkline(mem, { max: 100, color: "#a78bfa" })),
      h("div", { class: "chart" }, h("div", { class: "card-title" }, "Max temperature °C"), sparkline(temp, { max: 110, color: "#f59e0b" })),
      h("div", { class: "chart" }, h("div", { class: "card-title" }, "GPU busy %"), sparkline(gpu, { max: 100, color: "#34d399" })),
    );
  }, 30000);

  return () => {
    stopMetrics();
    stopHistory();
  };
}

function renderCards(el: HTMLElement, m: Metrics, io: IoStatus | null) {
  const memPct = m.mem_total_kb ? 100 * (1 - m.mem_avail_kb / m.mem_total_kb) : 0;
  const maxT = Math.max(0, ...m.temps.map((t) => t.celsius));
  const t = io?.telemetry;
  const gpu = m.gpu;
  const gpuMem = gpu?.gtt_used_b != null ? `GTT ${fmtBytes(gpu.gtt_used_b)} / ${fmtBytes(gpu.gtt_total_b)}`
    : gpu?.vram_used_b != null ? `VRAM ${fmtBytes(gpu.vram_used_b)} / ${fmtBytes(gpu.vram_total_b)}` : "";
  el.replaceChildren(
    card("CPU", `${m.cpu_pct.toFixed(0)} %`, h("div", {}, bar(m.cpu_pct), `load ${m.load.map((l) => l.toFixed(2)).join(" ")}`)),
    card("Memory", `${memPct.toFixed(0)} %`, h("div", {}, bar(memPct, 85, 95), `${fmtBytes((m.mem_total_kb - m.mem_avail_kb) * 1024)} / ${fmtBytes(m.mem_total_kb * 1024)}`)),
    card("Temperature", `${maxT.toFixed(0)} °C`, h("div", {}, bar(maxT, 85, 95), `${m.temps.length} sensors`)),
    card("GPU", gpu ? `${gpu.busy_pct ?? 0} %` : "n/a", gpuMem),
    card("Uptime", fmtDuration(m.uptime_s), new Date(m.ts_ms).toLocaleTimeString()),
    card("Input power", t ? `${((t.vin_mv * t.iin_ma) / 1e6).toFixed(1)} W` : "–",
      t ? `${(t.vin_mv / 1000).toFixed(2)} V · ${(t.iin_ma / 1000).toFixed(2)} A · ${t.pstate}` : io?.connected === false ? "supervisor offline" : ""),
    card("Board", t ? `${(t.t_board_dc / 10).toFixed(1)} °C` : "–",
      t ? `inlet ${(t.t_inlet_dc / 10).toFixed(1)} °C · fan ${t.fan_rpm} rpm (${t.fan_duty}%)` : ""),
  );
}

function renderTables(el: HTMLElement, m: Metrics) {
  el.replaceChildren(
    h("div", {},
      h("h3", {}, "Network"),
      h("table", {},
        h("thead", {}, h("tr", {}, h("th", {}, "Interface"), h("th", {}, "Link"), h("th", {}, "RX"), h("th", {}, "TX"))),
        h("tbody", {}, ...m.net.map((n) => h("tr", {},
          h("td", {}, n.name),
          h("td", {}, h("span", { class: `dot ${n.link_up ? "on" : "off"}` }), n.link_up ? `${n.speed_mbps ?? "?"} Mb/s` : "down"),
          h("td", {}, fmtBits(n.rx_bps)), h("td", {}, fmtBits(n.tx_bps))))),
      ),
    ),
    h("div", {},
      h("h3", {}, "Storage"),
      h("table", {},
        h("thead", {}, h("tr", {}, h("th", {}, "Mount"), h("th", {}, "Used"), h("th", {}, ""))),
        h("tbody", {}, ...m.disks.map((d) => {
          const pct = d.total_b ? (100 * d.used_b) / d.total_b : 0;
          return h("tr", {}, h("td", {}, d.mount), h("td", {}, `${fmtBytes(d.used_b)} / ${fmtBytes(d.total_b)}`), h("td", { class: "w40" }, bar(pct, 80, 90)));
        })),
      ),
      h("h3", {}, "Temperatures"),
      h("div", { class: "temps" }, ...m.temps.map((t) => h("span", { class: "chip" }, `${t.chip}/${t.label}: ${t.celsius.toFixed(0)}°C`))),
    ),
  );
}
