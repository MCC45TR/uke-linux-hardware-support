// SPDX-License-Identifier: MIT
#pragma once

#include "internal.hpp"
#include <utility>

namespace irisva {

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
    if (!m || !slot || m.use_count() != 1 || !s.encode_task || s.encode_task->pending ||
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
