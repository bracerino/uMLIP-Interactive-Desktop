#!/usr/bin/env bash
# Make the installers in out/: package.sh [linux] [windows]     (run on Linux, after ./build.sh)
# Needs cargo-zigbuild and zig (one binary for old and new Linux, and for Windows),
# makensis (package nsis) for Windows, dpkg-deb for Ubuntu/Debian.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export PATH="$HOME/.cargo/bin:$PATH"
UV=0.14.0
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
T=${CARGO_TARGET_DIR:-target}; W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; mkdir -p out
[ -f dist/index.html ] || ./build.sh
stage() {   # folder, system
  mkdir -p "$1"; cp -r dist "$1/"; mkdir -p "$1/envs/lock"; cp envs/families.json "$1/envs/"; mkdir -p "$1/envs/gpumd"; cp envs/gpumd/build.py "$1/envs/gpumd/"; cp envs/lock/*-"$2"-*.txt "$1/envs/lock/"
  tar c --exclude=__pycache__ --exclude=pageviews.json python | tar x -C "$1"; cp packaging/icon.png "$1/"; echo "$V" > "$1/installed"
}
uv() {      # wheel tag, program, target
  python3 -m venv "$W/v" 2>/dev/null; "$W/v/bin/pip" download -q --no-deps --only-binary :all: --platform "$1" -d "$W/uv-$1" "uv==$UV"
  python3 -I -m zipfile -e "$W/uv-$1"/*.whl "$W/uv-$1/x"; install -m755 "$W/uv-$1"/x/*/scripts/"$2" "$3"
}
for s in ${@:-linux windows}; do
  if [ "$s" = linux ]; then
    cargo zigbuild --release -p umlip-rust --target x86_64-unknown-linux-gnu.2.28
    R="$W/deb"; A="$R/opt/umlip-interactive"; stage "$A" linux
    install -m755 "$T/x86_64-unknown-linux-gnu/release/umlip-rust" "$A/umlip-interactive"; uv manylinux2014_x86_64 uv "$A/uv"
    mkdir -p "$R/DEBIAN" "$R/usr/bin" "$R/usr/share/applications" "$R/usr/share/icons/hicolor/256x256/apps"
    ln -s /opt/umlip-interactive/umlip-interactive "$R/usr/bin/umlip-interactive"
    cp packaging/icon.png "$R/usr/share/icons/hicolor/256x256/apps/umlip-interactive.png"
    printf '%s\n' '[Desktop Entry]' Type=Application Name=uMLIP-Interactive 'Comment=Calculations with universal machine-learning interatomic potentials' Exec=umlip-interactive Icon=umlip-interactive Terminal=false 'Categories=Science;Chemistry;Physics;' > "$R/usr/share/applications/umlip-interactive.desktop"
    printf '%s\n' 'Package: umlip-interactive' "Version: $V" 'Architecture: amd64' 'Maintainer: uMLIP-Interactive <noreply@example.org>' "Installed-Size: $(du -sk "$R" | cut -f1)" 'Depends: libc6 (>= 2.28), xdg-utils' 'Section: science' 'Priority: optional' 'Description: Calculations with universal machine-learning interatomic potentials' ' The environments of the models are selected and downloaded on the first start.' > "$R/DEBIAN/control"
    chmod -R u=rwX,go=rX "$R"; dpkg-deb --root-owner-group -Zxz --build "$R" "out/umlip-interactive_${V}_amd64.deb"
  else
    cargo zigbuild --release -p umlip-rust --target x86_64-pc-windows-gnu
    A="$W/win"; stage "$A" windows; cp packaging/icon.ico "$A/"
    cp "$T/x86_64-pc-windows-gnu/release/umlip-rust.exe" "$A/umlip-interactive.exe"; uv win_amd64 uv.exe "$A/uv.exe"
    makensis -V2 "-DSTAGE=$A" "-DVERSION=$V" "-DOUT=$PWD/out/uMLIP-Interactive-$V-Setup.exe" packaging/windows.nsi
  fi
done
ls -l out
