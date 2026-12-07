#!/bin/sh
set -eu

repo="thekingofspace/Shade"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
root="$data/shade"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
rustup_dist="${SHADE_RUSTUP_DIST:-https://static.rust-lang.org/rustup/dist}"

need() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "Installing Shade needs $1. Install it and run this again." >&2
        exit 1
    fi
}

need curl
need tar

have_rust() {
    for folder in "" "$cargo_home/bin/"; do
        if [ -z "$folder" ]; then
            command -v cargo >/dev/null 2>&1 || continue
        fi
        if RUSTUP_AUTO_INSTALL=0 "${folder}cargo" --version >/dev/null 2>&1 && RUSTUP_AUTO_INSTALL=0 "${folder}rustc" --version >/dev/null 2>&1; then
            return 0
        fi
    done
    return 1
}

install_rust=""
case "${SHADE_INSTALL_RUST:-}" in
    1 | y | Y | yes | YES | true | on) install_rust=1 ;;
    0 | n | N | no | NO | false | off) install_rust=0 ;;
    "") ;;
    *)
        echo "SHADE_INSTALL_RUST must be 1 (install Rust) or 0 (skip it)." >&2
        exit 1
        ;;
esac
rust_found=0
if have_rust; then
    rust_found=1
fi
if [ -z "$install_rust" ]; then
    if [ "$rust_found" = 1 ]; then
        install_rust=0
    elif (: </dev/tty) 2>/dev/null; then
        printf 'Shade compiles games with Rust (cargo), which was not found.\nInstall Rust with rustup now (stable, minimal profile, into %s)? [Y/n] ' "$cargo_home"
        answer=""
        read -r answer </dev/tty || answer=""
        case "$answer" in
            n* | N*) install_rust=0 ;;
            *) install_rust=1 ;;
        esac
    else
        echo "Rust (cargo) was not found, so it will be installed with rustup. Set SHADE_INSTALL_RUST=0 to skip it."
        install_rust=1
    fi
fi

tag=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
if [ -z "$tag" ]; then
    echo "Could not find the latest Shade release on GitHub." >&2
    exit 1
fi
version="${tag#v}"
previous=""
if [ -f "$root/version" ]; then
    previous=$(cat "$root/version")
fi

if pgrep -f "$root/bin/shade_studio" >/dev/null 2>&1; then
    echo "Close Shade Studio and run this again." >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
mkdir -p "$root"

if [ "$previous" = "$version" ] && [ -x "$root/bin/shade_studio" ] && [ -d "$root/source" ]; then
    echo "Shade $version is already installed and up to date."
else
    echo "Downloading Shade $version..."
    curl -fL --progress-bar "https://github.com/$repo/releases/download/$tag/shade-$version-linux-x64.tar.gz" -o "$work/shade.tar.gz"
    mkdir -p "$work/bin"
    tar -xzf "$work/shade.tar.gz" -C "$work/bin"
    rm -rf "$root/bin"
    mv "$work/bin" "$root/bin"

    echo "Fetching the engine source..."
    if command -v git >/dev/null 2>&1; then
        if [ ! -d "$root/source/.git" ]; then
            rm -rf "$root/source"
            git -c init.defaultBranch=main init --quiet "$root/source"
            git -C "$root/source" remote add origin "https://github.com/$repo.git"
        fi
        git -C "$root/source" fetch --quiet --depth 1 origin "refs/tags/$tag:refs/tags/$tag"
        git -C "$root/source" -c advice.detachedHead=false checkout --quiet --force "$tag"
    else
        curl -fsSL "https://github.com/$repo/archive/refs/tags/$tag.tar.gz" -o "$work/source.tar.gz"
        mkdir -p "$work/source"
        tar -xzf "$work/source.tar.gz" -C "$work/source" --strip-components 1
        rm -rf "$root/source"
        mv "$work/source" "$root/source"
    fi
    echo "$version" > "$root/version"
fi

icons="$data/icons/hicolor/256x256/apps"
mkdir -p "$icons" "$data/applications"
curl -fsSL "https://raw.githubusercontent.com/$repo/$tag/crates/shade_studio/assets/icon.png" -o "$icons/shade-studio.png" || true

entry="[Desktop Entry]
Type=Application
Name=Shade Studio
Comment=Shade game engine editor
Exec=\"$root/bin/shade_studio\"
Icon=shade-studio
Terminal=false
Categories=Development;IDE;
StartupWMClass=shade-studio
"
printf '%s' "$entry" > "$data/applications/shade-studio.desktop"

desktop=""
if command -v xdg-user-dir >/dev/null 2>&1; then
    desktop=$(xdg-user-dir DESKTOP 2>/dev/null || true)
fi
if [ -z "$desktop" ] || [ "$desktop" = "$HOME" ]; then
    desktop="$HOME/Desktop"
fi
if [ -d "$desktop" ]; then
    printf '%s' "$entry" > "$desktop/shade-studio.desktop"
    chmod +x "$desktop/shade-studio.desktop"
    if command -v gio >/dev/null 2>&1; then
        gio set "$desktop/shade-studio.desktop" metadata::trusted true 2>/dev/null || true
    fi
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data/applications" >/dev/null 2>&1 || true
fi

mkdir -p "$HOME/.local/bin"
ln -sf "$root/bin/shade_studio" "$HOME/.local/bin/shade-studio"

if [ -n "$previous" ] && [ "$previous" != "$version" ]; then
    echo "Updated Shade from $previous to $version."
else
    echo "Shade $version is installed."
fi

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        return 1
    fi
}

setup_rust() {
    init="$work/rustup-init"
    url="$rustup_dist/x86_64-unknown-linux-gnu/rustup-init"
    echo "Downloading rustup-init..."
    curl -fsSL "$url.sha256" -o "$init.sha256" || return 1
    curl -fL --progress-bar "$url" -o "$init" || return 1
    expected=$(cut -d ' ' -f 1 <"$init.sha256")
    if ! actual=$(sha256 "$init"); then
        echo "Checking rustup-init needs sha256sum or shasum." >&2
        return 1
    fi
    if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
        echo "rustup-init failed its SHA-256 check ($actual, expected $expected), so it was not run." >&2
        return 1
    fi
    chmod +x "$init" || return 1
    fresh=0
    if [ ! -e "$cargo_home" ] && [ ! -e "$rustup_home" ]; then
        fresh=1
    fi
    set -- -y --profile minimal --default-toolchain stable
    if [ "$fresh" = 0 ]; then
        set -- "$@" --no-modify-path
    fi
    echo "Installing Rust with rustup..."
    if RUSTUP_INIT_SKIP_PATH_CHECK=yes "$init" "$@" && RUSTUP_AUTO_INSTALL=0 "$cargo_home/bin/cargo" --version; then
        if [ "$fresh" = 0 ]; then
            echo "$cargo_home/bin was not added to PATH because $cargo_home already existed. Shade Studio finds cargo there."
        else
            echo "Open a new terminal to use cargo there; Shade Studio finds it either way."
        fi
        return 0
    fi
    if [ "$fresh" = 1 ]; then
        echo "Removing the unfinished Rust install..."
        if [ -x "$cargo_home/bin/rustup" ]; then
            "$cargo_home/bin/rustup" self uninstall -y >/dev/null 2>&1 || true
        fi
        rm -rf "$cargo_home" "$rustup_home"
    fi
    return 1
}

status=0
if [ "$install_rust" = 1 ]; then
    if [ "$rust_found" = 1 ]; then
        echo "Rust is already installed."
    elif ! setup_rust; then
        echo "Rust was not installed. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with SHADE_INSTALL_RUST=1." >&2
        status=1
    fi
elif [ "$rust_found" = 0 ]; then
    echo "Rust (cargo) was not installed. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with SHADE_INSTALL_RUST=1."
fi

missing=""
command -v cc >/dev/null 2>&1 || missing="$missing cc"
command -v c++ >/dev/null 2>&1 || missing="$missing c++"
if command -v pkg-config >/dev/null 2>&1; then
    pkg-config --exists alsa || missing="$missing ALSA"
    pkg-config --exists libudev || missing="$missing udev"
else
    missing="$missing pkg-config"
fi
if [ -n "$missing" ]; then
    distro=$( (. /etc/os-release && echo "${ID:-} ${ID_LIKE:-}") 2>/dev/null || true)
    echo "Compiling games also needs a C/C++ compiler, pkg-config and the ALSA and udev headers. Missing:$missing. Install them with:"
    case " $distro " in
        *" debian "* | *" ubuntu "*) echo "  sudo apt install build-essential pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0 libwayland-dev libxkbcommon-dev" ;;
        *" arch "*) echo "  sudo pacman -S --needed base-devel pkgconf libx11 alsa-lib systemd-libs libxcursor libxrandr libxi wayland libxkbcommon" ;;
        *" fedora "*) echo "  sudo dnf install gcc gcc-c++ pkgconf-pkg-config libX11-devel alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel" ;;
        *" suse "* | *" opensuse "*) echo "  sudo zypper install gcc gcc-c++ pkg-config libX11-devel alsa-lib-devel libudev-devel wayland-devel libxkbcommon-devel" ;;
        *) echo "  your package manager's C/C++ compiler, pkg-config, ALSA and udev development packages (see https://thekingofspace.github.io/Shade/#/getting-started)" ;;
    esac
fi

echo "Open Shade Studio from your app menu or desktop, or run shade-studio."
exit "$status"
