# Preferred audio fallbacks

Uke Control supports separate optional fallback orders for WirePlumber's default
playback sink and capture source. Connected manual selections and WirePlumber's
remembered selections take precedence. Applications with an explicit route retain
their WirePlumber linking policy.

Use `wpctl status -n` to find the connected sink and source names. Save the
preferred names in `~/.config/wireplumber/wireplumber.conf.d/99-uke-audio-fallback.conf`.
Set either list independently.

```ini
uke.playback-fallback = [
  "usb_dock_sink_name"
  "displayport_sink_name"
  "internal_sink_name"
]
uke.capture-fallback = [
  "usb_microphone_source_name"
  "internal_microphone_source_name"
]
```

The next WirePlumber start reads the lists. When a default device disappears,
applications following that default can move to the next available choice. For
capture, list only microphones you want default recording applications to use.
Playback monitor candidates, ambiguous source names and smart filters are skipped
by the capture list. When the lists have no eligible candidate, WirePlumber uses
its normal priorities. Remove the configuration file to restore those priorities
on the next WirePlumber start.

To keep playback on the current fallback while a preferred dock or headset
reconnects, add this optional setting to the same file.

```ini
uke.playback-return = { delay-ms = 1200 }
```

When another listed playback sink remains available, the preferred sink must
remain available for the configured delay before it takes over. Losing the
current sink triggers immediate failover. You can set an integer from 0 to
5000 milliseconds. Omitting the setting or using 0 selects immediate return.
