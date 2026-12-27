// SPDX-License-Identifier: MIT
// Exercise copy_surface on host memory. No encoder, graphics device or DMA-BUF.
#include "internal.hpp"
#include <cassert>
#include <cerrno>
#include <cstdarg>
#include <linux/dma-buf.h>
#include <sys/eventfd.h>
#include <sys/ioctl.h>
#include <unistd.h>

using namespace irisva;

static int reader, writer;
static unsigned step;
static bool fail_write;
static const std::vector<uint8_t> *observed, *expected;

extern "C" int __wrap_ioctl(int fd, unsigned long request, ...) {
    assert(request == DMA_BUF_IOCTL_SYNC);
    va_list args;
    va_start(args, request);
    auto flags = va_arg(args, dma_buf_sync *)->flags;
    va_end(args);
    if (step == 0) {
        assert(fd == reader && flags == (DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ));
    } else if (step == 1) {
        assert(fd == writer && flags == (DMA_BUF_SYNC_START | DMA_BUF_SYNC_WRITE));
        if (fail_write) {
            step = 3;
            errno = EIO;
            return -1;
        }
    } else if (step == 2) {
        assert(fd == writer && flags == (DMA_BUF_SYNC_END | DMA_BUF_SYNC_WRITE));
        // Both visible planes and all guard bytes must be final before export.
        assert(*observed == *expected);
    } else {
        assert(step == 3 && fd == reader && flags == (DMA_BUF_SYNC_END | DMA_BUF_SYNC_READ));
    }
    ++step;
    return 0;
}

extern "C" int irisva_msm_allocate_wc(int, uint64_t) { std::abort(); }
Memory::~Memory() = default;
uint8_t *Memory::map() { return static_cast<uint8_t *>(mapping); }

static void verify(MemoryOrigin from, MemoryOrigin to, bool parallel, unsigned frames,
                   unsigned src_stride, unsigned dst_stride, unsigned source_rows = 2176) {
    constexpr unsigned width = 3840, height = 2160, stored = 2176;
    Memory src, dst;
    src.origin = from;
    dst.origin = to;
    src.fd = reader;
    dst.fd = writer;
    src.width = dst.width = width;
    src.height = dst.height = height;
    src.storage_height = source_rows;
    dst.storage_height = stored;
    src.stride = src_stride;
    dst.stride = dst_stride;
    src.data_offset = 128;
    dst.data_offset = 256;
    src.size = src.data_offset + src_stride * source_rows * 3 / 2 + 256;
    dst.size = dst.data_offset + dst_stride * stored * 3 / 2 + 128;
    std::vector<uint8_t> input(src.size, 0x55), output(dst.size, 0xa5), reference = output;
    observed = &output;
    expected = &reference;
    src.mapping = input.data();
    dst.mapping = output.data();
    P010Transfer transfer;
    for (unsigned frame = 0; frame < frames; ++frame) {
        for (unsigned row = 0; row < height + height / 2; ++row) {
            const size_t line = row < height ? row : stored + row - height;
            const size_t input_line = row < height ? row : source_rows + row - height;
            auto *p = input.data() + src.data_offset + input_line * src_stride;
            for (unsigned x = 0; x < width; ++x)
                p[x] = static_cast<uint8_t>(row * 31 + x * 7 + frame * 3);
            std::memcpy(reference.data() + dst.data_offset + line * dst_stride, p, width);
        }
        step = 0;
        copy_surface(dst, src, width, height, &transfer);
        assert(step == 4 && transfer.parallel() == parallel);
        assert(output == reference);
    }
    step = 0;
    fail_write = true;
    input[src.data_offset] ^= 0xff;
    try {
        copy_surface(dst, src, width, height, &transfer);
        assert(false);
    } catch (const Error &e) {
        assert(e.status == VA_STATUS_ERROR_OPERATION_FAILED && step == 4 && output == reference);
    }
    fail_write = false;
    step = 0;
    dst.size = dst.data_offset + dst_stride * (stored + height / 2 - 1) + width - 1;
    try {
        copy_surface(dst, src, width, height, &transfer);
        assert(false);
    } catch (const Error &e) {
        assert(e.status == VA_STATUS_ERROR_INVALID_SURFACE && step == 0 && output == reference);
    }
    observed = expected = nullptr;
}

int main() {
    reader = eventfd(1, EFD_CLOEXEC);
    writer = eventfd(0, EFD_CLOEXEC);
    assert(reader >= 0 && writer >= 0);
    using O = MemoryOrigin;
    assert(unsetenv("IRIS_VAAPI_COPY") == 0);
    verify(O::Imported, O::MsmCoherent, false, 8, 3840, 3840, 2160);
    verify(O::Imported, O::MsmCoherent, false, 3, 4096, 3840, 2160);
    verify(O::MsmWriteCombined, O::MsmCoherent, false, 60, 3840, 3840);
    verify(O::MsmWriteCombined, O::MsmCoherent, false, 60, 4096, 3968);
    verify(O::Iris, O::MsmWriteCombined, false, 2, 3840, 3840);
    verify(O::Imported, O::MsmCoherent, false, 2, 3840, 3840);
    verify(O::MsmWriteCombined, O::Iris, false, 2, 3840, 3840);
    assert(setenv("IRIS_VAAPI_COPY", "cpu", 1) == 0);
    verify(O::MsmWriteCombined, O::MsmCoherent, false, 2, 3840, 3840);
    close(reader);
    close(writer);
}
