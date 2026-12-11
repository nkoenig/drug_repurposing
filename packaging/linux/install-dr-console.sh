#!/usr/bin/env bash
# Installs `dr` and the Evidence Console for the current user and adds a menu
# entry. Needs no root and changes no system setting. Run from the folder
# that holds the two binaries:
#
#   ./install-dr-console.sh
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

for exe in dr dr-console; do
    if [[ ! -x "$here/$exe" ]]; then
        echo "error: $exe was not found beside this script" >&2
        exit 1
    fi
done

mkdir -p "$bin" "$apps"
install -m 755 "$here/dr" "$here/dr-console" "$bin/"
# Exec is a quoted string, so a folder with a space in its name still works.
# Inside the quotes the format escapes these four characters.
exec_path="$(printf '%s' "$bin/dr-console" | sed -e 's/[\\"`$]/\\&/g')"
cat > "$apps/dr-console.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Evidence Console
Exec="$exec_path"
Terminal=false
Categories=Science;
DESKTOP

echo "Installed dr and dr-console to $bin."
echo "Menu entry added: Evidence Console."
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Note: $bin is not on your PATH, so 'dr' will not be found until it is." ;;
esac
