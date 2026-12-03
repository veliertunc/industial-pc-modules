import { api, DeviceView, EventRow, LogEntry, ServiceInfo } from "../api";
import { errMsg, fmtTime, h, poll } from "../ui";

const PRIO = ["emerg", "alert", "crit", "err", "warning", "notice", "info", "debug"];

export function renderLogs(root: HTMLElement, dev: DeviceView) {
  const mode = h("select", {}, h("option", { value: "events" }, "Events (system + IO)"), h("option", { value: "journal" }, "Journal (journald)"));
  const source = h("select", {}, ...["", "system", "mcu", "power", "usb", "eth", "agent"].map((s) => h("option", { value: s }, s || "all sources")));
  const unit = h("select", {}, h("option", { value: "" }, "all units"));
  const prio = h("select", {}, h("option", { value: "" }, "any priority"), ...PRIO.map((p, i) => h("option", { value: String(i) }, `≤ ${p}`)));
  const lines = h("select", {}, ...["200", "500", "2000"].map((n) => h("option", { value: n }, `${n} lines`)));
  const filter = h("input", { placeholder: "filter text…" });
  const auto = h("input", { type: "checkbox", checked: true });
  const table = h("div", { class: "logtable" });

  api.get<ServiceInfo[]>(dev.id, "/services").then((s) =>
    unit.append(...s.map((x) => h("option", { value: x.name }, x.name))), () => {});

  const syncControls = () => {
    const ev = mode.value === "events";
    source.style.display = ev ? "" : "none";
    unit.style.display = prio.style.display = lines.style.display = ev ? "none" : "";
  };

  const load = async () => {
    try {
      const q = filter.value.toLowerCase();
      if (mode.value === "events") {
        const rows = await api.get<EventRow[]>(dev.id, `/events?limit=1000${source.value ? `&source=${source.value}` : ""}`);
        const f = rows.filter((r) => !q || `${r.source} ${r.kind} ${JSON.stringify(r.detail)}`.toLowerCase().includes(q));
        table.replaceChildren(h("table", {},
          h("thead", {}, h("tr", {}, h("th", {}, "Time"), h("th", {}, "Source"), h("th", {}, "Event"), h("th", {}, "Detail"))),
          h("tbody", {}, ...f.map((r) => h("tr", { class: `sev-${r.severity}` },
            h("td", { class: "nowrap" }, fmtTime(r.ts_ms)), h("td", {}, r.source), h("td", {}, r.kind),
            h("td", { class: "mono" }, typeof r.detail === "string" ? r.detail : JSON.stringify(r.detail)))))));
      } else {
        let path = `/logs?lines=${lines.value}`;
        if (unit.value) path += `&unit=${encodeURIComponent(unit.value)}`;
        if (prio.value) path += `&priority=${prio.value}`;
        const rows = await api.get<LogEntry[]>(dev.id, path);
        const f = rows.filter((r) => !q || `${r.unit} ${r.message}`.toLowerCase().includes(q)).reverse();
        table.replaceChildren(h("table", {},
          h("thead", {}, h("tr", {}, h("th", {}, "Time"), h("th", {}, "Unit"), h("th", {}, "Prio"), h("th", {}, "Message"))),
          h("tbody", {}, ...f.map((r) => h("tr", { class: r.priority <= 3 ? "sev-error" : r.priority === 4 ? "sev-warning" : "" },
            h("td", { class: "nowrap" }, fmtTime(r.ts_ms)), h("td", {}, r.unit), h("td", {}, PRIO[r.priority] ?? r.priority),
            h("td", { class: "mono" }, r.message))))));
      }
    } catch (e) {
      table.replaceChildren(h("div", { class: "error-banner" }, errMsg(e)));
    }
  };

  const exportCsv = () => {
    const rows = Array.from(table.querySelectorAll("tr")).map((tr) =>
      Array.from(tr.children).map((td) => `"${(td.textContent ?? "").replace(/"/g, '""')}"`).join(","));
    const blob = new Blob([rows.join("\n")], { type: "text/csv" });
    const a = h("a", { href: URL.createObjectURL(blob), download: `${dev.name}-${mode.value}.csv` });
    a.click();
  };

  for (const el of [mode, source, unit, prio, lines]) el.addEventListener("change", () => { syncControls(); load(); });
  filter.addEventListener("input", () => load());
  syncControls();

  root.append(
    h("div", { class: "toolbar" }, mode, source, unit, prio, lines, filter,
      h("label", { class: "check" }, auto, "auto-refresh"),
      h("button", { class: "secondary", onclick: () => load() }, "Refresh"),
      h("button", { class: "secondary", onclick: exportCsv }, "Export CSV")),
    table,
  );
  return poll(async () => { if (auto.checked) await load(); }, 5000);
}
