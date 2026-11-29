# Executed as root only while activating a new, provider-identified VM.
set -eu
command -v bash >/dev/null
command -v node >/dev/null
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
mkdir -p /workspace

root=$1
owned_dir() {
    [ ! -L "$1" ] && [ -d "$1" ] && [ "$(stat -c '%u:%g:%a' -- "$1")" = "0:0:$2" ]
}
if [ ! -e "$root" ] && [ ! -L "$root" ]; then
    # Publish the marker and directory together. A stopped first bootstrap never
    # leaves a partially initialized namespace in place of a verified one.
    tmp=$(mktemp -d -- "${root}.init.XXXXXXXX")
    trap 'rm -rf --one-file-system -- "$tmp"' EXIT
    chmod 755 -- "$tmp"
    mkdir -m 0755 -- "$tmp/slots"
    printf '%s\n' forge-native-staging-v1 > "$tmp/owner"
    chmod 0444 -- "$tmp/owner"
    mv -T -- "$tmp" "$root"
    trap - EXIT
fi
owned_dir "$root" 755
owned_dir "$root/slots" 755
[ ! -L "$root/owner" ]
[ -f "$root/owner" ]
[ "$(stat -c '%u:%g:%a' -- "$root/owner")" = 0:0:444 ]
[ "$(cat -- "$root/owner")" = forge-native-staging-v1 ]

# The parent is owned by root. Only the runtime can create, rename, or replace
# these slot entries. Files placed inside a slot are temporary by definition.
shopt -s nullglob dotglob
for slot in "$root"/slots/*; do
    [[ ${slot##*/} =~ ^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$ ]]
    owned_dir "$slot" 777
    rm -rf --one-file-system -- "$slot"
done
