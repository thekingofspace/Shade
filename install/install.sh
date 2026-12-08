#!/bin/sh
set -eu

repo="${SHADE_UPDATE_REPO:-thekingofspace/Shade}"
api="${SHADE_UPDATE_API:-https://api.github.com}"
web="${SHADE_UPDATE_WEB:-https://github.com}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
root="${SHADE_INSTALL_DIR:-$data/shade}"
command_dir="${SHADE_COMMAND_DIR:-$HOME/.local/bin}"
menu_dir="${SHADE_MENU_DIR:-$data/applications}"
icons="${SHADE_ICONS_DIR:-$data/icons/hicolor/256x256/apps}"
config="${SHADE_INSTALLER_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/shade-installer}"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
rustup_dist="${SHADE_RUSTUP_DIST:-https://static.rust-lang.org/rustup/dist}"
record="$root/install.json"
sar_asset="shade-sar-linux-x64"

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

choice() {
    case "$1" in
        1 | y | Y | yes | YES | true | on) echo 1 ;;
        0 | n | N | no | NO | false | off) echo 0 ;;
        "") echo "" ;;
        *)
            echo "$2 must be 1 (install it) or 0 (skip it)." >&2
            return 1
            ;;
    esac
}

can_ask() {
    (: </dev/tty) 2>/dev/null
}

ask() {
    printf '%s ' "$1"
    answer=""
    read -r answer </dev/tty || answer=""
    case "$answer" in
        y* | Y*) echo 1 >&3 ;;
        n* | N*) echo 0 >&3 ;;
        *) echo "$2" >&3 ;;
    esac
}

asked() {
    ask "$1" "$2" 3>&1 >/dev/tty
}

recorded() {
    [ -f "$record" ] && sed -n "s/^ *\"$1\": *\"\{0,1\}\([^\",]*\)\"\{0,1\},\{0,1\} *$/\1/p" "$record" | head -n 1
}

record_set() {
    mkdir -p "$root"
    if [ ! -f "$record" ]; then
        legacy_studio=false
        legacy_version=""
        if [ -x "$root/bin/shade_studio" ]; then
            legacy_studio=true
            legacy_version=$(cat "$root/version" 2>/dev/null || true)
        fi
        printf '{\n  "version": "%s",\n  "tag": "%s",\n  "studio": %s,\n  "sar": false,\n  "sar_version": ""\n}\n' "$legacy_version" "${legacy_version:+v$legacy_version}" "$legacy_studio" >"$record"
    fi
    if grep -q "^ *\"$1\": " "$record"; then
        sed "s|^\( *\"$1\": *\)[^,]*|\1$2|" "$record" >"$record.tmp"
    else
        awk -v line="  \"$1\": $2," 'NR == 1 { print; print line; next } { print }' "$record" >"$record.tmp"
    fi
    mv "$record.tmp" "$record"
}

json_string() {
    printf '"%s"' "$(printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g')"
}

studio_installed=0
if [ -x "$root/bin/shade_studio" ] && [ "$(recorded studio)" != "false" ]; then
    studio_installed=1
fi
sar_installed=0
if [ -x "$root/bin/shade-sar" ] && { [ "$(recorded sar)" = "true" ] || [ ! -f "$record" ]; }; then
    sar_installed=1
fi

install_studio=$(choice "${SHADE_INSTALL_STUDIO:-}" SHADE_INSTALL_STUDIO) || exit 1
install_sar=$(choice "${SHADE_INSTALL_SAR:-}" SHADE_INSTALL_SAR) || exit 1
install_rust=$(choice "${SHADE_INSTALL_RUST:-}" SHADE_INSTALL_RUST) || exit 1

if [ -z "$install_studio" ]; then
    if [ "$studio_installed" = 1 ]; then
        install_studio=1
    elif can_ask; then
        install_studio=$(asked 'Install Shade Studio (the editor, player, server and engine source)? [Y/n]' 1)
    else
        install_studio=1
    fi
fi
if [ -z "$install_sar" ]; then
    if [ "$sar_installed" = 1 ]; then
        install_sar=1
    elif can_ask; then
        install_sar=$(asked 'Also install shade-sar, the command that builds .sar mods from a folder? [y/N]' 0)
    else
        install_sar=0
    fi
fi
rust_found=0
if have_rust; then
    rust_found=1
fi
if [ -z "$install_rust" ]; then
    if [ "$rust_found" = 1 ]; then
        install_rust=0
    elif can_ask; then
        if [ "$install_studio" = 1 ]; then
            install_rust=$(asked "$(printf 'Shade compiles games with Rust (cargo), which was not found.\nInstall Rust with rustup now (stable, minimal profile, into %s)? [Y/n]' "$cargo_home")" 1)
        else
            install_rust=$(asked "Rust (cargo) was not found. Install it with rustup now (into $cargo_home)? [y/N]" 0)
        fi
    elif [ "$install_studio" = 1 ]; then
        echo "Rust (cargo) was not found, so it will be installed with rustup. Set SHADE_INSTALL_RUST=0 to skip it."
        install_rust=1
    else
        install_rust=0
    fi
fi

if [ "$install_studio" = 0 ] && [ "$install_sar" = 0 ] && [ "$install_rust" = 0 ]; then
    echo "Nothing to install: Shade Studio, shade-sar and Rust were all left out."
    exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        return 1
    fi
}

status=0
tag=""
version=""
release_json=""
asset_url() {
    printf '%s' "$release_json" | grep -o '"browser_download_url": *"[^"]*"' | sed 's/^"browser_download_url": *"//; s/"$//' | grep "/$1\$" | head -n 1
}

if [ "$install_studio" = 1 ] || [ "$install_sar" = 1 ]; then
    release_json=$(curl -fsSL "$api/repos/$repo/releases/latest")
    tag=$(printf '%s' "$release_json" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
    if [ -z "$tag" ]; then
        echo "Could not find the latest Shade release on GitHub." >&2
        exit 1
    fi
    version="${tag#v}"
    mkdir -p "$root"
fi

if [ "$install_studio" = 1 ]; then
    previous=""
    if [ -f "$root/version" ]; then
        previous=$(cat "$root/version")
    fi
    if pgrep -f "$root/bin/shade_studio" >/dev/null 2>&1; then
        echo "Close Shade Studio and run this again." >&2
        exit 1
    fi
    if [ "$previous" = "$version" ] && [ -x "$root/bin/shade_studio" ] && [ -d "$root/source" ]; then
        echo "Shade $version is already installed and up to date."
    else
        archive_url=$(asset_url "shade-$version-linux-x64.tar.gz")
        if [ -z "$archive_url" ]; then
            archive_url="$web/$repo/releases/download/$tag/shade-$version-linux-x64.tar.gz"
        fi
        echo "Downloading Shade $version..."
        curl -fL --progress-bar "$archive_url" -o "$work/shade.tar.gz"
        mkdir -p "$work/bin"
        tar -xzf "$work/shade.tar.gz" -C "$work/bin"
        if [ -f "$root/bin/shade-sar" ]; then
            cp -p "$root/bin/shade-sar" "$work/bin/shade-sar"
        fi
        rm -rf "$root/bin"
        mv "$work/bin" "$root/bin"

        echo "Fetching the engine source..."
        if command -v git >/dev/null 2>&1 && [ -z "${SHADE_UPDATE_NO_GIT:-}" ]; then
            if [ ! -d "$root/source/.git" ]; then
                rm -rf "$root/source"
                git -c init.defaultBranch=main init --quiet "$root/source"
                git -C "$root/source" remote add origin "$web/$repo.git"
            fi
            git -C "$root/source" fetch --quiet --depth 1 origin "refs/tags/$tag:refs/tags/$tag"
            git -C "$root/source" -c advice.detachedHead=false checkout --quiet --force "$tag"
        else
            curl -fsSL "$web/$repo/archive/refs/tags/$tag.tar.gz" -o "$work/source.tar.gz"
            mkdir -p "$work/source"
            tar -xzf "$work/source.tar.gz" -C "$work/source" --strip-components 1
            rm -rf "$root/source"
            mv "$work/source" "$root/source"
        fi
        echo "$version" >"$root/version"
    fi
    record_set version "\"$version\""
    record_set tag "\"$tag\""
    record_set studio true

    mkdir -p "$icons" "$menu_dir"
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
    printf '%s' "$entry" >"$menu_dir/shade-studio.desktop"

    desktop="${SHADE_DESKTOP_DIR:-}"
    if [ -n "$desktop" ]; then
        mkdir -p "$desktop"
    else
        if command -v xdg-user-dir >/dev/null 2>&1; then
            desktop=$(xdg-user-dir DESKTOP 2>/dev/null || true)
        fi
        if [ -z "$desktop" ] || [ "$desktop" = "$HOME" ]; then
            desktop="$HOME/Desktop"
        fi
    fi
    if [ -d "$desktop" ]; then
        printf '%s' "$entry" >"$desktop/shade-studio.desktop"
        chmod +x "$desktop/shade-studio.desktop"
        if command -v gio >/dev/null 2>&1; then
            gio set "$desktop/shade-studio.desktop" metadata::trusted true 2>/dev/null || true
        fi
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$menu_dir" >/dev/null 2>&1 || true
    fi

    mkdir -p "$command_dir"
    ln -sf "$root/bin/shade_studio" "$command_dir/shade-studio"

    if [ -n "$previous" ] && [ "$previous" != "$version" ]; then
        echo "Updated Shade from $previous to $version."
    else
        echo "Shade $version is installed."
    fi
fi

install_sar_file() {
    sar_url=$(asset_url "$sar_asset")
    if [ -z "$sar_url" ]; then
        if [ -x "$root/bin/shade-sar" ]; then
            echo "The $tag release has no shade-sar download, so the installed shade-sar was kept."
            return 0
        fi
        echo "The $tag release has no shade-sar download, so shade-sar was not installed."
        return 1
    fi
    if [ "$(recorded sar_version)" = "$version" ] && [ -x "$root/bin/shade-sar" ]; then
        echo "shade-sar $version is already installed."
        return 0
    fi
    sums_url=$(asset_url SHA256SUMS)
    echo "Downloading shade-sar $version..."
    curl -fsSL "$sums_url" -o "$work/SHA256SUMS" || return 1
    curl -fL --progress-bar "$sar_url" -o "$work/shade-sar" || return 1
    expected=$(awk -v name="$sar_asset" '$2 == name || $2 == "*" name { print $1; exit }' "$work/SHA256SUMS")
    if ! actual=$(sha256 "$work/shade-sar"); then
        echo "Checking shade-sar needs sha256sum or shasum." >&2
        return 1
    fi
    if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
        echo "shade-sar failed its SHA-256 check ($actual, expected ${expected:-nothing in SHA256SUMS}), so it was not installed." >&2
        return 1
    fi
    chmod 755 "$work/shade-sar"
    mkdir -p "$root/bin"
    mv -f "$work/shade-sar" "$root/bin/shade-sar"
    record_set sar true
    record_set sar_version "\"$version\""
    if [ ! -f "$root/version" ] && [ ! -x "$root/bin/shade_studio" ]; then
        record_set studio false
    fi
    echo "shade-sar $version is installed in $root/bin/shade-sar."
}

if [ "$install_sar" = 1 ]; then
    if install_sar_file; then
        mkdir -p "$command_dir"
        if [ -e "$command_dir/shade-sar" ] && [ ! -L "$command_dir/shade-sar" ]; then
            echo "$command_dir/shade-sar already exists and isn't a link, so the shade-sar command was not added. Run $root/bin/shade-sar directly."
        elif [ -L "$command_dir/shade-sar" ] && [ "$(readlink "$command_dir/shade-sar")" = "$root/bin/shade-sar" ]; then
            :
        else
            ln -sf "$root/bin/shade-sar" "$command_dir/shade-sar"
            echo "Open a new terminal to use the shade-sar command."
            case ":$PATH:" in
                *":$command_dir:"*) ;;
                *) echo "$command_dir is not on your PATH, so add it there to run shade-sar by name." ;;
            esac
        fi
    else
        echo "shade-sar was not installed. Rerun this with SHADE_INSTALL_SAR=1 to try again." >&2
        status=1
    fi
fi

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
            mkdir -p "$config"
            printf '{\n  "cargo_home": %s,\n  "rustup_home": %s,\n  "installed_at": %s\n}\n' "$(json_string "$cargo_home")" "$(json_string "$rustup_home")" "$(date +%s)" >"$config/rust.json" || true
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

if [ "$install_rust" = 1 ]; then
    if [ "$rust_found" = 1 ]; then
        echo "Rust is already installed."
    elif ! setup_rust; then
        echo "Rust was not installed. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with SHADE_INSTALL_RUST=1." >&2
        status=1
    fi
elif [ "$rust_found" = 0 ] && [ "$install_studio" = 1 ]; then
    echo "Rust (cargo) was not installed. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with SHADE_INSTALL_RUST=1."
fi

if [ "$install_studio" = 1 ]; then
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
fi
exit "$status"
