#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Exercise the actual filters, including absent Wayland state at teardown.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -f "$tmp"/{guard.cpp,guard}; rmdir "$tmp"' EXIT
{
cat <<'CPP'
#include <cassert>
namespace KWin {
namespace InputFilterOrder { enum Order { LockScreen, Forward }; }
struct TouchMotionEvent {};
struct TouchUpEvent {};
struct InputEventFilter {
 explicit InputEventFilter(InputFilterOrder::Order) {}
 virtual bool touchMotion(TouchMotionEvent *) {return false;}
 virtual bool touchUp(TouchUpEvent *) {return false;}
};
struct Seat { bool active; bool isTouchSequence() const {return active;} };
struct Server {
 Seat *current;
 bool locked;
 Seat *seat() const {return current;}
 bool isScreenLocked() const {return locked;}
};
Server *server;
Server *waylandServer() {return server;}
}
CPP
sed -n '/^class EmptySeatGuard final/,/^};/p' src/static_laptop/kwin/effect-keyboard.cpp
cat <<'CPP'
int main() {
 using namespace KWin;
 EmptySeatGuard lock(InputFilterOrder::LockScreen), forward(InputFilterOrder::Forward);
 assert(!lock.touchUp(nullptr) && !forward.touchMotion(nullptr));
 Server s{nullptr,true};server=&s;
 assert(!lock.touchMotion(nullptr) && !forward.touchUp(nullptr));
 Seat seat{false};s.current=&seat;
 for (int i=0;i<4;i++) {
  s.locked=i&1;seat.active=i&2;
  assert(lock.touchMotion(nullptr)==(s.locked && !seat.active));
  assert(lock.touchUp(nullptr)==(s.locked && !seat.active));
  assert(forward.touchMotion(nullptr)==!seat.active);
  assert(forward.touchUp(nullptr)==!seat.active);
 }
}
CPP
} >"$tmp/guard.cpp"
g++ -std=c++20 -Wall -Wextra -Werror "$tmp/guard.cpp" -o "$tmp/guard"
"$tmp/guard"
echo 'KWin empty-seat boundary checks passed'
