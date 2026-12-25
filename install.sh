#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"

missing=()
for bin in cargo pkg-config curl flatpak; do
  command -v "$bin" >/dev/null 2>&1 || missing+=("$bin")
done
for pc in gtk4 libadwaita-1; do
  { command -v pkg-config >/dev/null 2>&1 && pkg-config --exists "$pc"; } || missing+=("$pc")
done

if ((${#missing[@]} > 0)); then
  os_id=""
  os_like=""
  if [[ -r /etc/os-release ]]; then
    while IFS='=' read -r k v; do
      v="${v%\"}"; v="${v#\"}"
      case "$k" in
        ID) os_id="${v,,}" ;;
        ID_LIKE) os_like="${v,,}" ;;
      esac
    done </etc/os-release
  fi

  printf 'Missing prerequisite(s): %s\n\n' "${missing[*]}" >&2
  printf 'Install them manually, then re-run ./install.sh:\n' >&2
  if [[ "$os_id" == "steamos" ]]; then
    printf '  SteamOS: keep the root filesystem read-only; build inside a distrobox (or Nix/container) with rust, pkgconf, gtk4, libadwaita, curl.\n' >&2
    printf '           flatpak is preinstalled for Sober.\n' >&2
  elif [[ "$os_id" == "nixos" ]]; then
    printf '  NixOS:   nix-shell -p rustc cargo pkg-config gtk4 libadwaita curl flatpak --run ./install.sh\n' >&2
  elif [[ "$os_id" == "bazzite" ]]; then
    printf '  Bazzite: build inside a distrobox (recommended), or:\n' >&2
    printf '           rpm-ostree install rust cargo pkgconf-pkg-config gtk4-devel libadwaita-devel curl\n' >&2
  elif [[ "$os_id" =~ ^(arch|cachyos|endeavouros)$ || "$os_like" == *arch* ]]; then
    printf '  Arch/CachyOS/EndeavourOS: sudo pacman -S --needed rust pkgconf gtk4 libadwaita curl flatpak\n' >&2
  elif [[ "$os_id" == "fedora" || "$os_like" == *fedora* ]]; then
    printf '  Fedora: sudo dnf install rust cargo pkgconf-pkg-config gtk4-devel libadwaita-devel curl flatpak\n' >&2
  elif [[ "$os_id" =~ ^(ubuntu|debian|pop|linuxmint)$ || "$os_like" == *debian* || "$os_like" == *ubuntu* ]]; then
    printf '  Ubuntu/Debian/Pop!_OS/Mint: sudo apt update && sudo apt install cargo rustc pkg-config libgtk-4-dev libadwaita-1-dev curl flatpak\n' >&2
    printf '  (Note: if apt ships Rust older than 1.85 for edition 2024, install current Rust via rustup.)\n' >&2
  else
    printf '  Install via your distro package manager: cargo, pkg-config, gtk4 dev headers, libadwaita-1 dev headers, curl, flatpak.\n' >&2
  fi
  exit 1
fi

cargo build --release
./target/release/lyra-launcher install-desktop

if ! flatpak info org.vinegarhq.Sober >/dev/null 2>&1; then
  printf '\nTip: Sober is not installed yet. Run:\n  flatpak install flathub org.vinegarhq.Sober\n'
fi

printf '\nDone. Launch Lyra from your app menu or run: %s/target/release/lyra-launcher\n' "$PWD"
