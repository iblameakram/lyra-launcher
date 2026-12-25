mod core;
mod icons;
mod roblox;
mod splash;
mod ui;

use crate::core::{Paths, RealRunner};
use std::env;
use std::fs;
use std::path::PathBuf;

fn print_help() {
    println!(
        "Lyra Launcher — cosmic launcher, friends & skin viewer, and Vulkan/CachyOS optimizer for Sober\n\
         \n\
         Usage:\n\
           lyra-launcher                          Launch the animated GTK4/Libadwaita UI\n\
           lyra-launcher diagnose [--json]        Inspect Sober, GPUs, displays, drivers, and logs\n\
           lyra-launcher presets                  List hardware-aware fix presets\n\
           lyra-launcher apply <id> [--dry-run]   Apply a preset (creates backups)\n\
           lyra-launcher auto-tune [--dry-run]    Auto-tune Sober for this PC (GPU/Hz/cursor/layers)\n\
           lyra-launcher fps-cap <N>              Set GlobalBasicSettings FramerateCap (-1,60,120,144,165,200,240)\n\
           lyra-launcher reduced-motion <on|off>  Toggle Roblox UI ReducedMotion (reduces LuaApp lag)\n\
           lyra-launcher config set <key> <val>   Update a documented Sober config.json key\n\
           lyra-launcher friends <username>       Fetch Roblox skin & friends JSON\n\
           lyra-launcher clear-shaders            Remove only Sober shader caches\n\
           lyra-launcher clear-ui-cache           Clear rbx-storage & flag cache (keeps cookies/shaders)\n\
           lyra-launcher undo-overrides           Restore latest Flatpak override backup\n\
           lyra-launcher clear-envs               Unset Lyra-managed env overrides\n\
           lyra-launcher reset-overrides          Reset all Flatpak overrides (backs up first)\n\
           lyra-launcher stop                     Stop a running Sober instance\n\
           lyra-launcher open-logs                Open Sober logs directory\n\
           lyra-launcher report [--output path]   Write redacted Markdown diagnostics report\n\
           lyra-launcher launch [--uri U] [--preset ID]\n\
           lyra-launcher install-desktop          Install Lyra icon & .desktop entry"
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let paths = Paths::system();

    if args.is_empty() {
        if env::var_os("DISPLAY").is_none() && env::var_os("WAYLAND_DISPLAY").is_none() {
            let d = core::diagnose(&paths, &RealRunner);
            print!("{}", core::build_diagnostics_report(&d));
            return;
        }
        std::process::exit(ui::run());
    }

    let exit_code = run_cli(&args, &paths);
    std::process::exit(exit_code);
}

fn run_cli(args: &[String], paths: &Paths) -> i32 {
    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print_help();
            0
        }
        "diagnose" => {
            let d = core::diagnose(paths, &RealRunner);
            if args.iter().any(|a| a == "--json") {
                println!("{}", serde_json::to_string_pretty(&d).unwrap());
            } else {
                print!("{}", core::build_diagnostics_report(&d));
            }
            0
        }
        "presets" => {
            let d = core::diagnose(paths, &RealRunner);
            for p in core::get_presets(&d) {
                let status = if p.available {
                    "ready".to_string()
                } else {
                    format!("unavailable: {}", p.unavailable_reason)
                };
                println!("{:<22} [{}] {} ({status})", p.id, p.category, p.title);
                println!("  {}", p.summary);
            }
            0
        }
        "apply" => {
            let Some(pid) = args.get(1) else {
                eprintln!("Usage: lyra-launcher apply <preset-id> [--dry-run]");
                return 2;
            };
            let dry_run = args.iter().any(|a| a == "--dry-run");
            let d = core::diagnose(paths, &RealRunner);
            match core::apply_preset(pid, &d, paths, &RealRunner, dry_run) {
                Ok(res) => {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap());
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "auto-tune" => {
            let dry_run = args.iter().any(|a| a == "--dry-run");
            let d = core::diagnose(paths, &RealRunner);
            match core::apply_auto_tune(&d, paths, &RealRunner, dry_run) {
                Ok((plan, results)) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "dry_run": dry_run,
                            "plan": plan,
                            "results": results,
                        }))
                        .unwrap()
                    );
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "fps-cap" => {
            let Some(raw) = args.get(1) else {
                eprintln!("Usage: lyra-launcher fps-cap <-1|60|120|144|165|200|240>");
                return 2;
            };
            let Ok(cap) = raw.parse::<i64>() else {
                eprintln!("Invalid FPS cap: {raw}");
                return 2;
            };
            if !(-1..=1000).contains(&cap) || cap == 0 {
                eprintln!("FPS cap must be -1 (default) or 1..=1000.");
                return 2;
            }
            match core::patch_roblox_xml_int(&paths.basic_settings, "FramerateCap", cap, paths, &RealRunner) {
                Ok(bkp) => {
                    println!("Set FramerateCap={cap} (backup: {})", bkp.display());
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "stop" => match core::stop_sober(&RealRunner) {
            Ok(()) => {
                println!("Stopped Sober.");
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        "open-logs" => match core::open_path_in_desktop(&paths.logs_dir) {
            Ok(()) => {
                println!("Opened {}", paths.logs_dir.display());
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        "config" if args.get(1).map(String::as_str) == Some("set") => {
            let (Some(k), Some(v)) = (args.get(2), args.get(3)) else {
                eprintln!("Usage: lyra-launcher config set <key> <value>");
                return 2;
            };
            match core::parse_config_cli_value(k, v).and_then(|val| {
                let mut m = serde_json::Map::new();
                m.insert(k.clone(), val.clone());
                core::patch_sober_config(&m, paths).map(|(_, bkp)| (val, bkp))
            }) {
                Ok((val, bkp)) => {
                    println!(
                        "Updated {k}={val} (backup: {})",
                        bkp.map(|p| p.display().to_string()).unwrap_or_else(|| "none".into())
                    );
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "friends" => {
            let Some(user) = args.get(1) else {
                eprintln!("Usage: lyra-launcher friends <username>");
                return 2;
            };
            match roblox::load_profile_bundle(user, &paths.avatar_cache_dir) {
                Ok(bundle) => {
                    println!("{}", serde_json::to_string_pretty(&bundle).unwrap());
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "reduced-motion" => {
            let val = match args.get(1).map(String::as_str) {
                Some("on" | "true" | "1") => true,
                Some("off" | "false" | "0") => false,
                _ => {
                    eprintln!("Usage: lyra-launcher reduced-motion <on|off>");
                    return 2;
                }
            };
            match core::patch_roblox_xml_bool(&paths.basic_settings, "ReducedMotion", val, paths, &RealRunner) {
                Ok(bkp) => {
                    println!("Set ReducedMotion={val} (backup: {})", bkp.display());
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "clear-ui-cache" => match core::clear_ui_asset_cache(paths, &RealRunner) {
            Ok((removed, bytes)) => {
                let mb = bytes as f64 / (1024.0 * 1024.0);
                println!("Cleared {removed} UI/asset cache entry(s) ({mb:.1} MB freed); cookies and Vulkan shader cache preserved.");
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        "clear-shaders" => {
            let removed = core::clear_shader_caches(paths);
            println!("Removed {} shader cache file(s):", removed.len());
            for p in removed {
                println!("  {}", p.display());
            }
            0
        }
        "undo-overrides" => match core::restore_last_override_backup(paths) {
            Ok(p) => {
                println!("Restored override backup: {}", p.display());
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        "clear-envs" => match core::clear_lyra_env_overrides(paths, &RealRunner) {
            Ok(cmd) => {
                println!("Ran: {}", cmd.join(" "));
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        "reset-overrides" => match core::reset_all_overrides(paths, &RealRunner) {
            Ok(cmd) => {
                println!("Ran: {}", cmd.join(" "));
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        "report" => {
            let d = core::diagnose(paths, &RealRunner);
            let text = core::build_diagnostics_report(&d);
            if let Some(idx) = args.iter().position(|a| a == "--output")
                && let Some(out) = args.get(idx + 1)
            {
                let dest = PathBuf::from(out);
                if let Some(parent) = dest.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(e) = fs::write(&dest, text) {
                    eprintln!("Error writing {}: {e}", dest.display());
                    return 1;
                }
                println!("Wrote report to {}", dest.display());
            } else {
                print!("{text}");
            }
            0
        }
        "launch" => {
            let uri = args
                .iter()
                .position(|a| a == "--uri")
                .and_then(|i| args.get(i + 1))
                .map(String::as_str);
            let preset = args
                .iter()
                .position(|a| a == "--preset")
                .and_then(|i| args.get(i + 1))
                .map(String::as_str);
            let d = core::diagnose(paths, &RealRunner);
            match core::launch_sober(uri, preset, &d, paths, &RealRunner) {
                Ok(res) => {
                    if !res.stdout_tail.is_empty() {
                        print!("{}", res.stdout_tail);
                    }
                    if !res.stderr_tail.is_empty() {
                        eprint!("{}", res.stderr_tail);
                    }
                    res.returncode
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "install-desktop" => {
            let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("lyra-launcher"));
            match core::install_desktop_branding(paths, &exe) {
                Ok(p) => {
                    println!("Installed {}", p.display());
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        other => {
            eprintln!("Unknown command: {other}");
            print_help();
            2
        }
    }
}
