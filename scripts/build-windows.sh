#!/usr/bin/env bash
# Builds dist/waifu-dashboard.exe (UI) and dist/sensor-bridge.exe (sensor helper).
set -euo pipefail
cd "$(dirname "$0")/.."

export DOTNET_ROOT="${DOTNET_ROOT:-$HOME/.dotnet}"
export PATH="$DOTNET_ROOT:$PATH"

mkdir -p dist

dotnet publish helper -c Release -r win-x64 --self-contained true \
  -p:PublishSingleFile=true -p:DebugType=None -p:DebugSymbols=false -o dist

cargo xwin build --release --target x86_64-pc-windows-msvc
cp target/x86_64-pc-windows-msvc/release/waifu-dashboard.exe dist/

# Dicari di sebelah exe saat jalan
mkdir -p dist/assets
cp assets/waifu.vrm dist/assets/
cp setup-voice.ps1 README.md dist/

echo
echo "Selesai:"
ls -lh dist/waifu-dashboard.exe dist/sensor-bridge.exe
