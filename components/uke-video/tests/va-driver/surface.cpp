// SPDX-License-Identifier: MIT
// Exercise the installed VA entrypoints. Keep a derived VAImage alive through
// the first external export, including rejected allocation and retry.
#include "common.hpp"
#include <drm_fourcc.h>

static unsigned starts, ends;
static ino_t last_map;

extern "C" int ioctl(int fd, unsigned long request, ...) noexcept {
    va_list args;
    va_start(args, request);
    auto *arg = va_arg(args, void *);
    va_end(args);
    assert(fd >= 0 && arg);
    const int c = capability(request, arg);
    if (c != 1)
        return c;
    if (request == VIDIOC_S_FMT)
        return 0; // Format selection during capability enumeration.
    assert(request == DMA_BUF_IOCTL_SYNC);
    const auto flags = static_cast<dma_buf_sync *>(arg)->flags;
    if (flags & DMA_BUF_SYNC_END)
        ++ends;
    else
        ++starts;
    if (flags == DMA_BUF_SYNC_RW)
        last_map = inode(fd);
    return 0;
}

static VASurfaceID surface(Display &d, bool ten, unsigned usage, bool linear) {
    VASurfaceAttrib a[2]{};
    a[0].type = VASurfaceAttribUsageHint;
    a[0].flags = VA_SURFACE_ATTRIB_SETTABLE;
    a[0].value.type = VAGenericValueTypeInteger;
    a[0].value.value.i = usage;
    uint64_t modifier = DRM_FORMAT_MOD_LINEAR;
    VADRMFormatModifierList list{};
    list.num_modifiers = 1;
    list.modifiers = &modifier;
    a[1].type = VASurfaceAttribDRMFormatModifiers;
    a[1].flags = VA_SURFACE_ATTRIB_SETTABLE;
    a[1].value.type = VAGenericValueTypePointer;
    a[1].value.value.p = &list;
    VASurfaceID id;
    OK(d.v.vaCreateSurfaces2(&d.ctx, ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420, width,
                             height, &id, 1, a, linear ? 2 : 1));
    return id;
}

static void check_allocation(Display &d, bool ten, unsigned usage, bool linear, int error) {
    auto id = surface(d, ten, usage, linear);
    const bool eligible = !legacy && !linear && !(usage & ~VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER);
    wc = coherent = 0;
    reject_coherent = error;
    VAImage img{};
    auto status = d.v.vaDeriveImage(&d.ctx, id, &img);
    reject_coherent = 0;
    assert(coherent == unsigned(eligible));
    if (eligible && error && error != EINVAL && error != EOPNOTSUPP) {
        assert(status == VA_STATUS_ERROR_ALLOCATION_FAILED && !wc);
        OK(d.v.vaDeriveImage(&d.ctx, id, &img));
        assert(coherent == 2 && !wc);
    } else {
        OK(status);
        assert(wc == unsigned(!eligible || error));
    }
    OK(d.v.vaDestroyImage(&d.ctx, img.image_id));
    OK(d.v.vaDestroySurfaces(&d.ctx, &id, 1));
}

static void late_export(Display &d, bool ten) {
    auto &v = d.v;
    auto *ctx = &d.ctx;
    auto id = surface(d, ten, VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER, false);
    const unsigned pitch = ten ? 7680 : 3840;
    VAImageFormat format{};
    format.fourcc = ten ? VA_FOURCC_P010 : VA_FOURCC_NV12;
    VAImage src{}, view{};
    wc = coherent = starts = ends = 0;
    OK(v.vaCreateImage(ctx, &format, width, height, &src));
    void *ptr = nullptr;
    OK(v.vaMapBuffer(ctx, src.buf, &ptr));
    auto *data = static_cast<uint8_t *>(ptr);
    assert(src.pitches[0] == pitch && src.offsets[1] == pitch * height);
    // Distinct first and last samples for each visible row in both planes.
    for (unsigned r = 0; r < height * 3 / 2; ++r) {
        data[r * pitch] = uint8_t(1 + r);
        data[(r + 1) * pitch - 1] = uint8_t(215 - r);
    }
    OK(v.vaUnmapBuffer(ctx, src.buf));
    OK(v.vaPutImage(ctx, id, src.image_id, 0, 0, width, height, 0, 0, width, height));
    OK(v.vaDestroyImage(ctx, src.image_id));
    assert(wc == unsigned(legacy) && coherent == unsigned(!legacy));
    OK(v.vaDeriveImage(ctx, id, &view));
    assert(view.offsets[1] == pitch * rows && view.pitches[0] == pitch);
    auto verify_map = [&]() {
        last_map = 0;
        OK(v.vaMapBuffer(ctx, view.buf, &ptr));
        assert(last_map);
        auto *p = static_cast<uint8_t *>(ptr);
        for (unsigned r = 0; r < height * 3 / 2; ++r) {
            unsigned y = r < height ? r : r + rows - height;
            assert(p[y * pitch] == uint8_t(1 + r));
            assert(p[(y + 1) * pitch - 1] == uint8_t(215 - r));
        }
        return last_map;
    };
    VADRMPRIMESurfaceDescriptor out{};
    auto share = [&]() {
        return v.vaExportSurfaceHandle(
            ctx, id, VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2,
            VA_EXPORT_SURFACE_READ_ONLY | VA_EXPORT_SURFACE_COMPOSED_LAYERS, &out);
    };
    const auto original = verify_map();
    if (!legacy)
        assert(share() == VA_STATUS_ERROR_SURFACE_BUSY && !wc);
    OK(v.vaUnmapBuffer(ctx, view.buf));
    if (!legacy) {
        reject_wc = ENOMEM;
        assert(share() == VA_STATUS_ERROR_ALLOCATION_FAILED);
        reject_wc = 0;
        assert(verify_map() == original);
        OK(v.vaUnmapBuffer(ctx, view.buf));
    }
    OK(share());
    assert(out.num_objects == 1 && out.num_layers == 1 && out.layers[0].num_planes == 2);
    assert(out.layers[0].offset[1] == pitch * rows && out.objects[0].size == pitch * rows * 3 / 2);
    int fd = out.objects[0].fd;
    assert(fd >= 0 && (fcntl(fd, F_GETFD) & FD_CLOEXEC));
    assert((inode(fd) == original) == legacy && inode(fd) == verify_map());
    OK(v.vaUnmapBuffer(ctx, view.buf));
    OK(share());
    assert(inode(fd) == inode(out.objects[0].fd));
    assert(!close(out.objects[0].fd));
    OK(v.vaDestroyImage(ctx, view.image_id));
    OK(v.vaDestroySurfaces(ctx, &id, 1));
    uint8_t byte = 0;
    assert(pread(fd, &byte, 1, pitch * rows) == 1 && byte == uint8_t(1 + height));
    assert(!close(fd) && starts == ends && starts > 0);
}

int main(int argc, char **argv) {
    options(argc, argv);
    assert(!unsetenv("IRIS_VAAPI_COPY"));
    Display d(argv[1], 4 * block);
    for (bool ten : {false, true}) {
        for (unsigned hints :
             {VA_SURFACE_ATTRIB_USAGE_HINT_GENERIC, VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER,
              VA_SURFACE_ATTRIB_USAGE_HINT_DISPLAY, VA_SURFACE_ATTRIB_USAGE_HINT_DECODER,
              VA_SURFACE_ATTRIB_USAGE_HINT_VPP_READ, VA_SURFACE_ATTRIB_USAGE_HINT_VPP_WRITE,
              VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER | VA_SURFACE_ATTRIB_USAGE_HINT_DISPLAY})
            check_allocation(d, ten, hints, false, 0);
        check_allocation(d, ten, VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER, true, 0);
        for (int error : {EINVAL, EOPNOTSUPP, ENOMEM, EACCES, EMFILE})
            check_allocation(d, ten, VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER, false, error);
        late_export(d, ten);
        printf("%s allocation policies, PutImage and retained PRIME export passed\n",
               ten ? "P010" : "NV12");
    }
}
