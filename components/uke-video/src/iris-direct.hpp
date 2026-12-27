// SPDX-License-Identifier: MIT
#pragma once
#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>

namespace irisva {
// Match the single linear plane negotiated with Iris, including the padded
// luma rows before UV. Never round an imported buffer up to the expected size.
class DirectLayout {
    unsigned pitch_ = 0, target_height_ = 0;
    constexpr DirectLayout(unsigned pitch, unsigned h) : pitch_(pitch), target_height_(h) {}
  public:
    static constexpr unsigned width = 3840, height = 2160, rows = 2176;
    constexpr DirectLayout() = default;
    static constexpr DirectLayout nv12() { return DirectLayout(width, height); }
    static constexpr DirectLayout p010() { return DirectLayout(width * 2, height); }
    static constexpr DirectLayout h26x(unsigned h, bool ten) {
        // Some clients allocate the full HEVC coding tree height. Never
        // infer these extra luma rows from the visible size of a pixmap.
        return h == height || h == rows ? DirectLayout(width * (ten ? 2 : 1), h) : DirectLayout{};
    }
    bool valid() const { return pitch_ != 0; }
    unsigned bytes() const { return pitch_ * rows * 3 / 2; }
    bool capture(unsigned w, unsigned h, unsigned stride, unsigned size) const {
        return valid() && w == width && h == rows && stride == pitch_ && size == bytes();
    }
    template<class M> bool target(const M &m) const {
        return valid() && m.fd >= 0 && !m.data_offset && m.width == width && m.height == target_height_ &&
               m.stride == pitch_ && m.storage_height == rows && m.size == bytes();
    }
};

// The capture index belongs to vb2, never to the client. Only one picture is
// outstanding. Retain the owner through DQBUF, then prefer reusing its mapping
// without extending the lifetime of Chrome's pixmap pool.
template<class M> class DirectSlots {
    std::array<std::weak_ptr<M>, 64> owners_{};
    std::shared_ptr<M> current_;
    DirectLayout layout_;
    unsigned count_ = 0, index_ = 0;
    std::uint64_t token_ = 0;
  public:
    bool start(unsigned count, unsigned minimum, DirectLayout layout) {
        if (!layout.valid() || !count || count < minimum || count > owners_.size() || count_)
            return false;
        layout_ = layout;
        count_ = count;
        return true;
    }
    bool active() const { return count_ != 0; }
    bool busy() const { return bool(current_); }
    unsigned index() const { return index_; }
    bool arm(const std::shared_ptr<M> &m, std::uint64_t token) {
        if (!count_ || current_ || !token || !m || !layout_.target(*m))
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
               fd == m->fd && used == layout_.bytes() && !offset && layout_.target(*m);
    }
    void retire() { current_.reset(); token_ = 0; }
};
} // namespace irisva
