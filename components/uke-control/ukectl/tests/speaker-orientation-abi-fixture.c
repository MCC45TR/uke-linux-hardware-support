// SPDX-License-Identifier: MIT
#include <alsa/asoundlib.h>
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/inotify.h>
#include <systemd/sd-login.h>
#include <unistd.h>

static const char session_id[] = "uke-speaker-fixture";
static const char aggregate[] = "Speaker Display Rotation";
static const char *const labels[] = { "0", "90", "180", "270" };
static unsigned rotation;
static unsigned selected_item;
static unsigned validated;

struct fake_card { int fd; };
struct fake_monitor { int fd; };

static void trace(const char *name, unsigned value) {
    const char *path = getenv("UKE_SPEAKER_TEST_TRACE");
    assert(path && path[0] == '/');
    const int fd = open(path, O_WRONLY | O_APPEND | O_CLOEXEC | O_NOFOLLOW);
    assert(fd >= 0);
    char entry[80];
    const int length = snprintf(entry, sizeof(entry), "%s %u\n", name, value);
    assert(length > 0 && (size_t)length < sizeof(entry));
    assert(write(fd, entry, (size_t)length) == length);
    assert(close(fd) == 0);
}

int snd_card_next(int *card) {
    assert(*card == -1 || *card == 5);
    *card = *card == -1 ? 5 : -1;
    return 0;
}

int snd_ctl_open(snd_ctl_t **out, const char *device, int mode) {
    assert(strcmp(device, "hw:5") == 0 && mode == SND_CTL_NONBLOCK);
    struct fake_card *card = calloc(1, sizeof(*card));
    assert(card);
    card->fd = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    assert(card->fd >= 0);
    *out = (snd_ctl_t *)card;
    validated = 0;
    trace("open", 5);
    return 0;
}

int snd_ctl_close(snd_ctl_t *ctl) {
    struct fake_card *card = (struct fake_card *)ctl;
    assert(close(card->fd) == 0);
    free(card);
    trace("close", 5);
    return 0;
}

int snd_ctl_card_info(snd_ctl_t *ctl, snd_ctl_card_info_t *info) {
    assert(ctl && info);
    return 0;
}

const char *snd_ctl_card_info_get_driver(const snd_ctl_card_info_t *info) {
    assert(info);
    return "uke7_3_6-46u";
}

const char *snd_ctl_card_info_get_name(const snd_ctl_card_info_t *info) {
    assert(info);
    return "POCO-Pad-X1";
}

int snd_ctl_subscribe_events(snd_ctl_t *ctl, int subscribe) {
    assert(ctl && subscribe == 1);
    return 0;
}

int snd_ctl_poll_descriptors(snd_ctl_t *ctl, struct pollfd *poll, unsigned int length) {
    assert(ctl && length == 1);
    poll[0] = (struct pollfd){ .fd = ((struct fake_card *)ctl)->fd, .events = POLLIN };
    return 1;
}

int snd_ctl_read(snd_ctl_t *ctl, snd_ctl_event_t *event) {
    assert(ctl && event);
    return -EAGAIN;
}

int snd_ctl_elem_info(snd_ctl_t *ctl, snd_ctl_elem_info_t *info) {
    assert(ctl && snd_ctl_elem_info_get_interface(info) == SND_CTL_ELEM_IFACE_MIXER);
    assert(strcmp(snd_ctl_elem_info_get_name(info), aggregate) == 0);
    return 0;
}

snd_ctl_elem_type_t snd_ctl_elem_info_get_type(const snd_ctl_elem_info_t *info) {
    assert(info);
    return SND_CTL_ELEM_TYPE_ENUMERATED;
}

unsigned int snd_ctl_elem_info_get_count(const snd_ctl_elem_info_t *info) {
    assert(info);
    return 1;
}

unsigned int snd_ctl_elem_info_get_items(const snd_ctl_elem_info_t *info) {
    assert(info);
    return 4;
}

void snd_ctl_elem_info_set_item(snd_ctl_elem_info_t *info, unsigned int item) {
    assert(info && item < 4);
    selected_item = item;
}

const char *snd_ctl_elem_info_get_item_name(const snd_ctl_elem_info_t *info) {
    assert(info && selected_item < 4);
    validated |= 1U << selected_item;
    return labels[selected_item];
}

static void check_value(snd_ctl_t *ctl, snd_ctl_elem_value_t *value) {
    assert(ctl && value && validated == 15);
    assert(snd_ctl_elem_value_get_interface(value) == SND_CTL_ELEM_IFACE_MIXER);
    assert(strcmp(snd_ctl_elem_value_get_name(value), aggregate) == 0);
}

int snd_ctl_elem_read(snd_ctl_t *ctl, snd_ctl_elem_value_t *value) {
    check_value(ctl, value);
    trace("read", rotation);
    snd_ctl_elem_value_set_enumerated(value, 0, rotation);
    return 0;
}

int snd_ctl_elem_write(snd_ctl_t *ctl, snd_ctl_elem_value_t *value) {
    check_value(ctl, value);
    rotation = snd_ctl_elem_value_get_enumerated(value, 0);
    assert(rotation <= 3);
    trace("write", rotation);
    return 1;
}

int sd_pid_get_session(pid_t pid, char **name) {
    assert(pid == 0);
    *name = strdup(session_id);
    assert(*name);
    return 0;
}

int sd_session_get_uid(const char *name, uid_t *uid) {
    assert(strcmp(name, session_id) == 0);
    *uid = getuid();
    return 0;
}

int sd_session_is_remote(const char *name) {
    assert(strcmp(name, session_id) == 0);
    return 0;
}

int sd_session_get_type(const char *name, char **type) {
    assert(strcmp(name, session_id) == 0);
    *type = strdup("wayland");
    assert(*type);
    return 0;
}

static const char *active_path(void) {
    const char *path = getenv("UKE_SPEAKER_TEST_ACTIVE");
    assert(path && path[0] == '/');
    return path;
}

int sd_session_is_active(const char *name) {
    assert(strcmp(name, session_id) == 0);
    const int fd = open(active_path(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    assert(fd >= 0);
    char active = 0;
    assert(read(fd, &active, 1) == 1);
    assert(close(fd) == 0);
    assert(active == '0' || active == '1');
    trace("session", active == '1');
    return active == '1';
}

int sd_login_monitor_new(const char *category, sd_login_monitor **out) {
    assert(strcmp(category, "session") == 0);
    struct fake_monitor *monitor = calloc(1, sizeof(*monitor));
    assert(monitor);
    monitor->fd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    assert(monitor->fd >= 0);
    assert(inotify_add_watch(monitor->fd, active_path(), IN_CLOSE_WRITE) >= 0);
    *out = (sd_login_monitor *)monitor;
    return 0;
}

int sd_login_monitor_get_fd(sd_login_monitor *monitor) {
    return ((struct fake_monitor *)monitor)->fd;
}

int sd_login_monitor_get_events(sd_login_monitor *monitor) {
    assert(monitor);
    return POLLIN;
}

int sd_login_monitor_flush(sd_login_monitor *monitor) {
    unsigned char data[256];
    const int fd = ((struct fake_monitor *)monitor)->fd;
    while (read(fd, data, sizeof(data)) > 0) {}
    assert(errno == EAGAIN || errno == EWOULDBLOCK);
    return 0;
}

sd_login_monitor *sd_login_monitor_unref(sd_login_monitor *raw) {
    struct fake_monitor *monitor = (struct fake_monitor *)raw;
    assert(close(monitor->fd) == 0);
    free(monitor);
    return NULL;
}
