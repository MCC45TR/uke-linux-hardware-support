// SPDX-License-Identifier: Apache-2.0

#include "nvt_touch_core.hpp"

#include <iostream>

int main() {
    nvt::Geometry geometry;
    geometry.width = 32000;
    geometry.height = 21360;
    for (int row = 0; row < nvt::kRows; ++row)
        geometry.rows[row] = 12 + row * 53;
    for (int column = 0; column < nvt::kColumns; ++column)
        geometry.columns[column] = 18 + column * 53;
    nvt::TouchCore core(geometry);
    int counter;
    int mode;
    while (std::cin >> counter >> mode) {
        nvt::Matrix matrix{};
        for (int &value : matrix)
            if (!(std::cin >> value))
                return 65;
        if (counter < 0) {
            core.reset();
            counter = -counter - 1;
        }
        const auto result = core.process(matrix, counter, mode);
        std::cout << result.slots.size();
        for (const auto &slot : result.slots)
            std::cout << ' ' << slot.number << ' ' << slot.tracking_id
                      << ' ' << slot.contact.x << ' ' << slot.contact.y;
        std::cout << '\n';
    }
    return std::cin.eof() ? 0 : 65;
}
