// SPDX-License-Identifier: LGPL-2.0-or-later
/* Exercise the compiled battery refresh with changing, counted sysfs reads. */
#include <math.h>
#include <glib.h>
#include "up-types.h"
#include "battery-types.inc"
#include "charge-mode.inc"

typedef struct {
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
        return 0;
}

/* Keep the actual rate, voltage, unit selection, sign and charge mode logic. */
#define UP_DEVICE_SUPPLY_BATTERY(d) (d)
#define UP_DEVICE_BATTERY(d) (d)
#define G_UDEV_DEVICE(d) (d)
#define UP_EXPORTED_DEVICE(d) (d)
#define up_device_get_native(d) (d)
#define g_udev_device_get_name(d) ((d)->name)
#define g_udev_device_get_sysfs_path(d) ((d)->name)
#define g_udev_device_has_sysfs_attr(d, k) (!g_str_equal(k, "energy_full") || (d)->energy)
#define g_udev_device_get_sysfs_attr_as_boolean_uncached(d, k) ((d)->present)
#define g_udev_device_get_sysfs_attr_as_double_uncached(d, k) read_meter(d, k)
#define g_udev_device_get_sysfs_attr_as_int_uncached(d, k) 0
#define g_udev_device_get_sysfs_attr(d, k) "USB"
#define g_udev_device_get_property(d, k) NULL
#define get_sysfs_attr_uncached(d, k) g_strdup(g_str_equal(k, "charge_type") ? "Fast" : "")
#define up_make_safe_string(v) (v)
#define up_convert_device_technology(v) ((void)(v), UP_DEVICE_TECHNOLOGY_UNKNOWN)
#define up_device_supply_battery_get_charge_control_limits(d, p) FALSE
#define up_device_battery_get_supported_charge_types(d, p, v) ((void)0)
#define up_device_supply_battery_is_charge_threshold_by_charge_type(d) FALSE
#define up_device_battery_update_info(d, p) ((d)->design = (p)->voltage_design)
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
        g_print("Battery refresh checks passed\n");
        return 0;
}
