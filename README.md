# Lyra Launcher

Native **Rust** cosmic gaming launcher, Roblox skin & friends viewer, and Vulkan/FPS optimizer for **Sober** (`org.vinegarhq.Sober`).

> **Transparency note:** Sober (`org.vinegarhq.Sober`) is closed-source, proprietary software (`https://sober.vinegarhq.org/notice.txt`) that prohibits redistribution, reverse engineering, or stripping notices. Lyra does not modify, bundle, or rebrand Sober's binary; it wraps and configures Sober transparently underneath.

## v0.2 Highlights
- **Display-to-GPU topology matching:** Pairs `xrandr --query` refresh rates with `/sys/class/drm` connector drivers to detect cross-PCIe mismatches (e.g., monitor wired to NVIDIA while `MESA_VK_DEVICE_SELECT` pins AMD) and recommend the matching GPU.
- **One-shot `auto-tune`:** Applies performance settings, matches GPU selection to the primary display, isolates conflicting Vulkan layers, enables X11/XWayland on NVIDIA Wayland sessions, clears corrupt GL shader caches, and snaps `FramerateCap` to the primary monitor's refresh rate.
- **Direct controls:** `fps-cap` edits `<int name="FramerateCap">` in `GlobalBasicSettings_13.xml` (refuses while Sober is running); `stop` runs `flatpak kill`; `open-logs` opens Sober's logs directory.
- **Expanded Vulkan layer isolation:** `isolate-vk-layers` now disables `VK_LAYER_VALVE_steam_overlay_*` alongside MangoHud, Steam Fossilize, and Gamescope WSI implicit layers.
- **Better diagnostics:** Detects `MUTTER_DEBUG_DISABLE_HW_CURSORS=1` software-cursor lag, recognizes upstream Sober teardown buffer-overflow messages after `clean_exit_success` as non-fatal, tracks VRAM cap / swapchain / session duration / SQLite WAL recovery, and classifies Roblox `401`/`403`/`429`/timeout/network errors.
- **Richer Roblox panel:** Retries `Pending` thumbnails once (450 ms delay) and fetches `universeId` game icons for `in_game` friends.
- **Splash polish:** Skip the 60 fps constellation splash via click, `Esc`, `Enter`, or `Space` with clean tick-callback teardown (no lingering redraw ticks).

## Presets
- `safe-opengl` — OpenGL ES fallback for broken Vulkan allocator / OOM crashes (Sober issue `#2077`).
- `opengl-nvidia-dgpu` — OpenGL ES pinned to NVIDIA dGPU (gated on matching Flatpak NVIDIA runtime).
- `vulkan-amd-igpu` — Pins `MESA_VK_DEVICE_SELECT=<vendor:device>!` to AMD RADV on hybrid laptops.
- `vulkan-nvidia-dgpu` — Forces NVIDIA PRIME offload env vars (gated on matching Flatpak NVIDIA runtime).
- `low-fps-performance` — `graphics_optimization_mode=performance`, `enable_hidpi=false`, `enable_gamemode` matched to host `gamemoded`.
- `isolate-vk-layers` — Disables `VK_LAYER_MANGOHUD_*`, `VK_LAYER_VALVE_steam_fossilize_*`, `VK_LAYER_VALVE_steam_overlay_*`, and `VK_LAYER_FROG_gamescope_wsi_*`.
- `x11-fallback` / `wayland-native` — Reversible Flatpak socket switch (`EGL_PLATFORM=x11` set/unset).

## Cross-Distro Install
Run `./install.sh` from this repo. It checks `cargo`, `pkg-config`, `gtk4`, `libadwaita-1`, `curl`, and `flatpak`, prints the exact package command if anything is missing (never runs `sudo`), builds `cargo build --release`, and runs `install-desktop`.

| Distro | Prerequisites command |
| --- | --- |
| Arch / CachyOS / EndeavourOS | `sudo pacman -S --needed rust pkgconf gtk4 libadwaita curl flatpak` |
| Fedora | `sudo dnf install rust cargo pkgconf-pkg-config gtk4-devel libadwaita-devel curl flatpak` |
| Bazzite | Build inside a `distrobox`, or `rpm-ostree install rust cargo pkgconf-pkg-config gtk4-devel libadwaita-devel curl` |
| Ubuntu / Debian / Pop!_OS / Linux Mint | `sudo apt update && sudo apt install cargo rustc pkg-config libgtk-4-dev libadwaita-1-dev curl flatpak` (use `rustup` if apt's Rust is `< 1.85`) |
| NixOS | `nix-shell -p rustc cargo pkg-config gtk4 libadwaita curl flatpak --run ./install.sh` |
| SteamOS | Keep root read-only; build in a `distrobox`/container (`flatpak` is preinstalled) |

If Sober is not yet installed: `flatpak install flathub org.vinegarhq.Sober`.

## CLI Reference
```bash
cargo test                                         # Run unit tests
./target/release/lyra-launcher                     # Launch GTK4/Libadwaita UI
./target/release/lyra-launcher diagnose [--json]   # Report or structured JSON
./target/release/lyra-launcher presets             # List hardware-aware presets
./target/release/lyra-launcher apply <id> [--dry-run]
./target/release/lyra-launcher auto-tune [--dry-run]
./target/release/lyra-launcher fps-cap <-1|60|120|144|165|200|240>  # Or any 1..=1000
./target/release/lyra-launcher config set <key> <val>
./target/release/lyra-launcher friends <username>  # Roblox skin & friends JSON
./target/release/lyra-launcher clear-shaders       # Removes shadercachevk/gl.bin only
./target/release/lyra-launcher undo-overrides      # Restore latest override backup
./target/release/lyra-launcher clear-envs          # Unset Lyra-managed env overrides
./target/release/lyra-launcher reset-overrides     # Backup then reset all overrides
./target/release/lyra-launcher stop                # Stop running Sober instance
./target/release/lyra-launcher open-logs           # Open Sober logs directory
./target/release/lyra-launcher report [--output path]
./target/release/lyra-launcher launch [--uri U] [--preset ID]
./target/release/lyra-launcher install-desktop     # Install icon & .desktop entry
```

## Security Notes
- **`LYRA_ROBLOSECURITY` in-memory only:** Friends (`403`) and live presence (`401`) require authentication. Exporting `LYRA_ROBLOSECURITY` enables them in memory only — Lyra never writes tokens to disk, never reads Sober's `cookies` file, rejects control/quote/backslash characters, and passes the cookie to `curl` via stdin (`-K -`) so it never appears in `argv`/`ps`.
- **No `--location` redirects on downloads:** Thumbnail downloads omit `--location`, enforce HTTPS-only `rbxcdn.com` / `*.rbxcdn.com` hosts (rejecting userinfo, ports, and malformed authorities), verify the PNG magic header, and cap files at 4 MB.
- **`0o600` atomic writes:** Config, XML, prefs, and override writes go to a same-directory temp file, call `sync_all`, preserve existing file permissions (or default to `0o600` for new files), and atomically rename. (`install-desktop` intentionally sets icon `0o644` and `.desktop` `0o755`.)
- **`.absent` override undo:** If no Flatpak override file existed before a change, Lyra records a `*_flatpak.override.absent` marker so `undo-overrides` deletes the newly created override file instead of leaving stale rules behind.
- **No silent privilege escalation:** `install.sh` never invokes `sudo`.
