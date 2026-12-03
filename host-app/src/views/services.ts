import { api, DeviceView, ServiceInfo } from "../api";
import { errMsg, guard, h, poll } from "../ui";

const ACTIONS = ["start", "stop", "restart", "enable", "disable"] as const;

export function renderServices(root: HTMLElement, dev: DeviceView) {
  const table = h("div", {});
  root.append(
    h("p", { class: "muted" }, "Managed systemd units on the device (allow-list in /etc/ipc/agentd.toml). " +
      "ollama and llama-server conflict — starting one stops the other."),
    table,
  );

  const load = async () => {
    let list: ServiceInfo[];
    try {
      list = await api.get<ServiceInfo[]>(dev.id, "/services");
    } catch (e) {
      table.replaceChildren(h("div", { class: "error-banner" }, errMsg(e)));
      return;
    }
    table.replaceChildren(h("table", {},
      h("thead", {}, h("tr", {}, h("th", {}, "Unit"), h("th", {}, "State"), h("th", {}, "Boot"), h("th", {}, "Description"), h("th", {}, ""))),
      h("tbody", {}, ...list.map((s) => {
        const cls = s.active_state === "active" ? "ok" : s.active_state === "failed" ? "crit" : s.active_state === "not-installed" ? "" : "warn";
        return h("tr", {},
          h("td", { class: "mono" }, s.name),
          h("td", {}, h("span", { class: `badge ${cls}` }, s.active_state), " ", h("span", { class: "muted" }, s.sub_state)),
          h("td", {}, s.unit_file_state),
          h("td", {}, s.description),
          h("td", { class: "nowrap" }, ...ACTIONS.map((a) => h("button", {
            class: `small ${a === "stop" || a === "disable" ? "danger" : "secondary"}`,
            disabled: s.active_state === "not-installed",
            onclick: async () => {
              if ((a === "stop" || a === "disable") && !confirm(`${a} ${s.name}?`)) return;
              await guard(api.post(dev.id, `/services/${encodeURIComponent(s.name)}/${a}`), `${s.name}: ${a}`);
              load();
            },
          }, a))),
        );
      })),
    ));
  };
  return poll(load, 5000);
}
