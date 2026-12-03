import { invoke } from "@tauri-apps/api/core";
import { Job } from "../api";
import { fmtTime, h } from "../ui";

export const readCa = (path: string) => invoke<string>("read_pem", { path });

export function card(title: string, value: Node | string, sub?: Node | string | null) {
  return h("div", { class: "card" }, h("div", { class: "card-title" }, title), h("div", { class: "card-value" }, value),
    sub ? h("div", { class: "card-sub" }, sub) : null);
}

export function jobView(j: Job) {
  const cls = j.state === "failed" ? "crit" : j.state === "succeeded" ? "ok" : "";
  return h("details", { class: `job ${j.state}`, open: j.state === "running" },
    h("summary", {},
      h("span", { class: `badge ${cls}` }, j.state),
      h("b", {}, j.kind), " ", h("span", { class: "muted" }, fmtTime(j.started_ms)), " — ", j.message,
      h("div", { class: "bar" }, h("div", { class: `fill ${cls}`, style: { width: `${j.progress}%` } })),
    ),
    h("pre", { class: "joblog" }, j.log.slice(-200).join("\n")),
  );
}
