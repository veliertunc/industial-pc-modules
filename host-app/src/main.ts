import { api, DeviceView } from "./api";
import { clear, guard, h } from "./ui";
import { renderDeviceDialog, renderDiscover } from "./views/devices";
import { renderDashboard } from "./views/dashboard";
import { renderIo } from "./views/io";
import { renderLogs } from "./views/logs";
import { renderServices } from "./views/services";
import { renderUpdates } from "./views/updates";
import { renderChat } from "./views/chat";

type View = (root: HTMLElement, dev: DeviceView) => () => void;

const TABS: { id: string; label: string; view: View }[] = [
  { id: "dash", label: "Dashboard", view: renderDashboard },
  { id: "io", label: "I/O & Power", view: renderIo },
  { id: "logs", label: "Logs & Events", view: renderLogs },
  { id: "svc", label: "Services", view: renderServices },
  { id: "upd", label: "Updates", view: renderUpdates },
  { id: "ai", label: "AI Assistant", view: renderChat },
];

const state = {
  devices: [] as DeviceView[],
  selected: localStorage.getItem("selected") ?? "",
  tab: localStorage.getItem("tab") ?? "dash",
  teardown: () => {},
};

async function refreshDevices() {
  state.devices = (await guard(api.listDevices())) ?? [];
  if (!state.devices.some((d) => d.id === state.selected)) state.selected = state.devices[0]?.id ?? "";
  renderSidebar();
  renderContent();
}

function select(id: string) {
  state.selected = id;
  localStorage.setItem("selected", id);
  renderSidebar();
  renderContent();
}

function renderSidebar() {
  const sb = document.getElementById("sidebar")!;
  clear(sb);
  sb.append(
    h("div", { class: "brand" }, h("span", { class: "logo" }, "▣"), "IPC Fleet"),
    h("div", { class: "sb-actions" },
      h("button", { onclick: () => renderDeviceDialog(null, refreshDevices) }, "+ Add"),
      h("button", { class: "secondary", onclick: () => renderDiscover(refreshDevices) }, "Discover"),
    ),
    h("ul", { class: "devlist" },
      ...state.devices.map((d) =>
        h("li", { class: d.id === state.selected ? "active" : "", onclick: () => select(d.id) },
          h("div", { class: "dname" }, d.name),
          h("div", { class: "daddr" }, `${d.address}:${d.port}`, d.insecure ? h("span", { class: "badge warn" }, "insecure") : null),
        ),
      ),
    ),
  );
  if (state.devices.length === 0) {
    sb.append(h("p", { class: "muted pad" }, "No devices yet. Add one by IP or discover via mDNS on the management network."));
  }
}

function renderContent() {
  state.teardown();
  state.teardown = () => {};
  const main = document.getElementById("content")!;
  clear(main);
  const dev = state.devices.find((d) => d.id === state.selected);
  if (!dev) {
    main.append(h("div", { class: "empty" }, h("h2", {}, "No device selected")));
    return;
  }
  const body = h("section", { class: "tabbody" });
  main.append(
    h("header", { class: "devhead" },
      h("div", {}, h("h1", {}, dev.name), h("span", { class: "muted" }, `${dev.address}:${dev.port}`)),
      h("div", { class: "head-actions" },
        h("button", { class: "secondary", onclick: () => renderDeviceDialog(dev, refreshDevices) }, "Edit"),
      ),
    ),
    h("nav", { class: "tabs" },
      ...TABS.map((t) =>
        h("button", {
          class: t.id === state.tab ? "tab active" : "tab",
          onclick: () => {
            state.tab = t.id;
            localStorage.setItem("tab", t.id);
            renderContent();
          },
        }, t.label),
      ),
    ),
    body,
  );
  const tab = TABS.find((t) => t.id === state.tab) ?? TABS[0];
  state.teardown = tab.view(body, dev);
}

refreshDevices();
