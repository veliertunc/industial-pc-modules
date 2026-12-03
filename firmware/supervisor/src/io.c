/*
 * Digital inputs (debounced), digital outputs, USB port power switches.
 * Sampled every 5 ms from a dedicated thread.
 */
#include <zephyr/drivers/gpio.h>
#include <zephyr/logging/log.h>

#include "app.h"

LOG_MODULE_REGISTER(io, LOG_LEVEL_INF);

#define USER DT_PATH(zephyr_user)
#define GSPEC(node, prop, idx) GPIO_DT_SPEC_GET_BY_IDX(node, prop, idx)

static const struct gpio_dt_spec di[NUM_DI] = {DT_FOREACH_PROP_ELEM_SEP(USER, di_gpios, GSPEC, (,))};
static const struct gpio_dt_spec dout[NUM_DO] = {DT_FOREACH_PROP_ELEM_SEP(USER, do_gpios, GSPEC, (,))};
static const struct gpio_dt_spec usb_en[NUM_USB] = {
	DT_FOREACH_PROP_ELEM_SEP(USER, usb_en_gpios, GSPEC, (,))};
static const struct gpio_dt_spec usb_flt[NUM_USB] = {
	DT_FOREACH_PROP_ELEM_SEP(USER, usb_flt_gpios, GSPEC, (,))};
static const struct gpio_dt_spec do_fault = GPIO_DT_SPEC_GET(USER, do_fault_gpios);
static const struct gpio_dt_spec led = GPIO_DT_SPEC_GET(USER, led_gpios);

#define SAMPLE_MS        5
#define DI_DEBOUNCE_N    4    /* 20 ms stable */
#define USB_FLT_FILTER_N 4    /* 20 ms asserted -> real fault (ignores inrush blips) */
#define USB_RETRY_MS     5000
#define USB_MAX_RETRIES  3

static atomic_t di_state;
static atomic_t do_state;
static atomic_t usb_en_state;
static atomic_t usb_flt_state;

struct usb_port_ctx {
	uint8_t flt_cnt;
	uint8_t retries;
	int64_t retry_at;
	bool latched;
};
static struct usb_port_ctx usb_ctx[NUM_USB];

static int cfg_all(const struct gpio_dt_spec *s, size_t n, gpio_flags_t flags)
{
	for (size_t i = 0; i < n; i++) {
		if (!gpio_is_ready_dt(&s[i])) {
			return -ENODEV;
		}
		int rc = gpio_pin_configure_dt(&s[i], flags);

		if (rc) {
			return rc;
		}
	}
	return 0;
}

int io_do_set(int ch, bool on)
{
	if (ch < 0 || ch >= NUM_DO) {
		return -EINVAL;
	}
	gpio_pin_set_dt(&dout[ch], on);
	if (on) {
		atomic_set_bit(&do_state, ch);
	} else {
		atomic_clear_bit(&do_state, ch);
	}
	event_post(EVT_DO, ch, on);
	return 0;
}

void io_do_apply_mask(uint8_t mask)
{
	for (int i = 0; i < NUM_DO; i++) {
		bool on = (mask >> i) & 1;

		if (atomic_test_bit(&do_state, i) != on) {
			io_do_set(i, on);
		}
	}
}

int io_usb_set(int port, bool on)
{
	if (port < 0 || port >= NUM_USB) {
		return -EINVAL;
	}
	gpio_pin_set_dt(&usb_en[port], on);
	if (on) {
		atomic_set_bit(&usb_en_state, port);
		usb_ctx[port].latched = false;
		usb_ctx[port].retries = 0;
	} else {
		atomic_clear_bit(&usb_en_state, port);
	}
	event_post(EVT_USB_POWER, port, on);
	return 0;
}

uint8_t io_di_get(void) { return (uint8_t)atomic_get(&di_state); }
uint8_t io_do_get(void) { return (uint8_t)atomic_get(&do_state); }
uint8_t io_usb_en_get(void) { return (uint8_t)atomic_get(&usb_en_state); }
uint8_t io_usb_flt_get(void) { return (uint8_t)atomic_get(&usb_flt_state); }
void io_led_set(bool on) { gpio_pin_set_dt(&led, on); }

static void usb_fault_step(int p, bool flt, int64_t now)
{
	struct usb_port_ctx *c = &usb_ctx[p];

	if (flt && atomic_test_bit(&usb_en_state, p)) {
		if (++c->flt_cnt == USB_FLT_FILTER_N) {
			atomic_set_bit(&usb_flt_state, p);
			gpio_pin_set_dt(&usb_en[p], 0);
			event_post(EVT_USB_FAULT, p, c->retries);
			if (++c->retries > USB_MAX_RETRIES) {
				c->latched = true; /* stays off until host re-enables */
				atomic_clear_bit(&usb_en_state, p);
				LOG_WRN("USB%d over-current latched off", p + 1);
			} else {
				c->retry_at = now + USB_RETRY_MS;
			}
		}
	} else if (!flt) {
		c->flt_cnt = 0;
		atomic_clear_bit(&usb_flt_state, p);
	}
	if (c->retry_at && now >= c->retry_at && !c->latched) {
		c->retry_at = 0;
		gpio_pin_set_dt(&usb_en[p], 1);
	}
}

static void io_thread(void *a, void *b, void *c)
{
	uint8_t cnt[NUM_DI] = {0};
	bool last_do_fault = false;

	while (1) {
		int64_t now = k_uptime_get();
		uint8_t cur = io_di_get();

		for (int i = 0; i < NUM_DI; i++) {
			bool raw = gpio_pin_get_dt(&di[i]) > 0;
			bool st = (cur >> i) & 1;

			if (raw != st) {
				if (++cnt[i] >= DI_DEBOUNCE_N) {
					cnt[i] = 0;
					if (raw) {
						atomic_set_bit(&di_state, i);
					} else {
						atomic_clear_bit(&di_state, i);
					}
					event_post(EVT_DI, i, raw);
				}
			} else {
				cnt[i] = 0;
			}
		}

		for (int p = 0; p < NUM_USB; p++) {
			usb_fault_step(p, gpio_pin_get_dt(&usb_flt[p]) > 0, now);
		}

		bool f = gpio_pin_get_dt(&do_fault) > 0;

		if (f != last_do_fault) {
			last_do_fault = f;
			if (f) {
				event_post(EVT_DO_FAULT, -1, io_do_get());
			}
		}
		k_msleep(SAMPLE_MS);
	}
}

K_THREAD_STACK_DEFINE(io_stack, 1024);
static struct k_thread io_tid;

int io_init(void)
{
	int rc = cfg_all(di, NUM_DI, GPIO_INPUT);

	rc = rc ?: cfg_all(dout, NUM_DO, GPIO_OUTPUT_INACTIVE);
	rc = rc ?: cfg_all(usb_en, NUM_USB, GPIO_OUTPUT_INACTIVE);
	rc = rc ?: cfg_all(usb_flt, NUM_USB, GPIO_INPUT);
	rc = rc ?: cfg_all(&do_fault, 1, GPIO_INPUT);
	rc = rc ?: cfg_all(&led, 1, GPIO_OUTPUT_INACTIVE);
	if (rc) {
		LOG_ERR("gpio init failed (%d)", rc);
		return rc;
	}
	k_thread_create(&io_tid, io_stack, K_THREAD_STACK_SIZEOF(io_stack), io_thread, NULL, NULL,
			NULL, K_PRIO_PREEMPT(4), 0, K_NO_WAIT);
	k_thread_name_set(&io_tid, "io");
	return 0;
}
