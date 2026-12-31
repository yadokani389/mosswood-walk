#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
app="$(nix build --cores 5 --no-link --print-out-paths)/bin/mosswood-walk"
out=${MOSS_SMOKE_OUTPUT:-target/smoke}
mkdir -p "$out"
out=$(realpath "$out")

tmp=$(mktemp -d /tmp/mosswood.XXXXXXXX)
cd "$tmp"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET
export WGPU_BACKEND=vulkan XDG_RUNTIME_DIR="$tmp"
trap 'rm -rf "$tmp"' EXIT
if [[ -z ${MOSS_OFFSCREEN+x} ]]; then
  Xvfb -displayfd 3 -screen 0 1280x720x24 -nolisten tcp 3>display &
  pid=$!
  trap 'kill "$pid" 2>/dev/null || true; rm -rf "$tmp"' EXIT
  for i in {1..100}; do
    [[ -s display ]] && break
    sleep .05
  done
  test -s display
  export DISPLAY=":$(cat display)"
fi
timeout 240 "$app" --smoke 2>&1 | tee "$out/smoke.log"
if grep -Eq 'ERROR |failed to process shader|panicked at' "$out/smoke.log"; then
  exit 1
fi
if [[ -z ${MOSS_VISUAL_ONLY+x} ]]; then
  grep -Eq ' (IntegratedGpu|DiscreteGpu) at 1280x720' "$out/smoke.log"
  grep -q 'Bridge 300 frames:' "$out/smoke.log"
fi
for shot in entrance bridge water pool rock bark creek planks; do
  test -s "$shot.png"
  mv "$shot.png" "$out/"
  sha256sum "$out/$shot.png"
done
