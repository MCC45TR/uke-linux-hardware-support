// SPDX-License-Identifier: MIT
#pragma once
#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>

namespace irisva {
// Match the single linear plane negotiated with Iris, including the padded
// luma rows before UV. Never round an imported buffer up to the expected size.
struct DirectLayout {
    static constexpr unsigned width = 3840, height = 2160;
    static constexpr unsigned pitch = width * 2, rows = 2176;
    static constexpr unsigned bytes = pitch * rows * 3 / 2;
    static bool capture(unsigned w, unsigned h, unsigned stride, unsigned size) {
        return w == width && h == rows && stride == pitch && size == bytes;
    }
    template<class M> static bool target(const M &m) {
        return m.fd >= 0 && !m.data_offset && m.width == width && m.height == height &&
               m.stride == pitch && m.storage_height == rows && m.size == bytes;
    }
};

// The capture index belongs to vb2, never to the client. Only one picture is
// outstanding. Retain the owner through DQBUF, then prefer reusing its mapping
// without extending the lifetime of Chrome's pixmap pool.
template<class M> class DirectSlots {
    std::array<std::weak_ptr<M>, 64> owners_{};
    std::shared_ptr<M> current_;
    unsigned count_ = 0, index_ = 0;
    std::uint64_t token_ = 0;
  public:
    bool start(unsigned count, unsigned minimum) {
        if (!count || count < minimum || count > owners_.size() || count_)
            return false;
        count_ = count;
        return true;
    }
    bool active() const { return count_ != 0; }
    bool busy() const { return bool(current_); }
    unsigned index() const { return index_; }
    bool arm(const std::shared_ptr<M> &m, std::uint64_t token) {
        if (!count_ || current_ || !token || !m || !DirectLayout::target(*m))
            return false;
        unsigned slot = count_;
        for (unsigned i = 0; i < count_; ++i) {
            auto owner = owners_[i].lock();
            if (owner == m) { slot = i; break; }
            if (!owner && slot == count_)
                slot = i;
        }
        // vb2 permits changing a dequeued slot's backing when the pool grows.
        index_ = slot < count_ ? slot : (index_ + 1) % count_;
        owners_[index_] = current_ = m;
        token_ = token;
        return true;
    }
    bool matches(const std::shared_ptr<M> &m, std::uint64_t token, unsigned index,
                 int fd, unsigned used, unsigned offset) const {
        return current_ && current_ == m && token_ == token && index_ == index &&
               fd == m->fd && used == DirectLayout::bytes && !offset;
    }
    void retire() { current_.reset(); token_ = 0; }
};
} // namespace irisva
