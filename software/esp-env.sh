# shellcheck shell=bash
# Sourced by the firmware tasks of mise.toml: Espressif's toolchain, and the build variables of .env at the repo root
# (OMNIMOTION_WIFI_SSID, OMNIMOTION_WIFI_PASSWORD, OMNIMOTION_OTA_TOKEN).
if [[ ! -f "$HOME/export-esp.sh" ]]; then
  echo "Missing ~/export-esp.sh. Install the Espressif toolchain once: mise run setup" >&2
  exit 1
fi
source "$HOME/export-esp.sh"
export RUSTUP_TOOLCHAIN=esp
if [[ -f ../../.env ]]; then
  set -a
  source ../../.env
  set +a
fi
