// SPDX-License-Identifier: MIT
#pragma once

#include "internal.hpp"
#include <unistd.h>
#include <utility>

namespace irisva {

// A first CPU mapping can populate the very DMA-BUF that Iris will import.
// Never change the cache attributes of shared, decoder or explicit-modifier
// storage. A late external consumer goes through share_encoder_input below.
inline bool private_upload_eligible(const Surface &s) {
    return s.allow_private_upload && !s.memory && !s.persistent_export &&
           !s.token && s.decoder.expired() && !s.pending && !s.encode_task &&
           !s.derived_images && !s.mapped_images && !s.acquired_handles &&
           s.status == VA_STATUS_SUCCESS &&
           s.width == DirectLayout::width && s.height == DirectLayout::height &&
           (s.fourcc == VA_FOURCC_NV12 || s.fourcc == VA_FOURCC_P010) &&
           !std::getenv("IRIS_VAAPI_COPY");
}

inline std::shared_ptr<Memory> allocate_private_upload(const Surface &s, int render_fd) {
    check(render_fd >= 0 && private_upload_eligible(s), "invalid private upload",
          VA_STATUS_ERROR_INVALID_SURFACE);
    auto m = std::make_shared<Memory>();
    m->fourcc = s.fourcc;
    m->width = s.width;
    m->height = s.height;
    m->stride = s.width * (s.fourcc == VA_FOURCC_P010 ? 2 : 1);
    m->storage_height = DirectLayout::rows;
    m->size = size_t(m->stride) * m->storage_height * 3 / 2;
    const long page = sysconf(_SC_PAGESIZE);
    if (page <= 0 || m->size % size_t(page))
        return allocate_surface(render_fd, s.width, s.height, s.fourcc);
    int coherent = 0;
    // The allocator retries WC only for unsupported cache modes. Never mask
    // permission failures, fd exhaustion or memory pressure with a retry.
    m->fd = irisva_msm_allocate(render_fd, m->size, &coherent);
    check(m->fd >= 0, "allocate encoder upload", VA_STATUS_ERROR_ALLOCATION_FAILED);
    m->origin = coherent ? MemoryOrigin::MsmCoherent : MemoryOrigin::MsmWriteCombined;
    trace("encoder initial upload pitch=%u size=%zu coherent=%d", m->stride, m->size, coherent);
    return m;
}

inline bool matching_upload(const Memory &a, const Memory &b) {
    if (a.fourcc != VA_FOURCC_NV12 && a.fourcc != VA_FOURCC_P010)
        return false;
    const unsigned pitch = a.fourcc == VA_FOURCC_P010 ? 7680 : 3840;
    return a.fd >= 0 && b.fd >= 0 && a.fd != b.fd &&
           b.fourcc == a.fourcc &&
           a.width == 3840 && a.height == 2160 && b.width == a.width && b.height == a.height &&
           a.stride == pitch && b.stride == a.stride &&
           a.storage_height == 2176 && b.storage_height == a.storage_height &&
           !a.data_offset && !b.data_offset &&
           a.size == size_t(a.stride) * a.storage_height * 3 / 2 && b.size == a.size &&
           !a.fastcv_registration && !b.fastcv_registration && !a.queued && !b.queued;
}

// The VA display lock serializes changes to the surface. Transfer the storage
// only after a successful QBUF. The job still owns it through both dequeues.
inline bool retain_encoder_input(Surface &s, std::shared_ptr<Memory> &slot) {
    const auto &m = s.memory;
    if (!s.allow_private_upload || !m || !slot || m.use_count() != 1 ||
        !s.encode_task || s.encode_task->pending ||
        s.encode_task->status != VA_STATUS_SUCCESS || s.token || !s.decoder.expired() ||
        s.persistent_export || s.pending || s.derived_images || s.mapped_images ||
        s.acquired_handles || s.status != VA_STATUS_SUCCESS || std::getenv("IRIS_VAAPI_COPY") ||
        m->origin != MemoryOrigin::MsmWriteCombined || slot->origin != MemoryOrigin::MsmCoherent ||
        s.width != m->width || s.height != m->height || s.fourcc != m->fourcc ||
        !matching_upload(*m, *slot))
        return false;
    s.memory = std::move(slot);
    return true;
}

// Only encoder staging is coherent. On a later PRIME export, materialize a
// shareable WC buffer once. Unmapped derived images retain the Memory object,
// so update its backing in place only after every fallible step has finished.
inline void share_encoder_input(Surface &s, int render_fd) {
    if (!s.memory || s.memory->origin != MemoryOrigin::MsmCoherent)
        return;
    auto &m = *s.memory;
    check(!s.mapped_images && !s.acquired_handles && !s.pending &&
              (!s.encode_task || !s.encode_task->pending),
          "encoder input is busy", VA_STATUS_ERROR_SURFACE_BUSY);
    check(render_fd >= 0 && !s.persistent_export && !s.token && s.decoder.expired() &&
              !m.fastcv_registration && s.width == m.width && s.height == m.height &&
              s.fourcc == m.fourcc,
          "invalid private input", VA_STATUS_ERROR_INVALID_SURFACE);
    auto wc = allocate_surface(render_fd, s.width, s.height, s.fourcc);
    check(wc && wc->origin == MemoryOrigin::MsmWriteCombined && matching_upload(m, *wc),
          "incompatible export storage", VA_STATUS_ERROR_INVALID_SURFACE);
    copy_surface(*wc, m, s.width, s.height);
    std::swap(m.fd, wc->fd);
    std::swap(m.mapping, wc->mapping);
    std::swap(m.origin, wc->origin);
}

} // namespace irisva
