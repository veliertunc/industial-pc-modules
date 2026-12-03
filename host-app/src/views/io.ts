import { api, DeviceView, IoStatus } from "../api";
import { errMsg, guard, h, poll } from "../ui";

export function renderIo(root: HTMLElement, dev: DeviceView) {
  const status = h("div", { class: "io-status" });
  const di = h("div", { class: "io-row" });
  const dout = h("div", { class: "io-row" });
  const usb = h("div", { class: "io-row" });
  const fanAuto = h("input", { type: "checkbox", checked: true });
  const fan = h("input", { type: "range", min: "0", max: "100", value: "50", disabled: true });
  const bl = h("input", { type: "range", min: "0", max: "100", value: "100" });
  let latest: IoStatus | null = null;

  root.append(
    status,
    h("div", { class: "panel" }, h("h3", {}, "Digital inputs (24 V, isolated)"), di),
    h("div", { class: "panel" }, h("h3", {}, "Digital outputs (24 V high-side, 0.5 A)"),
      h("p", { class: "muted" }, "Outputs return to the configured safe state if the host leaves S0 or the watchdog fires."), dout),
    h("div", { class: "panel" }, h("h3", {}, "USB ports (per-port power switch)"), usb),
    h("div", { class: "panel two-col" },
      h("div", {}, h("h3", {}, "Fan"),
        h("label", { class: "check" }, fanAuto, "Automatic curve"),
        fan,
        h("button", {
          class: "secondary",
          onclick: () => guard(api.post(dev.id, "/io/fan", { duty: fanAuto.checked ? -1 : Number(fan.value) }), "fan updated"),
        }, "Apply")),
      h("div", {}, h("h3", {}, "Backlight"), bl,
        h("button", { class: "secondary", onclick: () => guard(api.post(dev.id, "/io/backlight", { duty: Number(bl.value) }), "backlight set") }, "Apply")),
    ),
  );
  fanAuto.addEventListener("change", () => (fan.disabled = fanAuto.checked));

  const draw = () => {
    const t = latest?.telemetry;
    status.replaceChildren(...[
      h("span", { class: `badge ${latest?.connected ? "ok" : "crit"}` }, latest?.connected ? "supervisor online" : "supervisor offline"),
      t ? h("span", {}, `State ${t.pstate} · VIN ${(t.vin_mv / 1000).toFixed(2)} V · ${(t.iin_ma / 1000).toFixed(2)} A · watchdog ${t.wdt_s ? t.wdt_s + " s" : "off"} · MCU up ${Math.floor(t.uptime_s / 60)} min`) : null,
      latest?.fw ? h("span", { class: "muted" }, `FW ${latest.fw} · ${latest.board ?? ""}`) : null,
    ].filter((x): x is HTMLSpanElement => x !== null));
    if (!t) return;
    di.replaceChildren(...Array.from({ length: 8 }, (_, i) =>
      h("div", { class: "io" }, h("div", { class: `led ${(t.di >> i) & 1 ? "on" : ""}` }), `DI${i}`)));
    dout.replaceChildren(...Array.from({ length: 4 }, (_, i) => {
      const on = ((t.do >> i) & 1) === 1;
      return h("div", { class: "io" },
        h("div", { class: `led out ${on ? "on" : ""}` }), `DO${i}`,
        h("button", {
          class: on ? "danger small" : "small",
          onclick: async () => {
            if (!confirm(`Switch DO${i} ${on ? "OFF" : "ON"}? This drives a field output.`)) return;
            await guard(api.post(dev.id, "/io/do", { ch: i, value: !on }));
            refresh();
          },
        }, on ? "Turn off" : "Turn on"));
    }));
    usb.replaceChildren(...Array.from({ length: 4 }, (_, i) => {
      const on = ((t.usb_en >> i) & 1) === 1;
      const flt = ((t.usb_flt >> i) & 1) === 1;
      return h("div", { class: "io" },
        h("div", { class: `led ${flt ? "fault" : on ? "on" : ""}` }), `USB${i + 1}`, flt ? h("span", { class: "badge crit" }, "over-current") : null,
        h("button", {
          class: "small secondary",
          onclick: async () => {
            await guard(api.post(dev.id, "/io/usb", { port: i, on: !on }));
            refresh();
          },
        }, on ? "Power off" : "Power on"));
    }));
  };

  const refresh = async () => {
    try {
      latest = await api.get<IoStatus>(dev.id, "/io");
    } catch (e) {
      latest = null;
      status.replaceChildren(h("span", { class: "badge crit" }, errMsg(e)));
      return;
    }
    draw();
  };
  return poll(refresh, 2000);
}
