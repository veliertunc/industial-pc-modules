import { open } from "@tauri-apps/plugin-dialog";
import { readCa } from "./util";
import { api, DeviceView } from "../api";
import { guard, h, toast } from "../ui";

function modal(title: string, ...content: (Node | null)[]) {
  const close = () => back.remove();
  const back = h("div", { class: "modal-back", onclick: (e: Event) => e.target === back && close() },
    h("div", { class: "modal" }, h("h2", {}, title), ...content));
  document.body.append(back);
  return close;
}

export function renderDeviceDialog(dev: DeviceView | null, onSaved: () => void, preset?: { name: string; address: string; port: number }) {
  const name = h("input", { value: dev?.name ?? preset?.name ?? "", placeholder: "Line 3 HMI" });
  const address = h("input", { value: dev?.address ?? preset?.address ?? "", placeholder: "192.168.250.21" });
  const port = h("input", { type: "number", value: String(dev?.port ?? preset?.port ?? 8443) });
  const token = h("input", { type: "password", placeholder: dev ? "(unchanged)" : "API token from provision.sh" });
  const insecure = h("input", { type: "checkbox", checked: dev?.insecure ?? false });
  let caPem: string | undefined;
  const caLabel = h("span", { class: "muted" }, dev?.has_ca ? "fleet CA configured" : "no CA selected");

  const close = modal(dev ? "Edit device" : "Add device",
    h("label", {}, "Name", name),
    h("label", {}, "Address (mgmt0 IP or hostname)", address),
    h("label", {}, "Port", port),
    h("label", {}, "API token", token),
    h("div", { class: "row" },
      h("button", {
        class: "secondary",
        onclick: async () => {
          const f = await open({ multiple: false, filters: [{ name: "PEM certificate", extensions: ["crt", "pem"] }] });
          if (typeof f === "string") {
            caPem = await readCa(f);
            caLabel.textContent = f;
          }
        },
      }, "Fleet CA certificate…"),
      caLabel,
    ),
    h("label", { class: "check" }, insecure, "Insecure (skip TLS verification – lab use only)"),
    h("div", { class: "row end" },
      dev ? h("button", {
        class: "danger",
        onclick: async () => {
          if (!confirm(`Remove ${dev.name}?`)) return;
          await guard(api.removeDevice(dev.id), "device removed");
          close();
          onSaved();
        },
      }, "Remove") : null,
      h("button", { class: "secondary", onclick: () => close() }, "Cancel"),
      h("button", {
        onclick: async () => {
          if (!dev && !token.value) return toast("token required", "error");
          const r = await guard(api.saveDevice({
            id: dev?.id, name: name.value, address: address.value, port: Number(port.value) || 8443,
            token: token.value, caPem, insecure: insecure.checked,
          }), "saved");
          if (r) {
            close();
            onSaved();
          }
        },
      }, "Save"),
    ),
  );
}

export async function renderDiscover(onSaved: () => void) {
  const list = h("div", { class: "muted" }, "Browsing _ipc-agent._tcp for 3 s…");
  const close = modal("Discover devices (mDNS)", list,
    h("div", { class: "row end" }, h("button", { class: "secondary", onclick: () => close() }, "Close")));
  const found = await guard(api.discover(3000));
  list.replaceChildren();
  if (!found || found.length === 0) {
    list.append("No devices answered. mDNS only works on the same L2 network as mgmt0.");
    return;
  }
  for (const d of found) {
    const addr = d.addresses.find((a) => !a.includes(":")) ?? d.addresses[0] ?? d.host;
    list.append(h("div", { class: "disc" },
      h("div", {}, h("b", {}, d.name), h("div", { class: "muted" }, `${d.host} · ${d.addresses.join(", ")} · ${d.port}`)),
      h("button", {
        onclick: () => {
          close();
          renderDeviceDialog(null, onSaved, { name: d.name, address: addr, port: d.port });
        },
      }, "Add"),
    ));
  }
}
