# Uke Tablet Controls

The Plasma 6 applet uses the original Fedora desktop and Uke Control.
It performs no direct hardware access.

The original layout and control rows derive from SENEMOS Nabu Tablet Control,
GPL-3.0-or-later, at [commit 71602f1](https://github.com/MCC45TR/nabu-linux-hardware-support/tree/71602f1a9f559f25e71a0979d0d5058579e2697e/desktop/nabu-tablet-controls/plasma).

Uke Control Qt ships this applet under its existing Plasma identifier.
The applet uses UPower for battery and lid status. Its Qt plugin shares the
application's internal display, desktop preference and flashlight clients.
Charging, USB and notification light settings open in the full application.
