// SPDX-License-Identifier: LGPL-2.0-or-later
/* Exercise the compiled battery refresh with changing, counted sysfs reads. */
#include <math.h>
#include <glib.h>
#include "up-types.h"
#include "battery-types.inc"
#include "charge-mode.inc"

typedef struct _Meter {
        struct _Meter *change_event;
        const char *path, *action, *subsystem, *kind, *supply, *installed, *synthetic;
        const char *cycles, *full, *rated;
        unsigned seqnum, info_reads, refs;
        gboolean skip_refresh;
        gint reported_cycles;
        double reported_full, reported_rated;
        const char *name;
        gboolean present, energy, shown_invalid_voltage_warning;
        gboolean ignore_system_percentage, charge_threshold_by_charge_type;
        UpDeviceState state;
        double voltage[2], current[2], maximum, minimum;
        unsigned voltage_reads, current_reads, average_reads, reports;
        double design;
        const char *mode;
        UpBatteryValues result;
} UpDevice, GUdevDevice, UpDeviceSupplyBattery, UpDeviceBattery;
typedef int UpRefreshReason;

static double read_meter(UpDevice *dev, const char *key)
{
        if (g_str_equal(key, "voltage_now")) {
                g_assert_cmpuint(dev->voltage_reads, <, 2);
                return dev->voltage[dev->voltage_reads++];
        }
        if (g_str_equal(key, "current_now")) {
                g_assert_cmpuint(dev->current_reads, <, 2);
                return dev->current[dev->current_reads++];
        }
        if (g_str_equal(key, "voltage_avg")) {
                ++dev->average_reads;
                return 3625000;
        }
        if (g_str_equal(key, "voltage_max_design"))
                return dev->maximum;
        if (g_str_equal(key, "voltage_min_design"))
                return dev->minimum;
        if (g_str_equal(key, "power_now"))
                return 5250000;
        if (g_str_equal(key, "charge_full") || g_str_equal(key, "charge_full_design")) {
                ++dev->info_reads;
                return g_str_equal(key, "charge_full") ? 8600000 : 8900000;
        }
        return 0;
}

static const char *event_property(UpDevice *ev, const char *key)
{
        if (g_str_equal(key, "POWER_SUPPLY_TYPE")) return ev->kind;
        if (g_str_equal(key, "POWER_SUPPLY_NAME")) return ev->supply;
        if (g_str_equal(key, "POWER_SUPPLY_PRESENT")) return ev->installed;
        if (g_str_equal(key, "POWER_SUPPLY_CYCLE_COUNT")) return ev->cycles;
        if (g_str_equal(key, "POWER_SUPPLY_CHARGE_FULL")) return ev->full;
        if (g_str_equal(key, "POWER_SUPPLY_CHARGE_FULL_DESIGN")) return ev->rated;
        if (g_str_equal(key, "SYNTH_UUID")) return ev->synthetic;
        return NULL;
}

#define UP_REFRESH_EVENT 1
#define UP_DEVICE(d) (d)
#undef g_object_ref
#undef g_object_unref
#define g_object_ref(d) ((d)->refs++)
#define g_object_unref(d) ((d)->refs--)
#define up_device_refresh_internal(d, r) (!(d)->skip_refresh && up_device_supply_battery_refresh(d, r))
#define g_udev_device_get_action(d) ((d)->action)
#define g_udev_device_get_seqnum(d) ((d)->seqnum)
#define g_udev_device_get_subsystem(d) ((d)->subsystem)

/* Keep the actual rate, voltage, unit selection, sign and charge mode logic. */
#define UP_DEVICE_SUPPLY_BATTERY(d) (d)
#define UP_DEVICE_BATTERY(d) (d)
#define G_UDEV_DEVICE(d) (d)
#define UP_EXPORTED_DEVICE(d) (d)
#define up_device_get_native(d) (d)
#define g_udev_device_get_name(d) ((d)->name)
#define g_udev_device_get_sysfs_path(d) ((d)->path)
#define g_udev_device_has_sysfs_attr(d, k) (!g_str_equal(k, "energy_full") || (d)->energy)
#define g_udev_device_get_sysfs_attr_as_boolean_uncached(d, k) ((d)->present)
#define g_udev_device_get_sysfs_attr_as_double_uncached(d, k) read_meter(d, k)
#define g_udev_device_get_sysfs_attr_as_int_uncached(d, k) ((d)->info_reads++, 45)
#define g_udev_device_get_sysfs_attr(d, k) "USB"
#define g_udev_device_get_property(d, k) event_property(d, k)
#define get_sysfs_attr_uncached(d, k) g_strdup(g_str_equal(k, "charge_type") ? "Fast" : "")
#define up_make_safe_string(v) (v)
#define up_convert_device_technology(v) ((void)(v), UP_DEVICE_TECHNOLOGY_UNKNOWN)
#define up_device_supply_battery_get_charge_control_limits(d, p) FALSE
#define up_device_battery_get_supported_charge_types(d, p, v) ((void)0)
#define up_device_supply_battery_is_charge_threshold_by_charge_type(d) FALSE
#define up_device_battery_update_info(d, p) do { \
        g_assert_null((d)->change_event); \
        (d)->design = (p)->voltage_design; \
        (d)->reported_cycles = (p)->charge_cycles; \
        (d)->reported_full = (p)->charge.full; \
        (d)->reported_rated = (p)->charge.design; \
} while (0)
#define up_device_supply_get_state(d) ((d)->state)
#define up_exported_device_set_uke_charge_mode(d, s) ((d)->mode = (s))
#define up_device_battery_report(d, p, why) ((void)(why), (d)->reports++, (d)->result = *(p))
#include "battery-refresh.inc"

static void check(UpDevice *d, unsigned voltages, unsigned currents,
                  double voltage, double rate, UpDeviceState state, const char *mode)
{
        d->voltage_reads = d->current_reads = d->average_reads = d->reports = 0;
        d->mode = NULL;
        g_assert_true(up_device_supply_battery_refresh(d, 0));
        g_assert_cmpuint(d->voltage_reads, ==, voltages);
        g_assert_cmpuint(d->current_reads, ==, currents);
        g_assert_cmpuint(d->reports, ==, d->present ? 1 : 0);
        g_assert_cmpstr(d->mode, ==, mode);
        if (d->present) {
                g_assert_cmpfloat(d->result.voltage, ==, voltage);
                g_assert_cmpfloat(d->result.energy.rate, ==, rate);
                g_assert_cmpint(d->result.state, ==, state);
        }
}

static void check_event(UpDevice *event, gboolean use)
{
        UpDevice d = {
                .name = "qcom-battmgr-bat", .path = "/test/battery", .present = TRUE,
                .state = UP_DEVICE_STATE_CHARGING,
                .voltage = { 3900000 }, .current = { -100000 },
        };

        g_assert_true(up_device_supply_battery_refresh_event(&d, event));
        g_assert_null(d.change_event);
        g_assert_cmpuint(d.refs, ==, 0);
        g_assert_cmpuint(d.info_reads, ==, use ? 0 : 3);
        g_assert_cmpint(d.reported_cycles, ==, use ? 42 : 45);
        g_assert_cmpfloat(d.reported_full, ==, use ? 8.8 : 8.6);
        g_assert_cmpfloat(d.reported_rated, ==, use ? 8.7 : 8.9);
        g_assert_cmpuint(d.voltage_reads, ==, 1);
        g_assert_cmpuint(d.current_reads, ==, 1);
        g_assert_cmpint(d.result.state, ==, UP_DEVICE_STATE_DISCHARGING);

        d.info_reads = 0;
        check(&d, 1, 1, 3.9, 0.1, UP_DEVICE_STATE_DISCHARGING, "discharging");
        g_assert_cmpuint(d.info_reads, ==, 3);
        g_assert_cmpint(d.reported_cycles, ==, 45);
}

static void check_events(void)
{
        UpDevice event = {
                .name = "qcom-battmgr-bat", .path = "/test/battery",
                .action = "change", .subsystem = "power_supply", .kind = "Battery",
                .supply = "qcom-battmgr-bat", .installed = "1", .seqnum = 42,
                .cycles = "42", .full = "8800000", .rated = "8700000",
        };
        UpDevice d = {
                .name = event.name, .path = event.path, .present = TRUE,
                .state = UP_DEVICE_STATE_CHARGING,
                .voltage = { 3900000 }, .current = { 200000 },
        };
        const char *invalid[] = { NULL, "", "-1", "+1", " 1", "1 ", "1.1", "1e4", "1x",
                                  "2147483648", "18446744073709551616" };

        check_event(&event, TRUE);
        check_event(NULL, FALSE);
#define REJECT(field, value) do { UpDevice bad = event; bad.field = (value); check_event(&bad, FALSE); } while (0)
        REJECT(name, "BAT0");
        REJECT(action, "add");
        REJECT(action, NULL);
        REJECT(subsystem, "input");
        REJECT(supply, "qcom-battmgr-usb");
        REJECT(kind, "USB");
        REJECT(kind, NULL);
        REJECT(supply, NULL);
        REJECT(installed, "0");
        REJECT(installed, NULL);
        REJECT(path, NULL);
        REJECT(path, "");
        REJECT(path, "/other");
        REJECT(synthetic, "0");
        REJECT(seqnum, 0);
        REJECT(full, "0");
        REJECT(rated, "0");
        for (guint i = 0; i < G_N_ELEMENTS(invalid); i++) {
                REJECT(cycles, invalid[i]);
                REJECT(full, invalid[i]);
                REJECT(rated, invalid[i]);
        }
#undef REJECT

        d.skip_refresh = TRUE;
        g_assert_false(up_device_supply_battery_refresh_event(&d, &event));
        g_assert_null(d.change_event);
        g_assert_cmpuint(d.refs, ==, 0);
        d.skip_refresh = FALSE;
        d.change_event = &event;
        check(&d, 1, 1, 3.9, 0.2, UP_DEVICE_STATE_CHARGING, "fast");
        g_assert_null(d.change_event);
        g_assert_cmpuint(d.refs, ==, 0);
        g_assert_cmpuint(d.info_reads, ==, 3);
        d.present = FALSE;
        g_assert_true(up_device_supply_battery_refresh_event(&d, &event));
        g_assert_null(d.change_event);
        g_assert_cmpuint(d.refs, ==, 0);
        d.present = TRUE;
        d.energy = TRUE;
        d.info_reads = d.voltage_reads = d.current_reads = 0;
        g_assert_true(up_device_supply_battery_refresh_event(&d, &event));
        g_assert_cmpuint(d.info_reads, ==, 1);
        g_assert_cmpint(d.reported_cycles, ==, 45);
        d.energy = FALSE;
        d.name = "BAT0";
        d.info_reads = d.voltage_reads = d.current_reads = 0;
        g_assert_true(up_device_supply_battery_refresh_event(&d, &event));
        g_assert_cmpuint(d.info_reads, ==, 3);
        d.name = event.name;
        d.info_reads = d.voltage_reads = d.current_reads = 0;
        event.cycles = "0";
        event.full = "8125000";
        g_assert_true(up_device_supply_battery_refresh_event(&d, &event));
        g_assert_cmpint(d.reported_cycles, ==, 0);
        g_assert_cmpfloat(d.reported_full, ==, 8.125);
        g_assert_cmpuint(d.info_reads, ==, 0);
        g_assert_cmpuint(d.refs, ==, 0);
        g_assert_null(d.change_event);
        g_print("Battery change event checks passed\n");
}

int main(void)
{
        UpDevice d = {
                .name = "qcom-battmgr-bat", .present = TRUE,
                .state = UP_DEVICE_STATE_CHARGING,
                .voltage = { 4000000, 4250000 }, .current = { 1500000, -250000 },
        };

        check(&d, 1, 1, 4, 1.5, UP_DEVICE_STATE_CHARGING, "fast");
        g_assert_cmpfloat(d.design, ==, 4);
        d.voltage[0] = 3750000;
        d.current[0] = -750000;
        d.current[1] = 2000000;
        check(&d, 1, 1, 3.75, 0.75, UP_DEVICE_STATE_DISCHARGING, "discharging");
        d.state = UP_DEVICE_STATE_FULLY_CHARGED;
        check(&d, 1, 1, 3.75, 0.75, UP_DEVICE_STATE_FULLY_CHARGED, "full");

        d.state = UP_DEVICE_STATE_CHARGING;
        d.name = "BAT0";
        check(&d, 2, 2, 4.25, 0.75, UP_DEVICE_STATE_CHARGING, NULL);
        d.name = "qcom-battmgr-bat";
        d.maximum = 4500000;
        check(&d, 1, 1, 3.75, 0.75, UP_DEVICE_STATE_DISCHARGING, "discharging");
        g_assert_cmpfloat(d.design, ==, 4.5);
        d.maximum = 0;
        d.minimum = 3500000;
        check(&d, 1, 1, 3.75, 0.75, UP_DEVICE_STATE_DISCHARGING, "discharging");
        g_assert_cmpfloat(d.design, ==, 3.5);
        d.minimum = 0;
        d.energy = TRUE;
        check(&d, 1, 1, 3.75, 5.25, UP_DEVICE_STATE_DISCHARGING, "discharging");
        d.state = UP_DEVICE_STATE_FULLY_CHARGED;
        check(&d, 1, 0, 3.75, 5.25, UP_DEVICE_STATE_FULLY_CHARGED, "full");

        d.energy = FALSE;
        d.state = UP_DEVICE_STATE_CHARGING;
        d.voltage[0] = d.current[0] = 0;
        d.current[1] = -500000;
        check(&d, 2, 2, 4.25, 0.5, UP_DEVICE_STATE_DISCHARGING, "discharging");
        g_assert_cmpfloat(d.design, ==, 5);
        d.voltage[0] = d.current[0] = NAN;
        d.voltage[1] = 0;
        check(&d, 2, 2, 3.625, 0.5, UP_DEVICE_STATE_DISCHARGING, "discharging");
        g_assert_cmpuint(d.average_reads, ==, 1);
        d.voltage[0] = d.voltage[1] = INFINITY;
        d.current[0] = NAN;
        d.current[1] = -INFINITY;
        check(&d, 2, 2, 3.625, 0, UP_DEVICE_STATE_CHARGING, "fast");
        g_assert_cmpfloat(d.design, ==, 5);
        d.state = UP_DEVICE_STATE_FULLY_CHARGED;
        check(&d, 2, 1, 3.625, 0, UP_DEVICE_STATE_FULLY_CHARGED, "full");
        d.present = FALSE;
        check(&d, 0, 0, 0, 0, UP_DEVICE_STATE_UNKNOWN, "");
        check_events();
        g_print("Battery refresh checks passed\n");
        return 0;
}
