/* SPDX-License-Identifier: MIT */
#define _XOPEN_SOURCE_EXTENDED 1
#include <ncursesw/curses.h>
#include <stddef.h>
#include <stdint.h>
#include <wchar.h>

_Static_assert(sizeof(wchar_t) == 4 && sizeof(wint_t) == 4, "wide terminal characters");
_Static_assert(sizeof(attr_t) == 4 && sizeof(mmask_t) == 4, "wide terminal masks");
_Static_assert(sizeof(MEVENT) == 20 && _Alignof(MEVENT) == 4, "mouse event size and alignment");
_Static_assert(offsetof(MEVENT, x) == 4 && offsetof(MEVENT, y) == 8 &&
               offsetof(MEVENT, z) == 12 && offsetof(MEVENT, bstate) == 16, "mouse event layout");
_Static_assert(BUTTON1_RELEASED == 1 && BUTTON1_PRESSED == 2 &&
               BUTTON4_PRESSED == (2U << 15) && BUTTON5_PRESSED == (2U << 20) &&
               REPORT_MOUSE_POSITION == (8U << 25), "mouse masks");
_Static_assert(A_BOLD == (1U << 21) && A_REVERSE == (1U << 18), "text attributes");
_Static_assert(KEY_CODE_YES == 0400 && KEY_MOUSE == 0631 && KEY_RESIZE == 0632, "input tags");
_Static_assert(KEY_DOWN == 0402 && KEY_UP == 0403 && KEY_LEFT == 0404 &&
               KEY_RIGHT == 0405 && KEY_HOME == 0406 && KEY_BACKSPACE == 0407 &&
               KEY_DC == 0512 && KEY_NPAGE == 0522 && KEY_PPAGE == 0523 &&
               KEY_ENTER == 0527 && KEY_BTAB == 0541 && KEY_END == 0550 &&
               KEY_F(1) == 0411 && KEY_F(63) == 0507, "navigation keys");
