/*
 * Host link over USB CDC-ACM #0: newline-delimited JSON (see docs/protocol.md).
 *   RX: interrupt-driven into a ring buffer, parsed in the link thread.
 *   TX: 1 Hz telemetry, events as they occur, command responses.
 */
#include <stdio.h>
#include <string.h>
#include <zephyr/data/json.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/ring_buffer.h>

#include "app.h"

LOG_MODULE_REGISTER(host_link, LOG_LEVEL_INF);

#define LINE_MAX       256
#define TELEMETRY_MS   1000

static const struct device *const uart = DEVICE_DT_GET(DT_NODELABEL(cdc_acm_uart0));

RING_BUF_DECLARE(rx_rb, 512);
static K_SEM_DEFINE(rx_sem, 0, 1);
static K_MUTEX_DEFINE(tx_lock);

struct host_cmd {
	const char *cmd;
	const char *key;
	int32_t id;
	int32_t ch;
	int32_t val;
	int32_t port;
	int32_t duty;
};

static const struct json_obj_descr cmd_descr[] = {
	JSON_OBJ_DESCR_PRIM(struct host_cmd, cmd, JSON_TOK_STRING),
	JSON_OBJ_DESCR_PRIM(struct host_cmd, key, JSON_TOK_STRING),
	JSON_OBJ_DESCR_PRIM(struct host_cmd, id, JSON_TOK_NUMBER),
	JSON_OBJ_DESCR_PRIM(struct host_cmd, ch, JSON_TOK_NUMBER),
	JSON_OBJ_DESCR_PRIM(struct host_cmd, val, JSON_TOK_NUMBER),
	JSON_OBJ_DESCR_PRIM(struct host_cmd, port, JSON_TOK_NUMBER),
	JSON_OBJ_DESCR_PRIM(struct host_cmd, duty, JSON_TOK_NUMBER),
};
enum { F_CMD = BIT(0), F_KEY = BIT(1), F_ID = BIT(2), F_CH = BIT(3), F_VAL = BIT(4),
       F_PORT = BIT(5), F_DUTY = BIT(6) };

static void uart_isr(const struct device *dev, void *user_data)
{
	while (uart_irq_update(dev) && uart_irq_is_pending(dev)) {
		if (uart_irq_rx_ready(dev)) {
			uint8_t buf[64];
			int n = uart_fifo_read(dev, buf, sizeof(buf));

			if (n > 0) {
				ring_buf_put(&rx_rb, buf, n);
				k_sem_give(&rx_sem);
			}
		}
	}
}

static void send_line(const char *s, int len)
{
	k_mutex_lock(&tx_lock, K_FOREVER);
	for (int i = 0; i < len; i++) {
		uart_poll_out(uart, s[i]);
	}
	uart_poll_out(uart, '\n');
	k_mutex_unlock(&tx_lock);
}

static void send_rsp(int32_t id, int rc, const char *extra)
{
	char out[160];
	int n;

	if (rc == 0) {
		n = snprintf(out, sizeof(out), "{\"t\":\"rsp\",\"id\":%d,\"ok\":1%s%s}", id,
			     extra ? "," : "", extra ? extra : "");
	} else {
		n = snprintf(out, sizeof(out), "{\"t\":\"rsp\",\"id\":%d,\"ok\":0,\"err\":\"%s\"}", id,
			     rc == -EINVAL ? "bad_arg" : rc == -ENOENT ? "unknown" : "failed");
	}
	send_line(out, MIN(n, (int)sizeof(out) - 1));
}

static void send_telemetry(void)
{
	struct monitor_data m;
	char out[LINE_MAX];

	monitor_get(&m);
	int n = snprintf(out, sizeof(out),
			 "{\"t\":\"tel\",\"vin_mv\":%d,\"iin_ma\":%d,\"t_board_dc\":%d,\"t_inlet_dc\":%d,"
			 "\"fan_rpm\":%u,\"fan_duty\":%u,\"bl_duty\":%u,\"di\":%u,\"do\":%u,\"usb_en\":%u,"
			 "\"usb_flt\":%u,\"pstate\":\"%s\",\"wdt_s\":%u,\"uptime_s\":%u}",
			 m.vin_mv, m.iin_ma, m.t_board_dc, m.t_inlet_dc, m.fan_rpm, m.fan_duty,
			 m.bl_duty, io_di_get(), io_do_get(), io_usb_en_get(), io_usb_flt_get(),
			 power_state_str(), g_cfg.wdt_timeout_s, power_uptime_s());
	send_line(out, MIN(n, (int)sizeof(out) - 1));
}

static void send_event(const struct app_event *e)
{
	char out[96];
	int n = snprintf(out, sizeof(out), "{\"t\":\"evt\",\"kind\":\"%s\",\"ch\":%d,\"val\":%d}",
			 event_name(e->kind), e->ch, e->val);

	send_line(out, MIN(n, (int)sizeof(out) - 1));
}

static void handle_line(char *line, size_t len)
{
	struct host_cmd c = {0};
	int64_t f = json_obj_parse(line, len, cmd_descr, ARRAY_SIZE(cmd_descr), &c);
	int rc = 0;
	char extra[96];

	if (f < 0 || !(f & F_CMD)) {
		send_rsp((f > 0 && (f & F_ID)) ? c.id : -1, -EINVAL, NULL);
		return;
	}

	if (!strcmp(c.cmd, "wdt_kick")) {
		power_wdt_kick();
		send_rsp(c.id, 0, NULL);
	} else if (!strcmp(c.cmd, "status")) {
		send_rsp(c.id, 0, NULL);
		send_telemetry();
	} else if (!strcmp(c.cmd, "version")) {
		struct monitor_data m;

		monitor_get(&m);
		snprintf(extra, sizeof(extra), "\"fw\":\"%s\",\"board\":\"%s\"", FW_VERSION, m.board_id);
		send_rsp(c.id, 0, extra);
	} else if (!strcmp(c.cmd, "set_do")) {
		rc = ((f & F_CH) && (f & F_VAL)) ? io_do_set(c.ch, c.val != 0) : -EINVAL;
		send_rsp(c.id, rc, NULL);
	} else if (!strcmp(c.cmd, "usb_power")) {
		rc = ((f & F_PORT) && (f & F_VAL)) ? io_usb_set(c.port, c.val != 0) : -EINVAL;
		send_rsp(c.id, rc, NULL);
	} else if (!strcmp(c.cmd, "fan")) {
		if (f & F_DUTY) {
			monitor_set_fan(c.duty);
		} else {
			rc = -EINVAL;
		}
		send_rsp(c.id, rc, NULL);
	} else if (!strcmp(c.cmd, "backlight")) {
		rc = (f & F_DUTY) ? monitor_set_backlight(c.duty) : -EINVAL;
		send_rsp(c.id, rc, NULL);
	} else if (!strcmp(c.cmd, "cfg_set")) {
		rc = ((f & F_KEY) && (f & F_VAL)) ? cfg_set(c.key, c.val) : -EINVAL;
		send_rsp(c.id, rc, NULL);
	} else if (!strcmp(c.cmd, "cfg_save")) {
		send_rsp(c.id, cfg_save(), NULL);
	} else {
		send_rsp(c.id, -ENOENT, NULL);
	}
}

static void link_thread(void *a, void *b, void *c)
{
	static char line[LINE_MAX];
	size_t len = 0;
	int64_t next_tel = k_uptime_get();
	struct app_event e;

	while (1) {
		/* Wait for RX data or until the next telemetry slot. */
		int64_t wait = next_tel - k_uptime_get();

		(void)k_sem_take(&rx_sem, K_MSEC(MAX(wait, 0) > 50 ? 50 : MAX(wait, 0)));

		uint8_t ch;

		while (ring_buf_get(&rx_rb, &ch, 1) == 1) {
			if (ch == '\n' || ch == '\r') {
				if (len > 0) {
					line[len] = '\0';
					handle_line(line, len);
					len = 0;
				}
			} else if (len < sizeof(line) - 1) {
				line[len++] = (char)ch;
			} else {
				len = 0; /* overlong line: drop */
			}
		}

		while (event_get(&e, K_NO_WAIT) == 0) {
			send_event(&e);
		}

		if (k_uptime_get() >= next_tel) {
			next_tel += TELEMETRY_MS;
			send_telemetry();
		}
	}
}

K_THREAD_STACK_DEFINE(link_stack, 2048);
static struct k_thread link_tid;

int host_link_init(void)
{
	if (!device_is_ready(uart)) {
		LOG_ERR("CDC-ACM #0 not ready");
		return -ENODEV;
	}
	uart_irq_callback_user_data_set(uart, uart_isr, NULL);
	uart_irq_rx_enable(uart);
	k_thread_create(&link_tid, link_stack, K_THREAD_STACK_SIZEOF(link_stack), link_thread, NULL,
			NULL, NULL, K_PRIO_PREEMPT(5), 0, K_NO_WAIT);
	k_thread_name_set(&link_tid, "host_link");
	return 0;
}
