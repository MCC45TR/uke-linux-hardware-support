// SPDX-License-Identifier: LGPL-2.0-or-later
#include <glib.h>
#include <glib/gstdio.h>
#include "up-types.h"

/* Emulate a coldplug where attributes are already exported but their
 * values cannot be read yet. The type string is available immediately. */
typedef const gchar GUdevDevice;
static gchar *up_device_supply_get_string(GUdevDevice *device, const char *attr)
{
        g_assert_cmpstr(attr, ==, "type");
        return g_strdup(device);
}
#include "supply-detection.inc"

static void expect_missing(const gchar *type, const gchar *path)
{
        g_test_expect_message(NULL, G_LOG_LEVEL_WARNING, "*");
        g_assert_cmpint(up_device_supply_guess_type(type, path), ==, UP_DEVICE_KIND_UNKNOWN);
        g_test_assert_expected_messages();
}

int main(int argc, char **argv)
{
        g_test_init(&argc, &argv, NULL);
        g_autofree gchar *dir = g_dir_make_tmp("supply-test-XXXXXX", NULL);
        g_assert_nonnull(dir);
        g_autofree gchar *online = g_build_filename(dir, "online", NULL);
        g_autofree gchar *usb = g_build_filename(dir, "usb_type", NULL);
        g_autofree gchar *tablet = g_build_filename(dir, "wacom_test", NULL);
        g_assert_cmpint(up_device_supply_guess_type("USB", tablet), ==, UP_DEVICE_KIND_TABLET);
        g_assert_cmpint(up_device_supply_guess_type("Mains", dir), ==, UP_DEVICE_KIND_LINE_POWER);
        g_assert_cmpint(up_device_supply_guess_type("Battery", dir), ==, UP_DEVICE_KIND_BATTERY);
        expect_missing("USB", dir);
        expect_missing("Wireless", dir);
        g_assert_true(g_file_set_contents(online, "", 0, NULL));
        expect_missing("USB", dir);
        g_assert_cmpint(up_device_supply_guess_type("Wireless", dir), ==, UP_DEVICE_KIND_LINE_POWER);
        g_assert_true(g_file_set_contents(usb, "", 0, NULL));
        g_assert_cmpint(up_device_supply_guess_type("USB", dir), ==, UP_DEVICE_KIND_LINE_POWER);
        g_assert_cmpint(g_remove(online), ==, 0);
        expect_missing("USB", dir);
        g_assert_cmpint(g_remove(usb), ==, 0);
        g_assert_cmpint(g_rmdir(dir), ==, 0);
        g_print("Supply classification checks passed\n");
        return 0;
}
