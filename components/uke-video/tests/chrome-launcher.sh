#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Run as the build user in an isolated XDG directory. No browser or bus.
set -Eeuo pipefail
umask 077
program=$(realpath "${1:?pass the installed launcher helper}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
export HOME="$PWD/home with spaces"
export XDG_DATA_HOME="$HOME/.local/share"
vendor="$PWD/vendor.desktop"
launcher="$XDG_DATA_HOME/applications/google-chrome.desktop"
mkdir -m700 "$HOME"
# Use a vendor fixture. Derive its legacy hash below.
test "$(grep -cFx 'vendor=/usr/share/applications/google-chrome.desktop' "$program")" = 1
sed 's|^vendor=/usr/share/applications/google-chrome.desktop$|vendor=$PWD/vendor.desktop|' "$program" >fixture
cli() { bash fixture "$@"; }
refuse() { if cli "$@" >response 2>&1; then echo "unexpected success: $*" >&2; exit 1; fi; }
cat >"$vendor" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Google Chrome
Name[tr]=Google Chrome
Comment=Browse the web
Comment[tr]=Web'e göz atın
Icon=google-chrome
Exec=/usr/bin/google-chrome-stable %U
Actions=new-window;new-private-window;
MimeType=text/html;x-scheme-handler/https;

[Desktop Action new-window]
Name=New window
Exec=/usr/bin/google-chrome-stable

[Desktop Action new-private-window]
Name=Incognito
Exec=/usr/bin/google-chrome-stable --incognito
DESKTOP
cp "$vendor" stock
test "$(cli status)" = system
test ! -e "$XDG_DATA_HOME"
refuse enable now
refuse invalid
cli enable
test "$(cli status)" = sdr
test "$(stat -c %a "$launcher")" = 644
desktop-file-validate "$launcher"
flags='--force-color-profile=srgb --enable-features=AllowUndamagedNonrootRenderPassToSkip --disable-features=HdrVideoMetadataPassthrough'
sed "s|^Exec=/usr/bin/google-chrome-stable|Exec=/usr/bin/google-chrome-stable $flags|" stock >expected
tail -n +2 "$launcher" | cmp - expected
cmp "$vendor" stock
# Migration adds the stamp once, even when the current vendor's rendered
# body is identical to the unmarked launcher's entire contents.
legacy=$(sha256sum <expected | cut -d' ' -f1)
sed -i "s/^legacy=.*/legacy=$legacy/" fixture
cp expected "$launcher"
test "$(cli status)" = sdr
cli enable
grep -Fxq "# uke-chrome-video $legacy" "$launcher"
tail -n +2 "$launcher" | cmp - expected
id=$(stat -c %i "$launcher")
cli enable
test "$(stat -c %i "$launcher")" = "$id"
cp "$launcher" managed
echo '# user change' >>"$launcher"
cp "$launcher" custom
refuse enable
refuse disable
refuse status
cmp "$launcher" custom
cp managed "$launcher"
sed -i 's/Name=New window/Name=Open window/' "$vendor"
test "$(cli status)" = refresh
cli enable
grep -Fxq 'Name=Open window' "$launcher"
test "$(cli status)" = sdr
cp stock "$vendor"
cli disable
cli disable
test ! -e "$launcher"
# A pre-existing custom override, symlink or hard link must survive.
cp stock "$launcher"
refuse enable
refuse disable
cmp "$launcher" stock
rm "$launcher"
ln -s "$vendor" "$launcher"
refuse enable
refuse disable
test -L "$launcher"
rm "$launcher"
cp managed "$launcher"
ln "$launcher" hardlink
refuse enable
refuse disable
cmp hardlink managed
rm hardlink "$launcher"
# Simulate the Uke capacity group. Never change a real CPU mask, run a
# browser or touch an active user session during this check.
sed -i -e 's|^board=.*|board=$PWD/board|' \
    -e 's|^cluster=.*|cluster=$PWD/cluster|' \
    -e 's|^allowed=.*|allowed=$PWD/status|' \
    -e 's|^taskset=.*|taskset=$PWD/choose|' \
    -e 's|^    exec "\$binary" |    exec ./capture |' fixture
grep -q '^    exec ./capture ' fixture
grep -Fxq 'taskset=$PWD/choose' fixture
cat >choose <<'SH'
#!/usr/bin/bash
[[ $# == 4 && $1 == --pid && $2 == --cpu-list && $3 == 3-6 && $4 == "$PPID" ]] || exit 2
touch called
test ! -e refused
SH
cat >capture <<'SH'
#!/usr/bin/bash
printf '%s\0' "$@" >args
SH
chmod +x choose capture
printf 'xiaomi,uke\0qcom,sm7675\0' >board
echo '3 4 5 6' >cluster
printf 'Cpus_allowed_list:\t0-7\n' >status
cli efficient
test "$(cli status)" = efficient
id=$(stat -c %i "$launcher")
cli efficient
test "$(stat -c %i "$launcher")" = "$id"
desktop-file-validate "$launcher"
sed 's|^Exec=/usr/bin/google-chrome-stable|Exec=/usr/bin/uke-chrome-video --start-efficient|' stock >expected
tail -n +2 "$launcher" | cmp - expected
url='https://example.org/video?id=1&autoplay=1'
cli --start-efficient --incognito "$url"
test -f called
read -r -a base <<<"$flags"
read -r -a tuned <<<"$flags,OnBeginFrameThrottleVideo"
printf '%s\0' "${tuned[@]}" --incognito "$url" | cmp - args
touch refused
cli --start-efficient "$url"
printf '%s\0' "${base[@]}" "$url" | cmp - args
rm called refused
printf 'Cpus_allowed_list:\t1-7\n' >status
cli --start-efficient "$url"
test ! -e called
printf '%s\0' "${base[@]}" "$url" | cmp - args
printf 'Cpus_allowed_list:\t0-7\n' >status
echo '3 4 5' >cluster
cli --start-efficient --incognito
test ! -e called
printf '%s\0' "${base[@]}" --incognito | cmp - args
echo '3 4 5 6' >cluster
printf 'another,board\0qcom,sm7675\0' >board
refuse efficient
cli --start-efficient
test ! -e called
printf '%s\0' "${base[@]}" | cmp - args
cli enable
test "$(cli status)" = sdr
cli disable
test ! -e "$launcher"
# Validate all action groups before changing anything.
for change in '/^Exec=.*%U/d' 's/ --incognito/ --flag/' '/^Icon=/a DBusActivatable=true' \
              's/^Exec=\/usr\/bin/Exec=\/tmp/' '/^Exec=.*%U/p' 's/^Exec=/Exec =/'; do
    sed "$change" stock >"$vendor"
    refuse enable
    test ! -e "$launcher"
done
cp stock "$vendor"
unset XDG_DATA_HOME
cli enable
test -f "$launcher"
mv "$vendor" absent
cli disable
test ! -e "$launcher"
cmp stock absent
echo 'Chrome launcher checks passed'

# Never touch real Chrome configuration, including during RPM builds.
cp stock "$vendor"
refuse cast-pin
refuse cast-unpin
refuse cast-status
test ! -e "$launcher"
sed -e 's|^vendor=.*|vendor=$PWD/vendor.desktop|' \
    -e 's|^policy_base=/etc$|policy_base=$PWD/policy|' \
    -e 's|^    local owner=0$|    local owner=$EUID|' \
    -e 's|^binary=.*|binary=/usr/bin/google-chrome-stable|' \
    -e 's|^display=.*|display=$PWD/controls|' "$program" >fixture
test "$(grep -cFx 'policy_base=$PWD/policy' fixture)" = 1
refuse shortcut
test ! -e "$launcher"
touch controls
chmod 700 controls
test "$(cli shortcut)" = miracast
test "$(cli status)" = miracast
desktop-file-validate "$launcher"
grep -Fxq 'Actions=new-window;new-private-window;uke-miracast;' "$launcher"
grep -Fxq 'Exec=/usr/bin/uke-control-qt --topic display' "$launcher"
grep -Fxq 'Name[tr]=Miracast ile pencere yansıt' "$launcher"
grep '^Exec=/usr/bin/google-chrome-stable' "$launcher" | cmp - <(grep '^Exec=' stock)
inode=$(stat -c %i "$launcher")
cli shortcut
test "$(stat -c %i "$launcher")" = "$inode"
cli enable
test "$(cli status)" = sdr
test "$(grep -Fc '[Desktop Action uke-miracast]' "$launcher")" = 1
cli shortcut
grep -Fxq "Exec=/usr/bin/google-chrome-stable $flags %U" "$launcher"
cli disable
sed 's/Actions=new-window;/Actions=unexpected;/' stock >"$vendor"
refuse shortcut
test ! -e "$launcher"
cp stock "$vendor"
printf 'custom\n' >"$launcher"
refuse shortcut
grep -Fxq custom "$launcher"
rm "$launcher"

sed -i 's|^binary=.*|binary=$PWD/browser|' fixture
mkdir -m 755 policy
touch browser
chmod 700 browser
dir=$PWD/policy/opt/chrome/policies/managed
pin=$dir/uke-cast-toolbar.json
test "$(cli cast-status)" = default
test ! -e "$dir"
test "$(cli cast-pin)" = pinned
test "$(cli cast-status)" = pinned
test "$(stat -c %a:%h "$pin")" = 644:1
jq -e '. == {"ShowCastIconInToolbar":true}' "$pin" >/dev/null
inode=$(stat -c %i "$pin")
cli cast-pin
test "$(stat -c %i "$pin")" = "$inode"
echo '{}' >"$pin"
refuse cast-unpin
refuse cast-pin
grep -Fxq '{}' "$pin"
rm "$pin"
ln -s "$vendor" "$pin"
refuse cast-pin
refuse cast-unpin
cmp "$vendor" stock
unlink "$pin"
for v in '{"EnableMediaRouter":false}' '{"ShowCastIconInToolbar":false}' 'invalid' '[]';do
    echo "$v" >"$dir/existing.json"
    refuse cast-pin
    test ! -e "$pin"
done
echo '{"EnableMediaRouter":true}' >"$dir/existing.json"
cli cast-pin
cli cast-unpin
test "$(cli cast-unpin)" = default
test ! -e "$pin"
grep -Fxq '{"EnableMediaRouter":true}' "$dir/existing.json"
mv "$dir" old-dir
ln -s "$PWD/old-dir" "$dir"
refuse cast-pin
test ! -e old-dir/uke-cast-toolbar.json
echo 'Cast policy and Miracast desktop action checks passed'
