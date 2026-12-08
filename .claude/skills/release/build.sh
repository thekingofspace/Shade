#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
OUT="$ROOT/release/$VERSION"
JOBS="${JOBS:-4}"
WINDOWS_TARGET="x86_64-pc-windows-gnu"
PACKAGES=(-p shade_studio -p shade_player -p shade_server)
BINARIES=(shade_studio shade_player shade_server shade_installer)

rm -rf "$OUT"
mkdir -p "$OUT/linux" "$OUT/windows"

cargo build --release -j "$JOBS" "${PACKAGES[@]}"
cargo build --release -j "$JOBS" --target "$WINDOWS_TARGET" "${PACKAGES[@]}"
cargo build --release -j "$JOBS" -p shade_installer
cargo build --release -j "$JOBS" --target "$WINDOWS_TARGET" -p shade_installer
cargo build --release -j "$JOBS" -p shade_sar
cargo build --release -j "$JOBS" --target "$WINDOWS_TARGET" -p shade_sar

for binary in "${BINARIES[@]}"; do
    cp "target/release/$binary" "$OUT/linux/"
    cp "target/$WINDOWS_TARGET/release/$binary.exe" "$OUT/windows/"
done
cp "target/release/shade_installer" "$OUT/shade-installer-linux-x64"
cp "target/$WINDOWS_TARGET/release/shade_installer.exe" "$OUT/shade-installer-windows-x64.exe"
cp "target/release/shade-sar" "$OUT/shade-sar-linux-x64"
cp "target/$WINDOWS_TARGET/release/shade-sar.exe" "$OUT/shade-sar-windows-x64.exe"

cmake -S lsp-shade -B lsp-shade/build-release -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build lsp-shade/build-release --target Luau.LanguageServer.CLI -j "$JOBS"
cmake -S lsp-shade -B lsp-shade/build-windows -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_SYSTEM_NAME=Windows \
    -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc \
    -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++ \
    -DCMAKE_EXE_LINKER_FLAGS="-static -static-libgcc -static-libstdc++"
cmake --build lsp-shade/build-windows --target Luau.LanguageServer.CLI -j "$JOBS"

cp lsp-shade/build-release/luau-lsp "$OUT/linux/luau-lsp"
cp lsp-shade/build-windows/luau-lsp.exe "$OUT/windows/luau-lsp.exe"

EXTENSION="$ROOT/lsp-shade/editors/code"
mkdir -p "$EXTENSION/bin"
cp lsp-shade/build-release/luau-lsp "$EXTENSION/bin/server"
cp lsp-shade/build-windows/luau-lsp.exe "$EXTENSION/bin/server.exe"
(cd "$EXTENSION" && npm ci && npx --yes @vscode/vsce package --allow-missing-repository -o "$OUT/luau-lsp-shade-$VERSION.vsix")

tar -czf "$OUT/shade-$VERSION-linux-x64.tar.gz" -C "$OUT/linux" .
tar --owner=0 --group=0 --numeric-owner -czf "$OUT/shade-installer-linux-x64.tar.gz" -C "$OUT" shade-installer-linux-x64
(cd "$OUT/windows" && zip -q -r "$OUT/shade-$VERSION-windows-x64.zip" .)
(cd "$OUT" && sha256sum "shade-$VERSION-linux-x64.tar.gz" "shade-$VERSION-windows-x64.zip" "luau-lsp-shade-$VERSION.vsix" shade-installer-linux-x64 shade-installer-windows-x64.exe shade-installer-linux-x64.tar.gz shade-sar-linux-x64 shade-sar-windows-x64.exe > SHA256SUMS)

echo "$OUT"
