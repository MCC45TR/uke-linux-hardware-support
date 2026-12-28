/* SPDX-License-Identifier: GPL-2.0-or-later */
#include <unistd.h>
#include <errno.h>
#include <glib/gstdio.h>
static int fault;
static ssize_t
test_write (int fd, const void *buf, size_t len)
{
	if (fault == 1) {
		fault++;
		errno = EINTR;
		return -1;
	}
	if (fault == 2) {
		fault++;
		return write (fd, buf, 2);
	}
	if (fault == 3) {
		errno = ENOSPC;
		return -1;
	}
	return write (fd, buf, len);
}
#define write test_write
#include "up-history.c"
#undef write

static struct stat
metadata (const char *path)
{
	struct stat st;
	g_assert_cmpint (stat (path, &st), ==, 0);
	return st;
}

static UpHistory *
load (const char *dir)
{
	UpHistory *h = up_history_new ();
	up_history_set_directory (h, dir);
	g_assert_true (up_history_set_id (h, "probe"));
	g_assert_true (up_history_set_state (h, UP_DEVICE_STATE_DISCHARGING));
	return h;
}

static void
check_rows (const char *path, guint count)
{
	g_autofree char *text = NULL;
	g_assert_true (g_file_get_contents (path, &text, NULL, NULL));
	guint seen = 0, fields = 1;
	for (char *p = text; *p; p++) {
		if (*p == '\t')
			fields++;
		if (*p == '\n') {
			g_assert_cmpuint (fields, ==, 3);
			fields = 1;
			seen++;
		}
	}
	g_assert_cmpuint (seen, ==, count);
	g_assert_true (g_str_has_suffix (text, "\n"));
}

/* Check every saved row against the installed library's text format. */
static void
check_file (const char *path, GPtrArray *items)
{
	g_autofree char *text = NULL;
	g_autoptr(GString) expected = g_string_new (NULL);
	gsize size = 0;
	g_assert_nonnull (items);
	for (guint i = 0; i < items->len; i++) {
		UpHistoryItem *item = g_ptr_array_index (items, i);
		g_assert_true (UP_IS_HISTORY_ITEM (item));
		g_autofree char *line = up_history_item_to_string (item);
		g_string_append (expected, line);
		g_string_append_c (expected, '\n');
	}
	g_assert_true (g_file_get_contents (path, &text, &size, NULL));
	g_assert_cmpmem (text, size, expected->str, expected->len);
}

static void
check_samples (const char *dir, guint now)
{
	const char *names[] = { "charge", "rate", "time-full", "time-empty", "voltage" };
	g_autofree char *path = g_build_filename (dir, "history-charge-samples.dat", NULL);
	g_autofree char *seed = g_strdup_printf (
		"%u\t31.000\tdischarging\n%u\t30.000\tdischarging\n"
		"%u\t29.000\tdischarging\n%u\t28.000\tdischarging\n"
		"%u\t29.000\tcharging\n%u\t30.000\tcharging\n%u\t31.000\tcharging\n",
		now - 7200, now - 7100, now - 7000, now - 6800, now - 200, now - 180, now - 120);
	g_assert_true (g_file_set_contents (path, seed, -1, NULL));

	UpHistory *h = up_history_new ();
	up_history_set_directory (h, dir);
	g_assert_true (up_history_set_id (h, "samples"));
	g_assert_cmpuint (g_array_get_element_size (h->priv->data_charge), <=, 16);
	for (guint i = 0; i < 2; i++) {
		g_autoptr(GPtrArray) profile = up_history_get_profile_data (h, i);
		g_assert_cmpuint (profile->len, ==, 101);
		UpStatsItem *bin = g_ptr_array_index (profile, i ? 31 : 29);
		g_assert_cmpfloat (up_stats_item_get_accuracy (bin), ==, 20.);
	}

	g_assert_true (up_history_set_state (h, UP_DEVICE_STATE_DISCHARGING));
	g_assert_true (up_history_set_charge_data (h, 10.125));
	g_assert_false (up_history_is_low_power (h));
	g_assert_true (up_history_set_charge_data (h, 10.));
	g_assert_true (up_history_is_low_power (h));
	g_assert_false (up_history_set_charge_data (h, 10.));
	g_assert_true (up_history_set_state (h, UP_DEVICE_STATE_CHARGING));
	g_assert_false (up_history_is_low_power (h));
	g_assert_true (up_history_set_rate_data (h, 1.123456789));
	g_assert_true (up_history_set_voltage_data (h, 4.987654));
	g_assert_true (up_history_set_time_full_data (h, 297));
	g_assert_true (up_history_set_time_empty_data (h, 8765));
	g_assert_true (up_history_save_data (h));

	for (guint i = 0; i < G_N_ELEMENTS (names); i++) {
		g_autofree char *file = g_strdup_printf ("%s/history-%s-samples.dat", dir, names[i]);
		g_autoptr(GPtrArray) full = up_history_get_data (h, i, 0, G_MAXUINT);
		check_file (file, full);
		g_autoptr(GPtrArray) empty = up_history_get_data (h, i, 3600, 0);
		g_assert_cmpuint (empty->len, ==, 0);
	}

	/* An old query remains usable after growth, expiration and teardown. */
	g_autoptr(GPtrArray) held = up_history_get_data (h, UP_HISTORY_TYPE_CHARGE, 0, 100);
	g_autoptr(GPtrArray) recent = up_history_get_data (h, UP_HISTORY_TYPE_CHARGE, 3600, 100);
	g_assert_cmpuint (held->len, ==, 10);
	g_assert_cmpuint (recent->len, ==, 6);
	for (guint i = 0; i < 256; i++)
		g_assert_true (up_history_set_charge_data (h, 50. + i % 10));
	up_history_set_max_data_age (h, 3600);
	g_assert_true (up_history_save_data (h));
	check_rows (path, 262);
	g_object_unref (h);
	UpHistoryItem *old = g_ptr_array_index (held, 0);
	g_assert_cmpuint (up_history_item_get_time (old), ==, now - 7200);
	g_assert_cmpfloat (up_history_item_get_value (old), ==, 31.);
	g_assert_cmpint (up_history_item_get_state (old), ==, UP_DEVICE_STATE_DISCHARGING);
	g_assert_cmpfloat (up_history_item_get_value (g_ptr_array_index (recent, 0)), ==, 10.);
	g_assert_cmpfloat (up_history_item_get_value (g_ptr_array_index (recent, 5)), ==, 29.);
	g_print ("history sample checks passed\n");
}

int
main (int argc, char **argv)
{
	g_test_init (&argc, &argv, NULL);
	g_autofree char *dir = g_dir_make_tmp ("up-history-XXXXXX", NULL);
	g_assert_nonnull (dir);
	g_setenv ("UPOWER_HISTORY_DIR", dir, TRUE);
	g_autofree char *path = g_build_filename (dir, "history-rate-probe.dat", NULL);
	g_autofree char *other = g_build_filename (dir, "history-charge-probe.dat", NULL);
	guint now = g_get_real_time () / G_USEC_PER_SEC;
	g_autoptr(GString) rows = g_string_new ("");
	for (guint i = 0; i < 160000; i++)
		g_string_append_printf (rows, "%u\t1.100\tdischarging\n", now - (160000 - i));
	g_assert_true (g_file_set_contents (path, rows->str, rows->len, NULL));
	struct stat before = metadata (path);
	UpHistory *h = load (dir);
	g_assert_true (up_history_set_rate_data (h, 12));
	g_assert_true (up_history_save_data (h));
	struct stat after = metadata (path);
	g_assert_cmpuint (after.st_ino, ==, before.st_ino);
	g_assert_cmpint (after.st_size, >, before.st_size);
	g_assert_cmpint (after.st_size - before.st_size, <, 128);
	g_print ("history append: %ld new bytes on %ld retained bytes\n",
		 (long) (after.st_size - before.st_size), (long) before.st_size);
	struct stat untouched = metadata (other);
	g_assert_true (up_history_save_data (h));
	g_assert_cmpint (metadata (path).st_size, ==, after.st_size);
	g_assert_cmpuint (metadata (other).st_ino, ==, untouched.st_ino);
	g_assert_true (up_history_set_rate_data (h, 13));
	fault = 1;
	g_test_expect_message (NULL, G_LOG_LEVEL_WARNING, "*append history*");
	g_assert_false (up_history_save_data (h));
	g_test_assert_expected_messages ();
	g_assert_cmpint (fault, ==, 3);
	fault = 0;
	g_assert_cmpint (metadata (path).st_size, ==, after.st_size);
	g_assert_true (up_history_save_data (h));
	check_rows (path, 160003);
	g_object_unref (h);

	/* Crash residue, external replacement and exact custom expiry. */
	int fd = open (path, O_APPEND | O_WRONLY);
	g_assert_cmpint (write (fd, "partial", 7), ==, 7);
	g_assert_cmpint (close (fd), ==, 0);
	h = load (dir);
	g_assert_true (up_history_save_data (h));
	check_rows (path, 160004);
	g_assert_true (g_file_set_contents (path, "external", -1, NULL));
	g_assert_true (up_history_save_data (h));
	check_rows (path, 160004);
	up_history_set_max_data_age (h, 60);
	g_assert_true (up_history_save_data (h));
	g_assert_cmpuint (h->priv->data_rate->len, <=, 64);
	check_rows (path, h->priv->data_rate->len);
	g_object_unref (h);

	/* Clock discontinuity, expired persisted rows and eventual cleanup. */
	g_string_truncate (rows, 0);
	for (guint i = 0; i < 30; i++)
		g_string_append_printf (rows, "%u\t1.100\tdischarging\n",
			i == 3 ? now - UP_HISTORY_DEFAULT_MAX_DATA_AGE - 60 : now);
	g_assert_true (g_file_set_contents (path, rows->str, rows->len, NULL));
	before = metadata (path);
	h = load (dir);
	g_assert_cmpuint (h->priv->data_rate->len, ==, 30);
	g_assert_true (up_history_save_data (h));
	g_assert_cmpuint (metadata (path).st_ino, ==, before.st_ino);
	check_rows (path, 31);
	h->priv->cursor[UP_HISTORY_TYPE_RATE].first_expired -= 21600;
	g_assert_true (up_history_save_data (h));
	check_rows (path, 30);
	g_assert_true (up_history_set_rate_data (h, 14));
	g_assert_true (up_history_save_data (h));
	check_rows (path, 31);
	g_object_unref (h);
	check_samples (dir, now);
	g_autoptr(GDir) files = g_dir_open (dir, 0, NULL);
	const char *name;
	while ((name = g_dir_read_name (files))) {
		g_autofree char *file = g_build_filename (dir, name, NULL);
		g_assert_cmpint (g_remove (file), ==, 0);
	}
	g_assert_cmpint (g_rmdir (dir), ==, 0);
	g_print ("history checks passed\n");
	return 0;
}
