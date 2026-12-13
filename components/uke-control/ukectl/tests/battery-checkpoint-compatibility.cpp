// SPDX-License-Identifier: MIT
#include "../../../uke-platform-runtime/src/battery/model.hpp"
#include <cassert>
#include <limits>
#include <string_view>

int main(int argc, char **argv)
{
    assert(argc == 3);
    if (std::string_view(argv[1]) == "write") {
        uke::battery::EfcState state;
        state.sequence = 42;
        state.battery_id = "1234";
        state.boot_id = "abcd";
        state.epoch = "0001";
        state.reference_uah = 8000000.0;
        state.discharge_uah = 12000.125;
        state.covered_seconds = 30.0;
        state.uncovered_seconds = 60.0;
        state.last_boottime_ns = 31000000000;
        state.last_monotonic_ns = 31000000000;
        state.last_current_ua = -500000.0;
        uke::battery::save_checkpoint(argv[2], state);
    } else {
        assert(std::string_view(argv[1]) == "read");
        const auto state = uke::battery::load_checkpoint(argv[2]);
        assert(state && state->sequence == 43 && state->battery_id == "1234");
        assert(state->boot_id == "abcd" && state->epoch == "0001");
        assert(state->reference_uah == 8000000.0 && state->discharge_uah == 12000.125);
        assert(state->covered_seconds == 30.0 && state->uncovered_seconds == 60.0);
        assert(state->last_boottime_ns == 31000000000 && state->last_monotonic_ns == 31000000000);
        assert(state->last_current_ua == std::numeric_limits<double>::denorm_min());
    }
}
