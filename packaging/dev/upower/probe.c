/* SPDX-License-Identifier: GPL-2.0-or-later
 * Compare the installed-format cost, without depending on cursor internals.
 * Exit 10 means the stock history path still rewrites large files. */
#include <glib/gstdio.h>
#include <stdio.h>
#include "up-history.h"

static guint64
written (void)
{
	g_autofree char *data = NULL;
	g_assert_true (g_file_get_contents ("/proc/self/io", &data, NULL, NULL));
	const char *key = g_strstr_len (data, -1, "wchar: ");
	g_assert_nonnull (key);
	return g_ascii_strtoull (key + 7, NULL, 10);
}

int main (void)
{
	g_autofree char *dir = g_dir_make_tmp ("history-cost-XXXXXX", NULL);
	g_assert_nonnull (dir);
	g_setenv ("UPOWER_HISTORY_DIR", dir, TRUE);
	g_autofree char *path = g_build_filename (dir, "history-rate-probe.dat", NULL);
	g_autoptr(GString) samples = g_string_new ("");
	const guint now = g_get_real_time () / G_USEC_PER_SEC;
	for (int i = 50000; i; i--)
		g_string_append_printf (samples, "%u\t2.000\tdischarging\n", now - i);
	g_assert_true (g_file_set_contents (path, samples->str, samples->len, NULL));
	UpHistory *h = up_history_new ();
	up_history_set_directory (h, dir);
	g_assert_true (up_history_set_id (h, "probe"));
	g_assert_true (up_history_set_state (h, UP_DEVICE_STATE_DISCHARGING));
	g_assert_true (up_history_save_data (h));
	guint64 before = written ();
	for (int i = 1; i <= 3; i++) {
		g_assert_true (up_history_set_rate_data (h, i * 3));
		g_assert_true (up_history_save_data (h));
	}
	guint64 delta = written () - before;
	g_object_unref (h);
	g_autofree char *text = NULL;
	g_assert_true (g_file_get_contents (path, &text, NULL, NULL));
	g_assert_true (g_str_has_prefix (text, samples->str));
	g_assert_nonnull (strstr (text, "\t9.000\tdischarging\n"));
	g_print ("Three saves on %zu retained bytes wrote %" G_GUINT64_FORMAT " bytes\n",
		 samples->len, delta);
	g_autoptr(GDir) files = g_dir_open (dir, 0, NULL);
	const char *name;
	while ((name = g_dir_read_name (files))) {
		g_autofree char *file = g_build_filename (dir, name, NULL);
		g_assert_cmpint (g_remove (file), ==, 0);
	}
	g_assert_cmpint (g_rmdir (dir), ==, 0);
	return delta < 65536 ? 0 : 10;
}
