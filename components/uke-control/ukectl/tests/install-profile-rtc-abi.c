// SPDX-License-Identifier: MIT
#include <linux/rtc.h>
#include <stddef.h>
#include <stdio.h>

_Static_assert(sizeof(struct rtc_time) == 36, "rtc_time size");
_Static_assert(offsetof(struct rtc_time, tm_sec) == 0, "RTC second offset");
_Static_assert(offsetof(struct rtc_time, tm_year) == 20, "RTC year offset");
_Static_assert(offsetof(struct rtc_time, tm_isdst) == 32, "RTC DST offset");
_Static_assert(RTC_RD_TIME == 0x80247009UL, "RTC read request");
_Static_assert(RTC_SET_TIME == 0x4024700aUL, "RTC set request");

int main(void)
{
    puts("RTC calendar size, offsets and the two ioctl request numbers match the Fedora UAPI");
    return 0;
}
