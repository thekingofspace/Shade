#!/bin/sh
set -eu

repo="thekingofspace/Shade"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
root="$data/shade"

need() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "Installing Shade needs $1. Install it and run this again." >&2
        exit 1
    fi
}

need curl
need tar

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
echo "Open Shade Studio from your app menu or desktop, or run shade-studio."
