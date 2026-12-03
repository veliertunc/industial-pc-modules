import { api, ChatMessage, DeviceView, EventRow, LlmBackendInfo, Metrics } from "../api";
import { errMsg, guard, h } from "../ui";

interface Turn { role: "user" | "assistant"; content: string; reasoning: string }

// Conversation per device survives tab switches (not app restarts).
const sessions = new Map<string, Turn[]>();

export function renderChat(root: HTMLElement, dev: DeviceView) {
  const turns = sessions.get(dev.id) ?? [];
  sessions.set(dev.id, turns);

  const backend = h("select", {});
  const model = h("select", {});
  const effort = h("select", {}, ...["low", "medium", "high"].map((e) => h("option", { value: e, selected: e === "medium" }, `reasoning: ${e}`)));
  const system = h("textarea", { rows: 2, placeholder: "Optional system prompt (e.g. role, plant context)…" });
  const log = h("div", { class: "chatlog" });
  const input = h("textarea", { rows: 3, placeholder: "Ask the on-device model… (Ctrl+Enter to send)" });
  const sendBtn = h("button", {}, "Send");
  const stopBtn = h("button", { class: "secondary", disabled: true }, "Stop");
  let busy = false;
  let cancelled = false;

  const loadModels = async () => {
    model.replaceChildren();
    if (!backend.value) return;
    const r = await guard(api.get<{ data: { id: string }[] }>(dev.id, `/llm/models?backend=${encodeURIComponent(backend.value)}`));
    for (const m of r?.data ?? []) model.append(h("option", { value: m.id }, m.id));
    const pref = ["ipc-assistant", "gpt-oss:120b", "gpt-oss-120b", "gpt-oss:20b"].find((p) => r?.data.some((m) => m.id.startsWith(p)));
    if (pref) model.value = r!.data.find((m) => m.id.startsWith(pref))!.id;
  };

  api.get<LlmBackendInfo[]>(dev.id, "/llm/backends").then((bs) => {
    backend.replaceChildren(...bs.map((b) => h("option", { value: b.name, disabled: !b.healthy }, `${b.name}${b.healthy ? "" : " (down)"}`)));
    const first = bs.find((b) => b.healthy);
    if (first) backend.value = first.name;
    loadModels();
  }, (e) => log.append(h("div", { class: "error-banner" }, errMsg(e))));
  backend.addEventListener("change", loadModels);

  const draw = () => {
    log.replaceChildren(...turns.map((t) => h("div", { class: `msg ${t.role}` },
      t.reasoning ? h("details", { class: "reasoning" }, h("summary", {}, "thinking"), h("pre", {}, t.reasoning)) : null,
      h("div", { class: "content" }, t.content || (t.role === "assistant" && busy ? "…" : "")))));
    log.scrollTop = log.scrollHeight;
  };

  const send = async (text: string) => {
    if (busy || !text.trim() || !model.value) return;
    busy = true;
    cancelled = false;
    sendBtn.disabled = true;
    stopBtn.disabled = false;
    turns.push({ role: "user", content: text, reasoning: "" });
    const reply: Turn = { role: "assistant", content: "", reasoning: "" };
    turns.push(reply);
    draw();
    const messages: ChatMessage[] = [
      ...(system.value.trim() ? [{ role: "system" as const, content: system.value.trim() }] : []),
      ...turns.slice(0, -1).map((t) => ({ role: t.role, content: t.content })),
    ];
    let pending = false;
    try {
      await api.chat(dev.id, {
        backend: backend.value, model: model.value, messages,
        reasoning_effort: effort.value as "low" | "medium" | "high",
      }, (ev) => {
        if (cancelled) return;
        if (ev.type === "token") reply.content += ev.content;
        else if (ev.type === "reasoning") reply.reasoning += ev.content;
        else if (ev.type === "error") reply.content += `\n[error: ${ev.message}]`;
        if (!pending) {
          pending = true;
          requestAnimationFrame(() => { pending = false; draw(); });
        }
      });
    } catch (e) {
      reply.content += `\n[error: ${errMsg(e)}]`;
    } finally {
      busy = false;
      sendBtn.disabled = false;
      stopBtn.disabled = true;
      draw();
    }
  };

  /** Pull the device's recent events + metrics into a prompt for log analysis. */
  const askAboutDevice = async () => {
    const [events, metrics] = await Promise.all([
      api.get<EventRow[]>(dev.id, "/events?limit=60").catch(() => []),
      api.get<Metrics>(dev.id, "/metrics").catch(() => null),
    ]);
    const ev = events.map((e) => `${new Date(e.ts_ms).toISOString()} [${e.severity}] ${e.source}/${e.kind} ${JSON.stringify(e.detail)}`).join("\n");
    const m = metrics ? `CPU ${metrics.cpu_pct.toFixed(0)}%, mem avail ${(metrics.mem_avail_kb / 1048576).toFixed(1)} GiB, max temp ${Math.max(0, ...metrics.temps.map((t) => t.celsius)).toFixed(0)}°C, uptime ${(metrics.uptime_s / 3600).toFixed(1)} h` : "metrics unavailable";
    input.value = `Analyse the recent events of this industrial PC and list anomalies, likely causes and recommended checks.\n\nCurrent state: ${m}\n\nEvents (newest first):\n${ev}`;
    input.focus();
  };

  sendBtn.addEventListener("click", () => { const t = input.value; input.value = ""; send(t); });
  stopBtn.addEventListener("click", () => { cancelled = true; busy = false; sendBtn.disabled = false; stopBtn.disabled = true; });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.ctrlKey) { e.preventDefault(); sendBtn.click(); }
  });

  root.append(
    h("div", { class: "toolbar" }, backend, model, effort,
      h("button", { class: "secondary", onclick: askAboutDevice }, "Analyse device logs"),
      h("button", { class: "secondary", onclick: () => { turns.length = 0; draw(); } }, "New chat")),
    system,
    log,
    h("div", { class: "composer" }, input, h("div", { class: "col" }, sendBtn, stopBtn)),
  );
  draw();
  return () => { cancelled = true; };
}
