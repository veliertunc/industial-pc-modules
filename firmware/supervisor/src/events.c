#include "app.h"

K_MSGQ_DEFINE(evt_q, sizeof(struct app_event), 32, 4);

static const char *const names[] = {
	[EVT_BOOT] = "boot",           [EVT_DI] = "di",
	[EVT_DO] = "do",               [EVT_DO_FAULT] = "do_fault",
	[EVT_USB_FAULT] = "usb_fault", [EVT_USB_POWER] = "usb_power",
	[EVT_BTN_SHORT] = "btn_short", [EVT_BTN_LONG] = "btn_long",
	[EVT_VIN_LOW] = "vin_low",     [EVT_VIN_OK] = "vin_ok",
	[EVT_WDT_RESET] = "wdt_reset", [EVT_PSTATE] = "pstate",
	[EVT_OVERTEMP] = "overtemp",
};

void event_post(enum evt_kind kind, int ch, int32_t val)
{
	struct app_event e = {.kind = kind, .ch = (int8_t)ch, .val = val};

	/* Drop the oldest event rather than block a producer (ISR-safe with K_NO_WAIT). */
	while (k_msgq_put(&evt_q, &e, K_NO_WAIT) != 0) {
		struct app_event discard;

		(void)k_msgq_get(&evt_q, &discard, K_NO_WAIT);
	}
}

int event_get(struct app_event *evt, k_timeout_t timeout)
{
	return k_msgq_get(&evt_q, evt, timeout);
}

const char *event_name(enum evt_kind kind)
{
	return (kind < ARRAY_SIZE(names) && names[kind]) ? names[kind] : "unknown";
}
