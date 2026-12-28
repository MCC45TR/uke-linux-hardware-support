// SPDX-License-Identifier: MIT
// Run on a private session bus. Only the decoder client's calls are counted.
#include "uke-video-activity.hpp"
#include "uke-video-protocol.hpp"
#include <systemd/sd-bus.h>
#include <atomic>
#include <cassert>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <cstdint>
#include <memory>
#include <thread>

using namespace std::chrono_literals;
using Clock = std::chrono::steady_clock;

static const auto server = std::this_thread::get_id();
static std::atomic<unsigned> calls{0};
static std::atomic<bool> fail_next{false};
static std::atomic<bool> stall{false};
extern "C" int __real_sd_bus_process(sd_bus *, sd_bus_message **);
extern "C" int __wrap_sd_bus_process(sd_bus *bus, sd_bus_message **message) {
    if (std::this_thread::get_id() != server)
        ++calls;
    return __real_sd_bus_process(bus, message);
}

extern "C" int __real_sd_bus_send(sd_bus *, sd_bus_message *, std::uint64_t *);
extern "C" int __wrap_sd_bus_send(sd_bus *bus, sd_bus_message *message, std::uint64_t *cookie) {
    if (std::this_thread::get_id() != server) {
        if (stall.load()) {
            // The first frame has expired before the failure is returned.
            std::this_thread::sleep_for(950ms);
            stall.store(false);
            return -EAGAIN;
        }
        if (fail_next.exchange(false)) return -EAGAIN;
    }
    return __real_sd_bus_send(bus, message, cookie);
}

struct Seen {
    std::uint64_t stream = 0;
    unsigned active = 0, idle = 0;
    bool playing = false;
};

static int report(sd_bus_message *m, void *data, sd_bus_error *) {
    auto &seen = *static_cast<Seen *>(data);
    std::uint64_t id;
    std::uint32_t w, h;
    int active;
    assert(sd_bus_message_read(m, "tuub", &id, &w, &h, &active) > 0);
    assert(id && w == 3840 && h == 2160 && (!seen.stream || id == seen.stream));
    seen.stream = id;
    if (active) {
        ++seen.active;
    } else {
        assert(seen.playing);
        ++seen.idle;
    }
    seen.playing = active;
    return sd_bus_reply_method_return(m, "");
}

int main() {
    sd_bus *bus = nullptr;
    assert(sd_bus_open_user(&bus) >= 0);
    Seen seen;
    const sd_bus_vtable methods[] = {
        SD_BUS_VTABLE_START(0),
        SD_BUS_METHOD("Report", "tuub", "", report, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_VTABLE_END
    };
    assert(sd_bus_add_object_vtable(bus, nullptr, uke::video::path, uke::video::name, methods, &seen) >= 0);
    assert(sd_bus_request_name(bus, uke::video::name, 0) >= 0);
    auto activity = std::make_unique<irisva::VideoActivity>(3840, 2160);
    const auto pump = [&] {
        int result;
        do { result = sd_bus_process(bus, nullptr); } while (result > 0);
        assert(result == 0);
        assert(sd_bus_wait(bus, 10000) >= 0);
    };
    const auto deadline = Clock::now() + 15s;
    unsigned idle_calls = 0;
    for (unsigned cycle = 1; cycle <= 2; ++cycle) {
        const unsigned start = seen.active;
        auto paused = Clock::now();
        while (seen.active < start + 2 && Clock::now() < deadline) {
            paused = Clock::now();
            activity->touch();
            pump();
        }
        assert(seen.playing && seen.active >= start + 2);
        while (seen.playing && Clock::now() < deadline)
            pump();
        assert(seen.idle == cycle && seen.active <= start + 4);
        assert(Clock::now() - paused >= 500ms);
        const auto before = calls.load();
        const auto quiet = Clock::now() + 1100ms;
        while (Clock::now() < quiet)
            pump();
        idle_calls += calls.load() - before;
        assert(!seen.playing && seen.idle == cycle);
    }
    // An expired attempt cannot consume the next burst's retry. A single
    // new frame must be enough to wake the worker and retry delivery.
    const unsigned before = seen.active;
    stall.store(true);
    activity->touch();
    while (stall.load() && Clock::now() < deadline)
        pump();
    const auto settled = Clock::now() + 250ms;
    while (Clock::now() < settled)
        pump();
    assert(!stall.load() && seen.active == before && !seen.playing);
    fail_next.store(true);
    activity->touch();
    while (seen.idle < 3 && Clock::now() < deadline)
        pump();
    assert(!fail_next.load() && seen.active > before && seen.idle == 3 && !seen.playing);
    activity.reset();
    sd_bus_flush_close_unref(bus);
    std::fprintf(stderr, "active=%u idle=%u paused bus calls=%u\n", seen.active, seen.idle, idle_calls);
    assert(idle_calls <= 2);
}
