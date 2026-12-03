/* Persistent configuration stored with the settings subsystem (NVS backend). */
#include <string.h>
#include <zephyr/logging/log.h>
#include <zephyr/settings/settings.h>

#include "app.h"

LOG_MODULE_REGISTER(cfg, LOG_LEVEL_INF);

#define CFG_VERSION 1

struct app_cfg g_cfg = {
	.version = CFG_VERSION,
	.auto_power_on = 1,
	.do_safe_mask = 0x00,
	.fan_present = 1,
	.wdt_timeout_s = 120,
	.vin_low_mv = 8500,
	.usb_default_mask = 0x0F,
};

static int cfg_handle_set(const char *name, size_t len, settings_read_cb read_cb, void *cb_arg)
{
	struct app_cfg tmp;

	if (strcmp(name, "cfg") != 0) {
		return -ENOENT;
	}
	if (len != sizeof(tmp)) {
		LOG_WRN("stored cfg size mismatch, using defaults");
		return 0;
	}
	if (read_cb(cb_arg, &tmp, sizeof(tmp)) == sizeof(tmp) && tmp.version == CFG_VERSION) {
		g_cfg = tmp;
	}
	return 0;
}

SETTINGS_STATIC_HANDLER_DEFINE(ipc, "ipc", NULL, cfg_handle_set, NULL, NULL);

int cfg_init(void)
{
	int rc = settings_subsys_init();

	if (rc) {
		LOG_ERR("settings init failed (%d)", rc);
		return rc;
	}
	return settings_load_subtree("ipc");
}

int cfg_save(void)
{
	return settings_save_one("ipc/cfg", &g_cfg, sizeof(g_cfg));
}

int cfg_set(const char *key, int32_t val)
{
	if (!strcmp(key, "auto_on")) {
		g_cfg.auto_power_on = val ? 1 : 0;
	} else if (!strcmp(key, "wdt_s")) {
		if (val < 0 || (val > 0 && val < 30) || val > 3600) {
			return -EINVAL;
		}
		g_cfg.wdt_timeout_s = (uint16_t)val;
	} else if (!strcmp(key, "do_safe")) {
		g_cfg.do_safe_mask = (uint8_t)(val & 0x0F);
	} else if (!strcmp(key, "vin_low_mv")) {
		if (val < 6000 || val > 30000) {
			return -EINVAL;
		}
		g_cfg.vin_low_mv = (uint16_t)val;
	} else if (!strcmp(key, "fan_present")) {
		g_cfg.fan_present = val ? 1 : 0;
	} else if (!strcmp(key, "usb_default")) {
		g_cfg.usb_default_mask = (uint8_t)(val & 0x0F);
	} else {
		return -ENOENT;
	}
	return 0;
}
