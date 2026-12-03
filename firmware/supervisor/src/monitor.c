/*
 * Board monitoring: INA238 (VIN/IIN), 2x TMP1075, fan PWM/tach with automatic curve,
 * backlight PWM, board-ID EEPROM.
 */
#include <string.h>
#include <zephyr/drivers/gpio.h>
#include <zephyr/drivers/i2c.h>
#include <zephyr/drivers/pwm.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/byteorder.h>

#include "app.h"

LOG_MODULE_REGISTER(monitor, LOG_LEVEL_INF);

#define USER DT_PATH(zephyr_user)

#define INA238_ADDR      0x40
#define INA238_VSHUNT    0x04  /* 5 uV/LSB (ADCRANGE=0), signed */
#define INA238_VBUS      0x05  /* 3.125 mV/LSB */
#define SHUNT_MICRO_OHM  5000  /* 5 mOhm */
#define TMP_BOARD_ADDR   0x48
#define TMP_INLET_ADDR   0x49
#define EEPROM_ADDR      0x50
#define OVERTEMP_DC      850   /* 85.0 C */
#define VIN_HYST_MV      500

static const struct device *const i2c = DEVICE_DT_GET(DT_NODELABEL(i2c1));
static const struct pwm_dt_spec fan_pwm = PWM_DT_SPEC_GET_BY_NAME(USER, fan);
static const struct pwm_dt_spec bl_pwm = PWM_DT_SPEC_GET_BY_NAME(USER, backlight);
static const struct gpio_dt_spec fan_tach = GPIO_DT_SPEC_GET(USER, fan_tach_gpios);
static const struct gpio_dt_spec bl_en = GPIO_DT_SPEC_GET(USER, bl_en_gpios);
static const struct gpio_dt_spec bl_sel = GPIO_DT_SPEC_GET(USER, bl_sel_gpios);

static K_MUTEX_DEFINE(lock);
static struct monitor_data data;
static int fan_override = -1;
static atomic_t tach_pulses;
static atomic_t vin_low;
static struct gpio_callback tach_cb;

static int rd16(uint8_t addr, uint8_t reg, uint16_t *out)
{
	uint8_t b[2];
	int rc = i2c_write_read(i2c, addr, &reg, 1, b, 2);

	if (!rc) {
		*out = sys_get_be16(b);
	}
	return rc;
}

static int16_t read_tmp1075_dc(uint8_t addr)
{
	uint16_t raw;

	if (rd16(addr, 0x00, &raw)) {
		return INT16_MIN;
	}
	/* 12-bit left-justified, 0.0625 C/LSB -> deci-C */
	return (int16_t)(((int16_t)raw >> 4) * 625 / 1000);
}

static void read_power(int32_t *mv, int32_t *ma)
{
	uint16_t vbus, vsh;

	if (rd16(INA238_ADDR, INA238_VBUS, &vbus) || rd16(INA238_ADDR, INA238_VSHUNT, &vsh)) {
		*mv = -1;
		*ma = -1;
		return;
	}
	*mv = (int32_t)((uint32_t)vbus * 3125U / 1000U);
	/* I[mA] = Vshunt[nV] / R[uOhm]; 1 LSB = 5000 nV */
	*ma = (int32_t)((int16_t)vsh) * 5000 / SHUNT_MICRO_OHM;
}

static void read_board_id(char *out, size_t len)
{
	uint8_t off = 0;

	memset(out, 0, len);
	if (i2c_write_read(i2c, EEPROM_ADDR, &off, 1, out, len - 1) || (uint8_t)out[0] == 0xFF) {
		strncpy(out, "unknown", len - 1);
	}
	for (size_t i = 0; i < len; i++) {
		if (out[i] != 0 && (out[i] < 0x20 || out[i] > 0x7e)) {
			out[i] = 0;
		}
	}
}

static void tach_isr(const struct device *dev, struct gpio_callback *cb, uint32_t pins)
{
	atomic_inc(&tach_pulses);
}

static uint8_t fan_curve(int16_t t_dc)
{
	if (t_dc == INT16_MIN) {
		return 100;  /* sensor failure -> full speed */
	}
	if (t_dc <= 400) {
		return 20;
	}
	if (t_dc >= 700) {
		return 100;
	}
	return (uint8_t)(20 + (t_dc - 400) * 80 / 300);
}

static void set_pwm_pct(const struct pwm_dt_spec *p, uint8_t pct)
{
	if (pwm_is_ready_dt(p)) {
		pwm_set_pulse_dt(p, (uint32_t)((uint64_t)p->period * pct / 100U));
	}
}

void monitor_set_fan(int duty)
{
	k_mutex_lock(&lock, K_FOREVER);
	fan_override = (duty < 0) ? -1 : MIN(duty, 100);
	k_mutex_unlock(&lock);
}

int monitor_set_backlight(int duty)
{
	if (duty < 0 || duty > 100) {
		return -EINVAL;
	}
	gpio_pin_set_dt(&bl_sel, 1);       /* MCU owns PWM from now on */
	gpio_pin_set_dt(&bl_en, duty > 0);
	set_pwm_pct(&bl_pwm, (uint8_t)duty);
	k_mutex_lock(&lock, K_FOREVER);
	data.bl_duty = (uint8_t)duty;
	k_mutex_unlock(&lock);
	return 0;
}

void monitor_get(struct monitor_data *out)
{
	k_mutex_lock(&lock, K_FOREVER);
	*out = data;
	k_mutex_unlock(&lock);
}

bool monitor_vin_low(void) { return atomic_get(&vin_low) != 0; }

static void monitor_thread(void *a, void *b, void *c)
{
	const int period_ms = 500;
	bool overtemp = false;

	while (1) {
		int32_t mv, ma;
		int16_t tb = read_tmp1075_dc(TMP_BOARD_ADDR);
		int16_t ti = read_tmp1075_dc(TMP_INLET_ADDR);

		read_power(&mv, &ma);

		if (mv >= 0) {
			if (!atomic_get(&vin_low) && mv < g_cfg.vin_low_mv) {
				atomic_set(&vin_low, 1);
			} else if (atomic_get(&vin_low) && mv > g_cfg.vin_low_mv + VIN_HYST_MV) {
				atomic_set(&vin_low, 0);
			}
		}

		int16_t tmax = MAX(tb, ti);

		if (!overtemp && tmax >= OVERTEMP_DC) {
			overtemp = true;
			event_post(EVT_OVERTEMP, -1, tmax);
		} else if (overtemp && tmax < OVERTEMP_DC - 50) {
			overtemp = false;
		}

		uint32_t pulses = (uint32_t)atomic_set(&tach_pulses, 0);

		k_mutex_lock(&lock, K_FOREVER);
		uint8_t duty = 0;

		if (g_cfg.fan_present) {
			duty = (fan_override >= 0) ? (uint8_t)fan_override : fan_curve(tmax);
		}
		data.vin_mv = mv;
		data.iin_ma = ma;
		data.t_board_dc = tb;
		data.t_inlet_dc = ti;
		data.fan_duty = duty;
		/* 2 pulses per revolution */
		data.fan_rpm = pulses * (60000U / period_ms) / 2U;
		k_mutex_unlock(&lock);

		set_pwm_pct(&fan_pwm, duty);
		k_msleep(period_ms);
	}
}

K_THREAD_STACK_DEFINE(mon_stack, 1536);
static struct k_thread mon_tid;

int monitor_init(void)
{
	if (!device_is_ready(i2c)) {
		LOG_ERR("i2c not ready");
		return -ENODEV;
	}
	gpio_pin_configure_dt(&bl_en, GPIO_OUTPUT_INACTIVE);
	gpio_pin_configure_dt(&bl_sel, GPIO_OUTPUT_INACTIVE); /* module PWM by default */
	gpio_pin_configure_dt(&fan_tach, GPIO_INPUT);
	gpio_pin_interrupt_configure_dt(&fan_tach, GPIO_INT_EDGE_TO_ACTIVE);
	gpio_init_callback(&tach_cb, tach_isr, BIT(fan_tach.pin));
	gpio_add_callback(fan_tach.port, &tach_cb);
	/* Backlight enable follows module eDP_BKLT_EN through the AND gate until overridden */
	gpio_pin_set_dt(&bl_en, 1);
	data.bl_duty = 100;

	read_board_id(data.board_id, sizeof(data.board_id));
	LOG_INF("board id: %s", data.board_id);

	k_thread_create(&mon_tid, mon_stack, K_THREAD_STACK_SIZEOF(mon_stack), monitor_thread, NULL,
			NULL, NULL, K_PRIO_PREEMPT(6), 0, K_NO_WAIT);
	k_thread_name_set(&mon_tid, "monitor");
	return 0;
}
