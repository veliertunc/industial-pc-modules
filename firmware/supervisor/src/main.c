/*
 * IPC supervisor - entry point.
 * Boot order: config -> IO (safe defaults) -> monitor -> power -> USB -> host link,
 * then confirm the MCUboot image once everything initialised (rollback otherwise).
 */
#include <zephyr/dfu/mcuboot.h>
#include <zephyr/drivers/watchdog.h>
#include <zephyr/logging/log.h>
#include <zephyr/usb/usb_device.h>

#include "app.h"

LOG_MODULE_REGISTER(main, LOG_LEVEL_INF);

static const struct device *const iwdg = DEVICE_DT_GET(DT_NODELABEL(iwdg));

int main(void)
{
	int wdt_ch = -1;
	int rc = 0;

	if (device_is_ready(iwdg)) {
		struct wdt_timeout_cfg cfg = {
			.window = {.min = 0, .max = 4000},
			.flags = WDT_FLAG_RESET_SOC,
		};

		wdt_ch = wdt_install_timeout(iwdg, &cfg);
		if (wdt_ch >= 0) {
			wdt_setup(iwdg, WDT_OPT_PAUSE_HALTED_BY_DBG);
		}
	}

	rc |= cfg_init();
	rc |= io_init();
	io_do_apply_mask(g_cfg.do_safe_mask);
	rc |= monitor_init();
	rc |= power_init();

	if (usb_enable(NULL)) {
		LOG_ERR("usb_enable failed");
		rc |= 1;
	}
	rc |= host_link_init();

	event_post(EVT_BOOT, -1, 0);
	LOG_INF("IPC supervisor %s up (rc=%d)", FW_VERSION, rc);

	if (rc == 0 && !boot_is_img_confirmed()) {
		if (boot_write_img_confirmed() == 0) {
			LOG_INF("image confirmed");
		}
	}

	while (1) {
		if (wdt_ch >= 0) {
			wdt_feed(iwdg, wdt_ch);
		}
		k_msleep(1000);
	}
	return 0;
}
