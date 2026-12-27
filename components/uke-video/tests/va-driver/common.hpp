// SPDX-License-Identifier: MIT
#pragma once
#ifdef NDEBUG
#error This standalone driver fixture requires assertions.
#endif
// PC-only public libva driver ABI fixture. The system side of the interface
// uses memfd-backed queues, no real V4L2, DRM or Mesa device is opened.
#include <va/va.h>
#include <va/va_backend.h>
#include <va/va_drmcommon.h>
#include <drm.h>
#include <msm_drm.h>
#include <linux/dma-buf.h>
#include <sys/ioctl.h>
#include <algorithm>
#include <cerrno>
#include <string>
#include <vector>
#include <cassert>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <cstdlib>
#include <linux/videodev2.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <fcntl.h>
#include <unistd.h>
#include <dlfcn.h>
#ifndef MSM_BO_CACHED_COHERENT
#define MSM_BO_CACHED_COHERENT 0x080000
#endif
constexpr unsigned width = 3840, height = 2160, rows = 2176;
constexpr unsigned output = V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE;
constexpr unsigned capture = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
constexpr unsigned block = 65536;

int backing(size_t size) {
    const int fd = memfd_create("iris-host-test", MFD_CLOEXEC);
    assert(fd >= 0 && !ftruncate(fd, size));
    return fd;
}
static unsigned wc, coherent;
static int reject_coherent, reject_wc;
static bool legacy = false;
extern "C" int drmIoctl(int fd, unsigned long request, void *arg) {
    assert(fd >= 0);
    if (request == DRM_IOCTL_GEM_CLOSE)
        return close(static_cast<drm_gem_close *>(arg)->handle);
    assert(request == DRM_IOCTL_MSM_GEM_NEW);
    auto &a = *static_cast<drm_msm_gem_new *>(arg);
    assert(a.size <= 64ul * 1024 * 1024);
    if (a.flags == MSM_BO_CACHED_COHERENT) {
        ++coherent;
        if (reject_coherent) {
            errno = reject_coherent;
            return -1;
        }
    } else {
        assert(a.flags == MSM_BO_WC);
        ++wc;
        if (reject_wc) {
            errno = reject_wc;
            return -1;
        }
    }
    a.handle = backing(a.size);
    return 0;
}
extern "C" int drmPrimeHandleToFD(int fd, unsigned handle, unsigned flags, int *result) {
    assert(fd >= 0 && flags == (DRM_RDWR | DRM_CLOEXEC));
    *result = fcntl(handle, F_DUPFD_CLOEXEC, 0);
    return *result == -1 ? -1 : 0;
}
static int capability(unsigned long request, void *arg) {
    if (request == VIDIOC_QUERYCAP) {
        auto &cap = *static_cast<v4l2_capability *>(arg);
        strcpy(reinterpret_cast<char *>(cap.driver), "iris_driver");
        cap.device_caps = cap.capabilities = V4L2_CAP_VIDEO_M2M_MPLANE;
        return 0;
    }
    if (request == VIDIOC_ENUM_FMT) {
        unsigned types[] = {V4L2_PIX_FMT_H264, V4L2_PIX_FMT_HEVC, V4L2_PIX_FMT_VP9,
                            V4L2_PIX_FMT_NV12, V4L2_PIX_FMT_P010};
        auto &fmt = *static_cast<v4l2_fmtdesc *>(arg);
        if (fmt.index >= 5) {
            errno = EINVAL;
            return -1;
        }
        fmt.pixelformat = types[fmt.index];
        return 0;
    }
    if (request == VIDIOC_QUERYCTRL) {
        auto &c = *static_cast<v4l2_queryctrl *>(arg);
        if (c.id == V4L2_CID_MPEG_VIDEO_H264_PROFILE || c.id == V4L2_CID_MPEG_VIDEO_HEVC_PROFILE ||
            c.id == V4L2_CID_MPEG_VIDEO_VP9_PROFILE) {
            c.type = V4L2_CTRL_TYPE_MENU;
            return 0;
        }
        errno = EINVAL;
        return -1;
    }
    if (request == VIDIOC_QUERYMENU)
        return 0;
    if (request == VIDIOC_ENUM_FRAMESIZES) {
        auto &f = *static_cast<v4l2_frmsizeenum *>(arg);
        f.type = V4L2_FRMSIZE_TYPE_STEPWISE;
        f.stepwise = {128, 4096, 2, 128, 4096, 2};
        return 0;
    }
    return 1;
}
#define OK(call)                                                                                   \
    do {                                                                                           \
        const auto status_ = (call);                                                               \
        if (status_ != VA_STATUS_SUCCESS) {                                                        \
            fprintf(stderr, "status=%x line %d %s\n", status_, __LINE__, #call);                   \
            abort();                                                                               \
        }                                                                                          \
    } while (0)
struct Display {
    VADriverContext ctx{};
    VADriverVTable v{};
    drm_state drm{};
    void *lib = nullptr;
    Display(const Display &) = delete;
    Display &operator=(const Display &) = delete;
    Display(const char *so, size_t device_size) {
        drm.fd = backing(device_size);
        std::string file = "/proc/self/fd/" + std::to_string(drm.fd);
        assert(!setenv("IRIS_VAAPI_DEVICE", file.c_str(), 1));
        assert(!setenv("IRIS_VAAPI_ENCODER_DEVICE", file.c_str(), 1));
        assert(!setenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/invalid/uke-private", 1));
        lib = dlopen(so, RTLD_NOW | RTLD_LOCAL);
        if (!lib) {
            fprintf(stderr, "dlopen: %s\n", dlerror());
            abort();
        }
        using Init = VAStatus (*)(VADriverContextP);
        const auto init = reinterpret_cast<Init>(dlsym(lib, "__vaDriverInit_1_0"));
        assert(init);
        ctx.vtable = &v;
        ctx.drm_state = &drm;
        OK(init(&ctx));
        assert(ctx.version_major == 1 && strstr(ctx.str_vendor, "Iris"));
    }
    ~Display() {
        OK(v.vaTerminate(&ctx));
        assert(!close(drm.fd));
        assert(!dlclose(lib));
    }
};
static ino_t inode(int fd) {
    struct stat st{};
    assert(!fstat(fd, &st));
    return st.st_ino;
}

// Select expectations explicitly. A library path cannot identify its semantics.
static unsigned options(int argc, char **argv) {
    if (argc != 4 || (strcmp(argv[2], "current") && strcmp(argv[2], "legacy"))) {
        fprintf(stderr, "usage: %s DRIVER current|legacy COUNT\n", argv[0]);
        exit(2);
    }
    legacy = strcmp(argv[2], "legacy") == 0;
    char *end = nullptr;
    unsigned long count = strtoul(argv[3], &end, 10);
    if (*end || count < 3 || count > 1920) {
        fprintf(stderr, "COUNT must be an integer between 3 and 1920\n");
        exit(2);
    }
    return unsigned(count);
}
