/*
 * Module power sequencing, front button handling and host watchdog.
 *
 *  - VIN_PWR (12V_MAIN) and carrier main rails follow SUS_S3# (ATX-style, COM-HPC).
 *  - auto_power_on: pulse PWRBTN# once VIN is good and the module sits in S5.
 *  - Front button: short press -> PWRBTN# pulse (ACPI), >= 4 s -> forced off (hold 6 s).
 *  - Host watchdog: armed by the first wdt_kick in S0; on timeout pulse SYS_RESET#.
 *  - Leaving S0 or watchdog reset -> digital outputs go to cfg.do_safe_mask.
 */
#include <zephyr/drivers/gpio.h>
#include <zephyr/logging/log.h>

#include "app.h"

LOG_MODULE_REGISTER(power, LOG_LEVEL_INF);

#define USER DT_PATH(zephyr_user)
static const struct gpio_dt_spec pwrbtn = GPIO_DT_SPEC_GET(USER, pwrbtn_gpios);
static const struct gpio_dt_spec sysrst = GPIO_DT_SPEC_GET(USER, sysrst_gpios);
static const struct gpio_dt_spec sus_s3 = GPIO_DT_SPEC_GET(USER, sus_s3_gpios);
static const struct gpio_dt_spec sus_s5 = GPIO_DT_SPEC_GET(USER, sus_s5_gpios);
static const struct gpio_dt_spec front_btn = GPIO_DT_SPEC_GET(USER, front_btn_gpios);
static const struct gpio_dt_spec rail12_en = GPIO_DT_SPEC_GET(USER, rail12_en_gpios);
static const struct gpio_dt_spec pg12 = GPIO_DT_SPEC_GET(USER, pg12_gpios);

#define TICK_MS            10
#define PWRBTN_PULSE_MS    200
#define FORCE_OFF_HOLD_MS  6000
#define LONG_PRESS_MS      4000
#define RESET_PULSE_MS     100
#define AUTO_ON_DELAY_MS   2000
#define WDT_BOOT_GRACE_MS  300000 /* first kick must arrive within 5 min of S0 if armed before */

static atomic_t cur_state = ATOMIC_INIT(PS_UNKNOWN);
static atomic_t wdt_last_kick_ms;
static atomic_t wdt_armed;

enum pstate power_state(void) { return (enum pstate)atomic_get(&cur_state); }

const char *power_state_str(void)
{
	switch (power_state()) {
	case PS_S0: return "S0";
	case PS_S3: return "S3";
	case PS_S5: return "S5";
	default: return "unknown";
	}
}

uint32_t power_uptime_s(void) { return (uint32_t)(k_uptime_get() / 1000); }

void power_wdt_kick(void)
{
	atomic_set(&wdt_last_kick_ms, (atomic_val_t)k_uptime_get_32());
	atomic_set(&wdt_armed, 1);
}

static void pulse(const struct gpio_dt_spec *g, int ms)
{
	gpio_pin_set_dt(g, 1);
	k_msleep(ms);
	gpio_pin_set_dt(g, 0);
}

static enum pstate read_state(void)
{
	bool s5 = gpio_pin_get_dt(&sus_s5) > 0; /* asserted (low) = in S5 */
	bool s3 = gpio_pin_get_dt(&sus_s3) > 0; /* asserted (low) = in S3 or S5 */

	if (s5) {
		return PS_S5;
	}
	return s3 ? PS_S3 : PS_S0;
}

static void power_thread(void *a, void *b, void *c)
{
	int64_t btn_down_at = -1;
	bool long_fired = false;
	int64_t s5_since = k_uptime_get();
	bool auto_on_done = false;
	bool vin_low_reported = false;
	uint32_t led_div = 0;

	while (1) {
		int64_t now = k_uptime_get();
		enum pstate st = read_state();
		enum pstate prev = power_state();

		/* --- state transitions ------------------------------------------------------ */
		if (st != prev) {
			atomic_set(&cur_state, st);
			event_post(EVT_PSTATE, -1, st);
			LOG_INF("module state -> %s", power_state_str());
			if (st == PS_S0) {
				gpio_pin_set_dt(&rail12_en, 1);
				atomic_set(&wdt_armed, 0);
				atomic_set(&wdt_last_kick_ms, (atomic_val_t)k_uptime_get_32());
				for (int p = 0; p < NUM_USB; p++) {
					io_usb_set(p, (g_cfg.usb_default_mask >> p) & 1);
				}
			} else {
				io_do_apply_mask(g_cfg.do_safe_mask);
				for (int p = 0; p < NUM_USB; p++) {
					if (io_usb_en_get() & BIT(p)) {
						io_usb_set(p, false);
					}
				}
				if (st == PS_S5) {
					gpio_pin_set_dt(&rail12_en, 0);
					s5_since = now;
				}
			}
		}

		/* --- automatic power-on (AT mode) ------------------------------------------- */
		if (st == PS_S5 && g_cfg.auto_power_on && !auto_on_done && !monitor_vin_low() &&
		    now - s5_since > AUTO_ON_DELAY_MS) {
			LOG_INF("auto power-on");
			pulse(&pwrbtn, PWRBTN_PULSE_MS);
			auto_on_done = true;
		}

		/* --- power fail ------------------------------------------------------------- */
		bool low = monitor_vin_low();

		if (low && !vin_low_reported) {
			vin_low_reported = true;
			event_post(EVT_VIN_LOW, -1, 0);
		} else if (!low && vin_low_reported) {
			vin_low_reported = false;
			event_post(EVT_VIN_OK, -1, 0);
		}

		/* --- front button ----------------------------------------------------------- */
		bool pressed = gpio_pin_get_dt(&front_btn) > 0;

		if (pressed && btn_down_at < 0) {
			btn_down_at = now;
			long_fired = false;
		} else if (pressed && !long_fired && now - btn_down_at >= LONG_PRESS_MS) {
			long_fired = true;
			event_post(EVT_BTN_LONG, -1, 0);
			LOG_WRN("forced power-off");
			gpio_pin_set_dt(&pwrbtn, 1);
			k_msleep(FORCE_OFF_HOLD_MS);
			gpio_pin_set_dt(&pwrbtn, 0);
		} else if (!pressed && btn_down_at >= 0) {
			if (!long_fired && now - btn_down_at > 50) {
				event_post(EVT_BTN_SHORT, -1, 0);
				/* In S0 the host daemon performs an orderly shutdown on btn_short;
				 * in S5/S3 the press wakes the module. */
				if (st != PS_S0) {
					pulse(&pwrbtn, PWRBTN_PULSE_MS);
				}
			}
			btn_down_at = -1;
		}

		/* --- host watchdog ---------------------------------------------------------- */
		if (st == PS_S0 && g_cfg.wdt_timeout_s && atomic_get(&wdt_armed)) {
			uint32_t age = k_uptime_get_32() - (uint32_t)atomic_get(&wdt_last_kick_ms);

			if (age > g_cfg.wdt_timeout_s * 1000U) {
				LOG_ERR("host watchdog expired (%u ms) -> SYS_RESET#", age);
				event_post(EVT_WDT_RESET, -1, (int32_t)(age / 1000));
				io_do_apply_mask(g_cfg.do_safe_mask);
				pulse(&sysrst, RESET_PULSE_MS);
				atomic_set(&wdt_armed, 0);
				atomic_set(&wdt_last_kick_ms, (atomic_val_t)k_uptime_get_32());
			}
		}

		/* --- status LED: solid in S0, slow blink in standby, fast blink on power fail - */
		led_div++;
		if (low) {
			io_led_set((led_div / 10) & 1);
		} else if (st == PS_S0) {
			io_led_set(gpio_pin_get_dt(&pg12) > 0);
		} else {
			io_led_set((led_div % 100) < 5);
		}

		k_msleep(TICK_MS);
	}
}

K_THREAD_STACK_DEFINE(power_stack, 1536);
static struct k_thread power_tid;

int power_init(void)
{
	const struct {
		const struct gpio_dt_spec *g;
		gpio_flags_t f;
	} pins[] = {
		{&pwrbtn, GPIO_OUTPUT_INACTIVE}, {&sysrst, GPIO_OUTPUT_INACTIVE},
		{&sus_s3, GPIO_INPUT},           {&sus_s5, GPIO_INPUT},
		{&front_btn, GPIO_INPUT},        {&rail12_en, GPIO_OUTPUT_INACTIVE},
		{&pg12, GPIO_INPUT},
	};

	for (size_t i = 0; i < ARRAY_SIZE(pins); i++) {
		if (!gpio_is_ready_dt(pins[i].g) || gpio_pin_configure_dt(pins[i].g, pins[i].f)) {
			LOG_ERR("power gpio %u init failed", (unsigned)i);
			return -ENODEV;
		}
	}
	/* If the module is already running (MCU-only reset), keep rails on. */
	if (read_state() != PS_S5) {
		gpio_pin_set_dt(&rail12_en, 1);
	}
	k_thread_create(&power_tid, power_stack, K_THREAD_STACK_SIZEOF(power_stack), power_thread,
			NULL, NULL, NULL, K_PRIO_PREEMPT(3), 0, K_NO_WAIT);
	k_thread_name_set(&power_tid, "power");
	return 0;
}
