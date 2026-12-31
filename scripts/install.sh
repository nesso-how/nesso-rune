#!/bin/sh
# Installs Nesso on Linux for the person who runs it, or puts the latest version in its place:
#
#   curl -fsSL https://github.com/nesso-how/nesso-rune/releases/latest/download/install.sh | sh
#
# To remove it, without touching the notes: nesso --uninstall-linux

releases=https://github.com/nesso-how/nesso-rune/releases/latest/download

stop() {
    echo "Nesso wasn't installed: $1" >&2
    exit 1
}

# Called on the last line, so a download of this script cut halfway does nothing.
main() {
    [ "$(uname -s)" = Linux ] || stop "this script is only for Linux."
    [ "$(uname -m)" = x86_64 ] || stop "it needs an x64 processor, and this one is $(uname -m)."
    command -v curl >/dev/null || stop "it needs curl. Install it, then try again."
    folder=$(mktemp -d) || stop "there is no place for temporary files."
    trap 'rm -rf "$folder"' EXIT
    echo "Downloading Nesso..."
    curl -fsSL --proto =https "$releases/nesso-linux-x86_64.tar.gz" -o "$folder/nesso.tar.gz" ||
        stop "the download failed."
    tar -xzf "$folder/nesso.tar.gz" -C "$folder" || stop "the download is damaged."
    nesso=$folder/bin/nesso-next
    why=$("$nesso" --version 2>&1 >/dev/null) ||
        stop "it doesn't run on this system, which may be too old. It needs glibc 2.35, as in Ubuntu 22.04 or Debian 12, or later. $why"
    # The window loads these only when it opens, and from the menu nobody would see what it says.
    if [ -n "$WAYLAND_DISPLAY" ]; then needed=libwayland-client.so.0; else needed=libxkbcommon-x11.so.0; fi
    for library in libxkbcommon.so.0 "$needed"; do
        PATH=$PATH:/usr/sbin:/sbin ldconfig -p | grep -qF "$library (libc6,x86-64)" ||
            echo "The window needs $library, which seems to be missing: install its package too." >&2
    done
    # Rune would take the icon from there if this terminal is an AppImage.
    APPDIR='' "$nesso" --install-linux || stop "see the error above."
    echo "Open it from the applications menu. If it was already open, close it and open it again."
    case :$PATH: in
    *:"$HOME/.local/bin":*) ;;
    *)
        echo "For the nesso command, your terminal must also look in ~/.local/bin. On Ubuntu and Debian,"
        echo "log out and in again. Elsewhere, add this line to the settings of your shell:"
        echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
        ;;
    esac
}

main
