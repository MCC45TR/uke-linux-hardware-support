// SPDX-License-Identifier: MIT
#pragma once

#include <algorithm>
#include <array>
#include <atomic>
#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <new>
#include <system_error>
#include <thread>

namespace irisva {

// The caller has validated both layouts and owns both CPU access intervals.
// Each range contains only visible samples, even when Y and UV are padded.
struct P010Rows {
    std::uint8_t *dst;
    const std::uint8_t *src;
    std::size_t dst_stride, src_stride, bytes, rows;

    void copy() const noexcept {
        if (dst_stride == bytes && src_stride == bytes) {
            std::memcpy(dst, src, bytes * rows);
            return;
        }
        for (std::size_t i = 0; i < rows; ++i)
            std::memcpy(dst + i * dst_stride, src + i * src_stride, bytes);
    }
};

// One transfer at a time under the VA copier's existing serialization.
// Share bounded strips so a slower CPU cannot hold half the picture.
class P010Transfer {
    static constexpr std::size_t strip = 32;
    static constexpr std::size_t max_workers = 3;
    std::array<std::thread, max_workers> workers_;
    std::mutex lock_;
    std::condition_variable work_, idle_;
    std::size_t generation_ = 0, active_ = 0, started_ = 0;
    bool stopping_ = false, tried_ = false, open_ = false;
    P010Rows y_{}, uv_{};
    std::atomic<std::size_t> next_{0};

    void drain() noexcept {
        // Publishing and retiring the two layouts is protected by lock_.
        // The counter only assigns exclusive, non-overlapping row ranges.
        for (;;) {
            std::size_t row = next_.fetch_add(strip, std::memory_order_relaxed);
            if (row >= y_.rows + uv_.rows)
                return;
            const auto end = std::min(row + strip, y_.rows + uv_.rows);
            while (row < end) {
                const auto offset = row < y_.rows ? row : row - y_.rows;
                auto part = row < y_.rows ? y_ : uv_;
                part.rows = std::min(part.rows - offset, end - row);
                part.src += offset * part.src_stride;
                part.dst += offset * part.dst_stride;
                part.copy();
                row += part.rows;
            }
        }
    }

    void run() {
        std::size_t seen = 0;
        std::unique_lock<std::mutex> guard(lock_);
        for (;;) {
            work_.wait(guard, [&] { return stopping_ || (open_ && generation_ != seen); });
            if (stopping_)
                return;
            seen = generation_;
            ++active_;
            guard.unlock();
            drain();
            guard.lock();
            if (!--active_ && !open_)
                idle_.notify_one();
        }
    }

  public:
    static bool eligible(unsigned width, unsigned height) noexcept {
        return width == 3840 && (height == 2160 || height == 2176);
    }

    // Keep any workers already created if resource limits prevent the rest.
    void prepare(std::size_t helpers = max_workers) {
        if (tried_)
            return;
        tried_ = true;
        for (auto &worker : workers_) {
            if (started_ >= helpers)
                break;
            try {
                worker = std::thread(&P010Transfer::run, this);
                ++started_;
            } catch (const std::system_error &) {
                break;
            } catch (const std::bad_alloc &) {
                break;
            }
        }
    }

    ~P010Transfer() {
        if (!started_)
            return;
        {
            std::lock_guard<std::mutex> guard(lock_);
            stopping_ = true;
        }
        work_.notify_all();
        for (auto &worker : workers_)
            if (worker.joinable())
                worker.join();
    }

    bool parallel() const noexcept { return started_ != 0; }

    void copy(P010Rows y, P010Rows uv) {
        if (!parallel()) {
            y.copy();
            uv.copy();
            return;
        }
        std::unique_lock<std::mutex> guard(lock_);
        y_ = y;
        uv_ = uv;
        next_.store(0, std::memory_order_relaxed);
        ++generation_;
        open_ = true;
        guard.unlock();
        work_.notify_all();
        drain();
        guard.lock();
        // A late worker must never access a retired DMA-BUF mapping.
        open_ = false;
        idle_.wait(guard, [this] { return active_ == 0; });
        y_ = {};
        uv_ = {};
    }
};

} // namespace irisva
