// SPDX-License-Identifier: MIT
#pragma once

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

// One outstanding job per serialized VA copier. The worker neither owns a
// buffer nor runs outside the caller's DMA_BUF_SYNC_START / END pair.
class P010Transfer {
    std::mutex lock_;
    std::condition_variable changed_;
    std::thread worker_;
    bool tried_ = false;
    bool stopping_ = false;
    P010Rows job_{};

    void run() {
        std::unique_lock<std::mutex> guard(lock_);
        for (;;) {
            changed_.wait(guard, [this] { return stopping_ || job_.rows; });
            if (stopping_)
                return;
            const P010Rows work = job_;
            guard.unlock();
            work.copy();
            guard.lock();
            job_ = {};
            changed_.notify_one();
        }
    }

  public:
    static bool eligible(unsigned width, unsigned height) noexcept {
        // The coded 2160p surface may include one extra alignment block.
        return width == 3840 && (height == 2160 || height == 2176);
    }

    // Setup is lazy. A sandbox or resource limit can prevent thread creation.
    // In that case keep the same synchronous copy and never retry per frame.
    void prepare() {
        if (tried_)
            return;
        tried_ = true;
        try {
            worker_ = std::thread(&P010Transfer::run, this);
        } catch (const std::system_error &) {
        } catch (const std::bad_alloc &) {
        }
    }

    ~P010Transfer() {
        if (worker_.joinable()) {
            {
                std::lock_guard<std::mutex> guard(lock_);
                stopping_ = true;
            }
            changed_.notify_one();
            worker_.join();
        }
    }

    bool parallel() const noexcept { return worker_.joinable(); }

    void copy(P010Rows y, P010Rows uv) {
        if (!parallel()) {
            y.copy();
            uv.copy();
            return;
        }
        // Split the total row count evenly. UV starts at the actual chroma
        // offset, never at the end of visible Y on an aligned allocation.
        P010Rows first = y;
        first.rows = (y.rows + uv.rows) / 2;
        y.dst += first.rows * y.dst_stride;
        y.src += first.rows * y.src_stride;
        y.rows -= first.rows;
        std::unique_lock<std::mutex> guard(lock_);
        job_ = first;
        guard.unlock();
        changed_.notify_one();
        y.copy();
        uv.copy();
        guard.lock();
        changed_.wait(guard, [this] { return !job_.rows; });
    }
};

} // namespace irisva
