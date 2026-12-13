// SPDX-License-Identifier: MIT
// Memory contract only. Eventfds stand in for idle buffers on the build host.
#include "encoder-input.hpp"
#include <cassert>
#include <cstdarg>
#include <cerrno>
#include <linux/dma-buf.h>
#include <sys/eventfd.h>
#include <sys/ioctl.h>
#include <unistd.h>

using namespace irisva;
using O = MemoryOrigin;
static unsigned allocated, retired, step, attempts;
static bool no_memory, fail_sync;

extern "C" int irisva_msm_allocate_wc(int, uint64_t) {
    ++attempts;
    if (no_memory)
        return -1;
    auto fd = eventfd(1, EFD_CLOEXEC);
    assert(fd >= 0);
    ++allocated;
    return fd;
}
Memory::~Memory() {
    if (fd >= 0) {
        assert(close(fd) == 0);
        ++retired;
    }
    std::free(mapping);
}
uint8_t *Memory::map() {
    if (!mapping)
        mapping = std::calloc(size, 1);
    assert(mapping);
    return static_cast<uint8_t *>(mapping);
}

extern "C" int __wrap_ioctl(int fd, unsigned long request, ...) {
    assert(fd >= 0 && request == DMA_BUF_IOCTL_SYNC);
    va_list args;
    va_start(args, request);
    auto flags = va_arg(args, dma_buf_sync *)->flags;
    va_end(args);
    const uint64_t order[] = {DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ,
                              DMA_BUF_SYNC_START | DMA_BUF_SYNC_WRITE,
                              DMA_BUF_SYNC_END | DMA_BUF_SYNC_WRITE,
                              DMA_BUF_SYNC_END | DMA_BUF_SYNC_READ};
    assert(step < 4 && flags == order[step]);
    if (step == 1 && fail_sync) {
        errno = EIO;
        step = 3;
        return -1;
    }
    ++step;
    return 0;
}

static std::shared_ptr<Memory> storage(O origin, unsigned fourcc) {
    auto m = allocate_surface(12, 3840, 2160, fourcc);
    m->origin = origin;
    return m;
}

static void eligibility(unsigned fourcc) {
    Surface s{};
    s.width = 3840;
    s.height = 2160;
    s.fourcc = fourcc;
    s.memory = storage(O::MsmWriteCombined, fourcc);
    auto slot = storage(O::MsmCoherent, fourcc);
    const auto old = s.memory.get(), candidate = slot.get();
    auto reject = [&] {
        assert(!retain_encoder_input(s, slot));
        assert(s.memory.get() == old && slot.get() == candidate);
    };
    reject();
    s.encode_task = std::make_shared<EncodeTask>();
    reject();
    s.encode_task->pending = false;
    s.encode_task->status = VA_STATUS_ERROR_ENCODING_ERROR;
    reject();
    s.encode_task->status = VA_STATUS_SUCCESS;
    for (auto o : {O::Iris, O::DmaHeap, O::Imported, O::MsmCoherent, O::Unknown}) {
        s.memory->origin = o;
        reject();
    }
    s.memory->origin = O::MsmWriteCombined;
    s.derived_images = 1;
    reject();
    s.derived_images = 0;
    s.acquired_handles = 1;
    reject();
    s.acquired_handles = 0;
    s.mapped_images = 1;
    reject();
    s.mapped_images = 0;
    s.token = 1;
    reject();
    s.token = 0;
    s.persistent_export = true;
    reject();
    s.persistent_export = false;
    s.pending = true;
    reject();
    s.pending = false;
    auto alias = s.memory;
    reject();
    alias.reset();
    slot->size--;
    reject();
    slot->size++;
    slot->stride += 128;
    reject();
    slot->stride -= 128;
    slot->data_offset = 256;
    reject();
    slot->data_offset = 0;
    const unsigned other = fourcc == VA_FOURCC_NV12 ? VA_FOURCC_P010 : VA_FOURCC_NV12;
    slot->fourcc = other;
    reject();
    s.fourcc = s.memory->fourcc = other;
    reject();
    s.fourcc = s.memory->fourcc = slot->fourcc = VA_FOURCC_YUY2;
    reject();
    s.fourcc = s.memory->fourcc = slot->fourcc = fourcc;
    slot->storage_height -= 16;
    reject();
    slot->storage_height += 16;
    s.memory->queued = true;
    reject();
    s.memory->queued = false;
    s.memory->fastcv_registration = std::make_shared<int>(42);
    reject();
    s.memory->fastcv_registration.reset();
    assert(setenv("IRIS_VAAPI_COPY", "cpu", 1) == 0);
    reject();
    assert(unsetenv("IRIS_VAAPI_COPY") == 0);
    auto job = slot;
    assert(retain_encoder_input(s, slot) && !slot && s.memory == job);
    slot = storage(O::MsmCoherent, fourcc);
    assert(slot != s.memory);
    s.memory.reset();
    assert(job->fd >= 0 && job->map() != nullptr);
}

static void migration(unsigned fourcc) {
    Surface s{};
    s.width = 3840;
    s.height = 2160;
    s.fourcc = fourcc;
    s.memory = storage(O::MsmCoherent, fourcc);
    s.derived_images = 1;
    auto alias = s.memory;
    auto fd = alias->fd;
    auto ptr = alias->map();
    const unsigned bytes = fourcc == VA_FOURCC_P010 ? 7680 : 3840;
    assert(alias->stride == bytes && alias->storage_height == 2176);
    const size_t uv = alias->stride * alias->storage_height;
    std::vector<uint8_t> reference(alias->size, 0);
    for (unsigned row = 0; row < 2160 + 1080; ++row) {
        const size_t start = row < 2160 ? row * bytes : uv + (row - 2160) * bytes;
        for (unsigned col = 0; col < bytes; ++col)
            reference[start + col] = uint8_t(row * 17 + col * 29 + 11);
    }
    std::memcpy(ptr, reference.data(), reference.size());
    std::memset(ptr + bytes * 2160, 0x5a, uv - bytes * 2160);
    auto fail = [&](VAStatus status) {
        try {
            share_encoder_input(s, 12);
            assert(false);
        } catch (const Error &e) {
            assert(e.status == status && s.memory == alias && alias->origin == O::MsmCoherent &&
                   alias->fd == fd && alias->map() == ptr);
        }
    };
    s.mapped_images = 1;
    fail(VA_STATUS_ERROR_SURFACE_BUSY);
    s.mapped_images = 0;
    s.encode_task = std::make_shared<EncodeTask>();
    fail(VA_STATUS_ERROR_SURFACE_BUSY);
    s.encode_task->pending = false;
    no_memory = true;
    fail(VA_STATUS_ERROR_ALLOCATION_FAILED);
    no_memory = false;
    fail_sync = true;
    step = 0;
    fail(VA_STATUS_ERROR_OPERATION_FAILED);
    assert(step == 4);
    step = 0;
    fail_sync = false;
    share_encoder_input(s, 12);
    assert(step == 4 && s.memory == alias && alias->origin == O::MsmWriteCombined);
    assert(alias->fd != fd && std::memcmp(alias->map(), reference.data(), reference.size()) == 0);
    auto count = attempts;
    auto shared = alias->fd;
    s.persistent_export = true;
    share_encoder_input(s, 12);
    assert(attempts == count && shared == alias->fd);
}

int main() {
    assert(unsetenv("IRIS_VAAPI_COPY") == 0);
    for (auto fourcc : {VA_FOURCC_NV12, VA_FOURCC_P010}) {
        eligibility(fourcc);
        migration(fourcc);
    }
    assert(allocated == retired);
}
