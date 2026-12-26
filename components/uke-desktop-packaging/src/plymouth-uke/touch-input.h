// SPDX-License-Identifier: GPL-2.0-or-later
#ifndef UKE_PLYMOUTH_TOUCH_INPUT_H
#define UKE_PLYMOUTH_TOUCH_INPUT_H

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/magic.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <sys/vfs.h>
#include <unistd.h>

// Owned by a single prompt on the Plymouth event loop. No keyboard events,
// device writes, or background watchers. Closing the fd also drops EVIOCGRAB.
enum { UKE_MT_SLOTS = 32 };
struct uke_mt {
    int fd, width, height, count, slot;
    struct input_absinfo ax, ay;
    int x[UKE_MT_SLOTS], y[UKE_MT_SLOTS];
    uint32_t down;
    bool pressed, cancelled;
    int start_x, start_y;
};
static struct uke_mt uke_touch = { .fd = -1 };

static bool uke_mt_same(const struct stat *a, const struct stat *b)
{
    return a->st_dev == b->st_dev && a->st_ino == b->st_ino;
}

// Cross-check the opened character device against the pinned sysfs event
// directory. The driver link belongs to the input device's SPI parent.
static bool uke_mt_bound(int fd, int node, const struct stat *driver)
{
    struct stat dev, event, by_number, bound;
    char path[80];
    if (fstat(fd, &dev) || !S_ISCHR(dev.st_mode) || dev.st_uid != 0 ||
        (dev.st_mode & S_IWOTH))
        return false;
    snprintf(path, sizeof path, "/sys/dev/char/%u:%u",
             major(dev.st_rdev), minor(dev.st_rdev));
    return !fstat(node, &event) && !stat(path, &by_number) &&
           uke_mt_same(&event, &by_number) &&
           !fstatat(node, "device/device/driver", &bound, 0) &&
           uke_mt_same(&bound, driver);
}

static bool uke_mt_bit(const unsigned long *bits, unsigned int code)
{
    const unsigned int n = sizeof(*bits) * 8;
    return (bits[code / n] & (1UL << (code % n))) != 0;
}

// The optional Focus Pen is a separate direct SPI input on the same driver.
static int uke_mt_kind(int fd)
{
    struct input_id id;
    unsigned long props = 0;
    unsigned long absbits[ABS_MAX / (8 * sizeof(long)) + 1] = {0};
    if (ioctl(fd, EVIOCGID, &id) || id.bustype != BUS_SPI ||
        ioctl(fd, EVIOCGPROP(sizeof props), &props) <= 0 ||
        !uke_mt_bit(&props, INPUT_PROP_DIRECT) ||
        ioctl(fd, EVIOCGBIT(EV_ABS, sizeof absbits), absbits) <= 0)
        return -1;
    if (uke_mt_bit(absbits, ABS_MT_SLOT) && uke_mt_bit(absbits, ABS_MT_TRACKING_ID) &&
        uke_mt_bit(absbits, ABS_MT_POSITION_X) && uke_mt_bit(absbits, ABS_MT_POSITION_Y))
        return 1;
    char name[64] = {0};
    if (!uke_mt_bit(absbits, ABS_MT_SLOT) && uke_mt_bit(absbits, ABS_PRESSURE) &&
        ioctl(fd, EVIOCGNAME(sizeof name), name) == (int)sizeof("Uke Focus Pen") &&
        !memcmp(name, "Uke Focus Pen", sizeof("Uke Focus Pen")))
        return 0;
    return -1;
}

static int uke_mt_find(void)
{
    struct stat driver;
    struct statfs fs;
    if (stat("/sys/bus/spi/drivers/nt36532-uke-touch", &driver) ||
        !S_ISDIR(driver.st_mode) || driver.st_uid ||
        statfs("/sys/class/input", &fs) || fs.f_type != SYSFS_MAGIC)
        return -1;
    DIR *dir = opendir("/sys/class/input");
    if (!dir)
        return -1;
    int result = -1, pinned = -1;
    bool ok = false;
    for (;;) {
        errno = 0;
        struct dirent *e = readdir(dir);
        if (!e) {
            ok = !errno;
            break;
        }
        if (strncmp(e->d_name, "event", 5) != 0)
            continue;
        const char *digits = e->d_name + 5;
        size_t n = strspn(digits, "0123456789");
        if (!n || n > 10 || digits[n])
            break;
        int node = openat(dirfd(dir), e->d_name, O_DIRECTORY | O_RDONLY | O_CLOEXEC);
        if (node < 0)
            break;
        struct stat bound;
        if (fstatat(node, "device/device/driver", &bound, 0)) {
            int err = errno;
            close(node);
            if (err == ENOENT)
                continue;
            break;
        }
        if (!uke_mt_same(&bound, &driver)) {
            close(node);
            continue;
        }
        char path[48];
        snprintf(path, sizeof path, "/dev/input/event%.10s", digits);
        int fd = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK | O_NOFOLLOW | O_NOCTTY);
        int kind = fd >= 0 && uke_mt_bound(fd, node, &driver) ? uke_mt_kind(fd) : -1;
        if (kind == 1 && result == -1) {
            result = fd;
            pinned = node;
            continue;
        }
        if (fd >= 0)
            close(fd);
        close(node);
        if (kind != 0)
            break;
    }
    closedir(dir);
    if (result < 0)
        return -1;
    ok = ok && ioctl(result, EVIOCGRAB, 1) == 0 && uke_mt_bound(result, pinned, &driver);
    close(pinned);
    if (!ok) {
        close(result);
        return -1;
    }
    return result;
}

static bool uke_mt_slots(int fd, int code, int count, int *positions)
{
    int data[1 + UKE_MT_SLOTS] = {code};
    bool ok = ioctl(fd, EVIOCGMTSLOTS(sizeof data), data) == 0;
    for (int i = 0; ok && i < count; ++i) {
        if (positions)
            positions[i] = data[1 + i];
        else
            ok = data[1 + i] == -1;
    }
    explicit_bzero(data, sizeof data);
    return ok;
}

static int uke_mt_pixel(int v, const struct input_absinfo *axis, int extent)
{
    if (v < axis->minimum || v > axis->maximum)
        return -1;
    return (int)(((int64_t)v - axis->minimum) * extent /
                 ((int64_t)axis->maximum - axis->minimum + 1));
}

void uke_touch_close(int fd)
{
    if (fd < 0 || fd != uke_touch.fd)
        return;
    explicit_bzero(&uke_touch, sizeof uke_touch);
    uke_touch.fd = -1;
    close(fd);
}

int uke_touch_open(int width, int height)
{
    struct uke_mt *s = &uke_touch;
    if (s->fd >= 0 || width <= 0 || height <= 0 || getuid() || geteuid())
        return -1;
    int fd = uke_mt_find();
    if (fd < 0)
        return -1;
    s->fd = fd;
    s->width = width;
    s->height = height;
    struct input_absinfo slots;
    if (ioctl(fd, EVIOCGABS(ABS_MT_SLOT), &slots) || slots.minimum ||
        slots.maximum < 0 || slots.maximum >= UKE_MT_SLOTS ||
        slots.value < 0 || slots.value > slots.maximum ||
        ioctl(fd, EVIOCGABS(ABS_MT_POSITION_X), &s->ax) ||
        ioctl(fd, EVIOCGABS(ABS_MT_POSITION_Y), &s->ay) ||
        s->ax.maximum <= s->ax.minimum || s->ay.maximum <= s->ay.minimum)
        goto refuse;
    s->count = slots.maximum + 1;
    s->slot = slots.value;
    // Match the native Uke emergency terminal's unrotated geometry check.
    int64_t across = ((int64_t)s->ax.maximum - s->ax.minimum + 1) * height;
    int64_t down = ((int64_t)s->ay.maximum - s->ay.minimum + 1) * width;
    struct pollfd p = { .fd = fd, .events = POLLIN };
    // Type B retains coordinates across releases and suppresses equal values.
    // Refuse existing contacts and any event queued during setup.
    if (llabs(across - down) > down / 25 ||
        !uke_mt_slots(fd, ABS_MT_POSITION_X, s->count, s->x) ||
        !uke_mt_slots(fd, ABS_MT_POSITION_Y, s->count, s->y) ||
        !uke_mt_slots(fd, ABS_MT_TRACKING_ID, s->count, NULL) ||
        poll(&p, 1, 0) != 0)
        goto refuse;
    return fd;
refuse:
    uke_touch_close(fd);
    return -1;
}

static int uke_mt_event(struct uke_mt *s, const struct input_event *e, int *x, int *y)
{
    int v = e->value;
    if (e->type == EV_ABS) {
        uint32_t bit = UINT32_C(1) << s->slot;
        switch (e->code) {
        case ABS_MT_SLOT:
            if (v < 0 || v >= s->count)
                return -1;
            s->slot = v;
            break;
        case ABS_MT_TRACKING_ID:
            if (v < -1 || (v == -1) != !!(s->down & bit))
                return -1;
            if (v == -1) {
                s->down &= ~bit;
            } else {
                if (s->down || s->pressed)
                    s->cancelled = true;
                s->down |= bit;
            }
            break;
        case ABS_MT_POSITION_X:
        case ABS_MT_POSITION_Y: {
            bool horizontal = e->code == ABS_MT_POSITION_X;
            int pixel = horizontal ? uke_mt_pixel(v, &s->ax, s->width)
                                   : uke_mt_pixel(v, &s->ay, s->height);
            if (!(s->down & bit) || pixel < 0)
                return -1;
            (horizontal ? s->x : s->y)[s->slot] = v;
            // Permit small contact jitter, but cancel a drag even on return.
            int slop = (s->width < s->height ? s->width : s->height) / 100;
            if (s->pressed && abs(pixel - (horizontal ? s->start_x : s->start_y)) > slop)
                s->cancelled = true;
            break;
        }
        }
    } else if (e->type == EV_SYN) {
        if (e->code != SYN_REPORT)
            return -1;
        if (!s->down) {
            bool tap = s->pressed && !s->cancelled;
            if (tap) {
                *x = s->start_x;
                *y = s->start_y;
            }
            s->pressed = s->cancelled = false;
            s->start_x = s->start_y = 0;
            return tap;
        }
        if (!s->pressed && !s->cancelled) {
            int slot = __builtin_ctz(s->down);
            s->start_x = uke_mt_pixel(s->x[slot], &s->ax, s->width);
            s->start_y = uke_mt_pixel(s->y[slot], &s->ay, s->height);
            if (s->start_x < 0 || s->start_y < 0)
                return -1;
            s->pressed = true;
        }
    }
    return 0;
}

int uke_touch_next(int fd, int width, int height, int *x, int *y)
{
    if (fd < 0 || fd != uke_touch.fd || width != uke_touch.width ||
        height != uke_touch.height || !x || !y)
        return -1;
    // Read one event at a time so no later tap survives a prompt change in
    // a userspace queue. Bound work even if the input stream is malformed.
    for (int i = 0; i < 512; ++i) {
        struct input_event e;
        ssize_t n = read(fd, &e, sizeof e);
        int err = errno;
        int result = n == sizeof e ? uke_mt_event(&uke_touch, &e, x, y) : -1;
        explicit_bzero(&e, sizeof e);
        if (n < 0 && err == EINTR)
            continue;
        if (n < 0 && (err == EAGAIN || err == EWOULDBLOCK))
            return 0;
        if (result)
            return result;
    }
    return -1;
}
#endif
