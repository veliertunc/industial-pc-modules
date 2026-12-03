import { open } from "@tauri-apps/plugin-dialog";
import { api, DeviceInfo, DeviceView, Job } from "../api";
import { fmtBytes, guard, h, poll, toast } from "../ui";
import { jobView } from "./util";

export function renderUpdates(root: HTMLElement, dev: DeviceView) {
  const versions = h("div", { class: "info-grid" });
  const jobsBox = h("div", { class: "jobs" });
  const progress = h("div", { class: "muted" });
  const model = h("input", { placeholder: "gpt-oss:120b", list: "model-suggestions" });

  const upload = async (kind: "mcu" | "bundle") => {
    const f = await open({
      multiple: false,
      filters: kind === "mcu"
        ? [{ name: "MCUboot signed image", extensions: ["bin"] }]
        : [{ name: "Signed update bundle", extensions: ["gz", "tgz"] }],
    });
    if (typeof f !== "string") return;
    if (!confirm(kind === "mcu"
      ? "Flash the supervisor MCU? The MCU reboots; the module keeps running."
      : "Install this signed software bundle?")) return;
    const job = await guard(api.upload(dev.id, kind, f, (sent, total) => {
      progress.textContent = `uploading ${fmtBytes(sent)} / ${fmtBytes(total)}`;
    }));
    progress.textContent = "";
    if (job) toast(`job ${job.kind} started`, "ok");
    loadJobs();
  };

  root.append(
    h("div", { class: "panel" }, h("h3", {}, "Installed versions"), versions),
    h("div", { class: "cards" },
      h("div", { class: "panel" }, h("h3", {}, "Supervisor MCU firmware"),
        h("p", { class: "muted" }, "Upload zephyr.signed.bin (MCUboot). It is test-booted and reverted automatically if it does not confirm itself."),
        h("button", { onclick: () => upload("mcu") }, "Upload firmware…")),
      h("div", { class: "panel" }, h("h3", {}, "Software bundle"),
        h("p", { class: "muted" }, "Ed25519-signed .tar.gz from linux/packaging/make_bundle.py (debs, configs, scripts)."),
        h("button", { onclick: () => upload("bundle") }, "Upload bundle…")),
      h("div", { class: "panel" }, h("h3", {}, "OS packages"),
        h("p", { class: "muted" }, "apt-get update && upgrade on the device (needs internet or a local mirror)."),
        h("button", { class: "secondary", onclick: async () => { await guard(api.post<Job>(dev.id, "/software/apt-upgrade"), "upgrade started"); loadJobs(); } }, "Run apt upgrade")),
      h("div", { class: "panel" }, h("h3", {}, "LLM models (Ollama)"),
        model,
        h("datalist", { id: "model-suggestions" }, ...["gpt-oss:120b", "gpt-oss:20b", "llama3.2:3b", "qwen2.5vl:7b"].map((m) => h("option", { value: m }))),
        h("button", { class: "secondary", onclick: async () => {
          if (!model.value) return;
          await guard(api.post<Job>(dev.id, "/llm/pull", { model: model.value }), `pulling ${model.value}`);
          loadJobs();
        } }, "Pull model")),
      h("div", { class: "panel" }, h("h3", {}, "System"),
        h("button", { class: "danger", onclick: async () => {
          if (confirm(`Reboot ${dev.name}? Running processes and outputs are interrupted.`)) await guard(api.post(dev.id, "/system/reboot"), "reboot requested");
        } }, "Reboot device")),
    ),
    progress,
    h("h3", {}, "Jobs"),
    jobsBox,
  );

  api.get<DeviceInfo>(dev.id, "/info").then((i) => versions.replaceChildren(
    ...([["Software bundle", i.software_version ?? "–"], ["Agent", i.agent_version], ["Supervisor FW", i.mcu_fw ?? "offline"], ["OS", i.os], ["Kernel", i.kernel]] as [string, string][])
      .map(([k, v]) => h("div", {}, h("span", { class: "k" }, k), h("span", { class: "v" }, v)))), () => {});

  const loadJobs = async () => {
    const jobs = await api.get<Job[]>(dev.id, "/jobs").catch(() => [] as Job[]);
    const open = new Set(Array.from(jobsBox.querySelectorAll("details[open]")).map((d) => (d as HTMLElement).dataset.id));
    jobsBox.replaceChildren(...(jobs.length ? jobs.map((j) => {
      const v = jobView(j);
      v.dataset.id = j.id;
      if (open.has(j.id)) v.open = true;
      return v;
    }) : [h("p", { class: "muted" }, "No jobs yet.")]));
  };
  return poll(loadJobs, 2000);
}
