/*
 * IPC supervisor firmware - shared declarations.
 */
#pragma once

#include <stdbool.h>
#include <stdint.h>
#include <app_version.h>
#include <zephyr/kernel.h>

/* From ./VERSION; also stamped into the MCUboot image header by imgtool. */
#define FW_VERSION APP_VERSION_STRING

#define NUM_DI  8
#define NUM_DO  4
#define NUM_USB 4

/* ---------------------------------------------------------------- events */
enum evt_kind {
	EVT_BOOT,
	EVT_DI,
	EVT_DO,
	EVT_DO_FAULT,
	EVT_USB_FAULT,
	EVT_USB_POWER,
	EVT_BTN_SHORT,
	EVT_BTN_LONG,
	EVT_VIN_LOW,
	EVT_VIN_OK,
	EVT_WDT_RESET,
	EVT_PSTATE,
	EVT_OVERTEMP,
};

struct app_event {
	uint8_t kind;   /* enum evt_kind */
	int8_t ch;      /* channel/port or -1 */
	int32_t val;
};

void event_post(enum evt_kind kind, int ch, int32_t val);
int event_get(struct app_event *evt, k_timeout_t timeout);
const char *event_name(enum evt_kind kind);

/* ---------------------------------------------------------------- config */
struct app_cfg {
	uint8_t version;
	uint8_t auto_power_on;   /* press PWRBTN# automatically when VIN appears */
	uint8_t do_safe_mask;    /* DO state applied when host leaves S0 / watchdog fires */
	uint8_t fan_present;
	uint16_t wdt_timeout_s;  /* 0 = host watchdog disabled */
	uint16_t vin_low_mv;     /* power-fail threshold */
	uint8_t usb_default_mask;
	uint8_t reserved[3];
};

extern struct app_cfg g_cfg;
int cfg_init(void);
int cfg_save(void);
int cfg_set(const char *key, int32_t val);

/* ---------------------------------------------------------------- io */
int io_init(void);
uint8_t io_di_get(void);
uint8_t io_do_get(void);
int io_do_set(int ch, bool on);
void io_do_apply_mask(uint8_t mask);
uint8_t io_usb_en_get(void);
uint8_t io_usb_flt_get(void);
int io_usb_set(int port, bool on);
void io_led_set(bool on);

/* ---------------------------------------------------------------- power */
enum pstate { PS_UNKNOWN, PS_S5, PS_S3, PS_S0 };

int power_init(void);
enum pstate power_state(void);
const char *power_state_str(void);
void power_wdt_kick(void);
uint32_t power_uptime_s(void);

/* ---------------------------------------------------------------- monitor */
struct monitor_data {
	int32_t vin_mv;
	int32_t iin_ma;
	int16_t t_board_dc;  /* deci-degC */
	int16_t t_inlet_dc;
	uint32_t fan_rpm;
	uint8_t fan_duty;
	uint8_t bl_duty;
	char board_id[16];
};

int monitor_init(void);
void monitor_get(struct monitor_data *out);
void monitor_set_fan(int duty);       /* -1 = auto */
int monitor_set_backlight(int duty);  /* 0..100 */
bool monitor_vin_low(void);

/* ---------------------------------------------------------------- host link */
int host_link_init(void);
