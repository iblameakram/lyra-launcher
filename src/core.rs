use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SOBER_APP_ID: &str = "org.vinegarhq.Sober";
pub const LYRA_ICON_SVG: &str = include_str!("../assets/lyra.svg");

pub const MANAGED_ENV_KEYS: &[&str] = &[
    "__NV_PRIME_RENDER_OFFLOAD",
    "__GLX_VENDOR_LIBRARY_NAME",
    "__VK_LAYER_NV_optimus",
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "MESA_VK_DEVICE_SELECT",
    "MANGOHUD",
    "VK_LOADER_LAYERS_DISABLE",
    "EGL_PLATFORM",
    "SDL_VIDEODRIVER",
    "GDK_BACKEND",
    "SDL_AUDIO_DRIVER",
];

pub const NVIDIA_EGL_VENDOR_FLATPAK: &str =
    "/usr/lib/x86_64-linux-gnu/GL/glvnd/egl_vendor.d/10_nvidia.json";

pub const LAYER_DISABLE_FILTER: &str =
    "VK_LAYER_MANGOHUD_*,VK_LAYER_VALVE_steam_fossilize_*,VK_LAYER_VALVE_steam_overlay_*,VK_LAYER_FROG_gamescope_wsi_*";
pub const SHADER_CACHE_FILES: &[&str] = &["shadercachevk.bin", "shadercachegl.bin"];
pub const OPT_MODES: &[&str] = &["quality", "balanced", "performance"];
pub const TOUCH_MODES: &[&str] = &["off", "on", "fake-off"];
pub const FPS_CAP_CHOICES: &[(i64, &str)] = &[
    (-1, "Default (60 FPS)"),
    (60, "60 FPS"),
    (120, "120 FPS"),
    (144, "144 FPS"),
    (165, "165 FPS"),
    (200, "200 FPS"),
    (240, "240 FPS"),
];

#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub state: PathBuf,
    pub basic_settings: PathBuf,
    pub logs_dir: PathBuf,
    pub crashes_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub override_file: PathBuf,
    pub lyra_data_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub prefs_file: PathBuf,
    pub avatar_cache_dir: PathBuf,
    pub desktop_file: PathBuf,
    pub icon_file: PathBuf,
}

impl Paths {
    pub fn system() -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let sober_app = home.join(".var/app").join(SOBER_APP_ID);
        let lyra_data_dir = home.join(".local/share/lyra-launcher");
        Self {
            config: sober_app.join("config/sober/config.json"),
            state: sober_app.join("data/sober/state"),
            basic_settings: sober_app.join("data/sober/appData/GlobalBasicSettings_13.xml"),
            logs_dir: sober_app.join("data/sober/sober_logs"),
            crashes_dir: sober_app.join("data/sober/crashes"),
            cache_dir: sober_app.join("cache/sober"),
            override_file: home
                .join(".local/share/flatpak/overrides")
                .join(SOBER_APP_ID),
            backup_dir: lyra_data_dir.join("backups"),
            prefs_file: lyra_data_dir.join("prefs.json"),
            avatar_cache_dir: home.join(".cache/lyra-launcher/avatars"),
            desktop_file: home.join(".local/share/applications/lyra-launcher.desktop"),
            icon_file: home.join(".local/share/icons/hicolor/scalable/apps/lyra-launcher.svg"),
            lyra_data_dir,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LyraPrefs {
    pub roblox_username: String,
    #[serde(default)]
    pub skip_intro: bool,
    #[serde(default)]
    pub last_preset: Option<String>,
    #[serde(default)]
    pub last_tab: Option<String>,
    #[serde(default)]
    pub last_display_name: Option<String>,
    #[serde(default)]
    pub last_avatar_path: Option<String>,
}

impl LyraPrefs {
    pub fn load(paths: &Paths) -> Self {
        fs::read_to_string(&paths.prefs_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> Result<(), String> {
        let content = serde_json::to_string_pretty(self).map_err(|e| e.to_string())? + "\n";
        atomic_write(&paths.prefs_file, &content)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CmdResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub trait CmdRunner {
    fn run(&self, cmd: &[String], extra_unset: &[String]) -> CmdResult;
}

pub struct RealRunner;

impl CmdRunner for RealRunner {
    fn run(&self, cmd: &[String], extra_unset: &[String]) -> CmdResult {
        if cmd.is_empty() {
            return CmdResult {
                code: 2,
                stdout: String::new(),
                stderr: "empty command".into(),
            };
        }
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for k in extra_unset {
            c.env_remove(k);
        }
        match c.output() {
            Ok(out) => CmdResult {
                code: out.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => CmdResult {
                code: 127,
                stdout: String::new(),
                stderr: format!("command not found: {}", cmd[0]),
            },
            Err(e) => CmdResult {
                code: 1,
                stdout: String::new(),
                stderr: e.to_string(),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OsInfo {
    pub id: String,
    pub pretty_name: String,
    pub is_cachyos: bool,
    pub is_arch_like: bool,
    pub kernel: String,
    pub session_type: String,
    pub desktop: String,
    pub egl_platform: Option<String>,
    pub mutter_sw_cursor: bool,
    pub kwin_sw_cursor: bool,
    pub pipewire_socket: bool,
    pub nvidia_modeset_present: bool,
    pub ptrace_scope: Option<i64>,
    pub apparmor_restrict_userns: Option<i64>,
    pub has_all_proxy: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolFlags {
    pub gamemoded: bool,
    pub prime_run: bool,
    pub mangohud: bool,
    pub gamescope: bool,
    pub switcherooctl: bool,
    pub vulkaninfo: bool,
    pub curl: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FlatpakOverrides {
    pub sockets: Vec<String>,
    pub filesystems: Vec<String>,
    pub env: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlatpakInfo {
    pub installed: bool,
    pub version: Option<String>,
    pub sober_installed: bool,
    pub sober_version: Option<String>,
    pub nvidia_runtimes: Vec<String>,
    pub mesa_runtime_version: Option<String>,
    pub user_overrides_raw: String,
    pub user_overrides: FlatpakOverrides,
    pub effective_permissions: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VulkanDevice {
    pub index: String,
    pub api_version: String,
    pub driver_version: String,
    pub vendor_id: String,
    pub device_id: String,
    pub device_type: String,
    pub device_name: String,
    pub driver_id: String,
    pub driver_name: String,
    pub driver_info: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GpuInfo {
    pub vulkan_devices: Vec<VulkanDevice>,
    pub vulkan_layers: Vec<String>,
    pub nvidia_host_driver: Option<String>,
    pub host_mesa_version: Option<String>,
    pub has_nvidia: bool,
    pub has_amd: bool,
    pub is_hybrid: bool,
    pub amd_mesa_select: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DisplayOutput {
    pub name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
    pub drm_driver: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LogSummary {
    pub log_count: usize,
    pub last_log: Option<String>,
    pub last_renderer: Option<String>,
    pub last_gpu: Option<String>,
    pub vram_cap_mb: Option<u64>,
    pub last_swapchain_info: Option<String>,
    pub last_session_secs: Option<u64>,
    pub broken_vulkan_allocator_hits: usize,
    pub vk_recreate_warn_hits: usize,
    pub vk_error_hits: usize,
    pub oom_hits: usize,
    pub shader_error_hits: usize,
    pub gl_cache_corrupt_hits: usize,
    pub sqlite_wal_recovery_hits: usize,
    pub teardown_overflow_hits: usize,
    pub unclean_exit_hits: usize,
    pub crash_files_count: usize,
    #[serde(default)]
    pub lua_app_video_fail_hits: usize,
    #[serde(default)]
    pub render_view_recreates: usize,
    pub last_warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub severity: String, // "error" | "warn" | "info" | "ok"
    pub code: String,
    pub title: String,
    pub detail: String,
    pub fix_preset: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostics {
    pub generated_at: String,
    pub sober_running: bool,
    pub os: OsInfo,
    pub tools: ToolFlags,
    pub flatpak: FlatpakInfo,
    pub gpu: GpuInfo,
    pub displays: Vec<DisplayOutput>,
    pub framerate_cap: Option<i64>,
    #[serde(default)]
    pub reduced_motion: Option<bool>,
    #[serde(default)]
    pub rbx_storage_cache_mb: u64,
    pub config: Map<String, Value>,
    pub config_error: Option<String>,
    pub oom_workaround_stage: i64,
    pub logs: LogSummary,
    pub findings: Vec<Finding>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AutoTunePlan {
    pub presets: Vec<String>,
    pub clear_gl_cache: bool,
    pub framerate_cap: Option<i64>,
    #[serde(default)]
    pub framerate_cap_status: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub category: String,
    pub config_patch: Map<String, Value>,
    pub env_set: BTreeMap<String, String>,
    pub env_unset: Vec<String>,
    pub sockets: Vec<String>,
    pub nosockets: Vec<String>,
    pub filesystems: Vec<String>,
    pub devices: Vec<String>,
    pub available: bool,
    pub unavailable_reason: String,
    pub ephemeral_ok: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApplyResult {
    pub preset: String,
    pub dry_run: bool,
    pub config_patch: Map<String, Value>,
    pub override_cmd: Option<Vec<String>>,
    pub config_backup: Option<String>,
    pub override_backup: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LaunchResult {
    pub cmd: Vec<String>,
    pub returncode: i32,
    pub stdout_tail: String,
    pub stderr_tail: String,
    pub new_warnings: Vec<String>,
    pub recommended_preset: Option<String>,
}

pub fn command_exists(binary: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join(binary);
        candidate.is_file()
    })
}

pub fn strip_jsonc_comments(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let n = chars.len();
    let mut in_str = false;
    let mut escape = false;
    while i < n {
        let ch = chars[i];
        let nxt = if i + 1 < n { chars[i + 1] } else { '\0' };
        if in_str {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
        } else if ch == '/' && nxt == '/' {
            i += 2;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && nxt == '*' {
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(n);
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn split_jsonc_header(text: &str) -> String {
    let mut header = String::new();
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") || trimmed.is_empty() {
            header.push_str(line);
        } else {
            break;
        }
    }
    header
}

pub fn load_sober_config(path: &Path) -> Result<(Map<String, Value>, String), String> {
    if !path.exists() {
        return Ok((Map::new(), String::new()));
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
    let header = split_jsonc_header(&raw);
    let cleaned = strip_jsonc_comments(&raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err(format!("Config file is empty: {}", path.display()));
    }
    let val: Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid JSON in {}: {e}", path.display()))?;
    match val {
        Value::Object(map) => Ok((map, header)),
        _ => Err(format!("Config root must be a JSON object: {}", path.display())),
    }
}

pub fn validate_config_key_value(key: &str, value: &Value) -> Result<(), String> {
    match key {
        "allow_gamepad_permission"
        | "close_on_leave"
        | "discord_rpc_enabled"
        | "discord_rpc_show_join_button"
        | "enable_gamemode"
        | "enable_hidpi"
        | "enable_mobile_home_screen"
        | "server_location_indicator_enabled"
        | "use_console_experience"
        | "use_libsecret"
        | "use_opengl" => {
            if value.is_boolean() {
                Ok(())
            } else {
                Err(format!("{key} must be a boolean"))
            }
        }
        "fflags" => {
            if value.is_object() {
                Ok(())
            } else {
                Err("fflags must be a JSON object".into())
            }
        }
        "graphics_optimization_mode" => match value.as_str() {
            Some(s) if OPT_MODES.contains(&s) => Ok(()),
            _ => Err(format!(
                "graphics_optimization_mode must be one of {}",
                OPT_MODES.join(", ")
            )),
        },
        "touch_mode" => match value.as_str() {
            Some(s) if TOUCH_MODES.contains(&s) => Ok(()),
            _ => Err(format!("touch_mode must be one of {}", TOUCH_MODES.join(", "))),
        },
        _ => Err(format!("Unsupported Sober config key: {key}")),
    }
}

pub fn parse_config_cli_value(key: &str, raw: &str) -> Result<Value, String> {
    let val = match key {
        "graphics_optimization_mode" | "touch_mode" => Value::String(raw.trim().to_string()),
        "fflags" => serde_json::from_str(raw).map_err(|e| format!("Invalid JSON object: {e}"))?,
        _ => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Value::Bool(true),
            "false" | "0" | "no" | "off" => Value::Bool(false),
            _ => {
                // Let validator complain if key is unknown
                validate_config_key_value(key, &Value::Null)?;
                return Err(format!("{key} expects true/false, got {raw:?}"));
            }
        },
    };
    validate_config_key_value(key, &val)?;
    Ok(val)
}

fn timestamp_slug() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}_{:09}", dur.as_secs(), dur.subsec_nanos())
}

fn backup_file(path: &Path, backup_dir: &Path, label: &str) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    fs::create_dir_all(backup_dir).map_err(|e| e.to_string())?;
    let dest = backup_dir.join(format!("{}_{label}", timestamp_slug()));
    fs::copy(path, &dest).map_err(|e| e.to_string())?;
    Ok(Some(dest))
}

fn backup_override_state(paths: &Paths) -> Result<Option<PathBuf>, String> {
    fs::create_dir_all(&paths.backup_dir).map_err(|e| e.to_string())?;
    let stamp = timestamp_slug();
    if paths.override_file.exists() {
        let dest = paths.backup_dir.join(format!("{stamp}_flatpak.override"));
        fs::copy(&paths.override_file, &dest).map_err(|e| e.to_string())?;
        Ok(Some(dest))
    } else {
        let marker = paths
            .backup_dir
            .join(format!("{stamp}_flatpak.override.absent"));
        File::create(&marker).map_err(|e| e.to_string())?;
        Ok(Some(marker))
    }
}

pub fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let parent = path.parent().ok_or("target path has no parent")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
    let tmp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("lyra"),
        timestamp_slug()
    ));
    let write_res = (|| -> std::io::Result<()> {
        let mut fh = File::create(&tmp)?;
        fh.write_all(content.as_bytes())?;
        fh.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = existing_perms.unwrap_or_else(|| fs::Permissions::from_mode(0o600));
        if let Err(e) = fs::set_permissions(&tmp, perms) {
            let _ = fs::remove_file(&tmp);
            return Err(e.to_string());
        }
    }
    let _ = existing_perms;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn patch_sober_config(
    updates: &Map<String, Value>,
    paths: &Paths,
) -> Result<(Map<String, Value>, Option<PathBuf>), String> {
    for (k, v) in updates {
        validate_config_key_value(k, v)?;
    }
    let (mut current, header) = load_sober_config(&paths.config)?;
    let backup = backup_file(&paths.config, &paths.backup_dir, "config.json")?;
    for (k, v) in updates {
        current.insert(k.clone(), v.clone());
    }
    // BTreeMap ensures deterministic key ordering
    let ordered: BTreeMap<String, Value> = current.clone().into_iter().collect();
    let body = serde_json::to_string_pretty(&ordered).map_err(|e| e.to_string())? + "\n";
    let final_text = if header.is_empty() {
        body
    } else {
        format!("{header}{body}")
    };
    atomic_write(&paths.config, &final_text)?;
    Ok((current, backup))
}

pub fn parse_flatpak_overrides(text: &str) -> FlatpakOverrides {
    let mut ov = FlatpakOverrides::default();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if section == "Context" {
            if key == "sockets" {
                ov.sockets = val
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            } else if key == "filesystems" {
                ov.filesystems = val
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
        } else if section == "Environment" {
            // Preserve exact env var casing
            ov.env.insert(key.to_string(), val.to_string());
        }
    }
    ov
}

pub fn parse_vulkan_summary(text: &str) -> (Vec<VulkanDevice>, Vec<String>) {
    let mut devices = Vec::new();
    let mut layers = Vec::new();
    let mut cur: Option<VulkanDevice> = None;
    let mut in_layers = false;
    for raw in text.lines() {
        let s = raw.trim();
        if s.starts_with("Instance Layers:") {
            in_layers = true;
            continue;
        }
        if s.starts_with("Devices:") {
            in_layers = false;
            continue;
        }
        if in_layers && s.starts_with("VK_LAYER_") {
            if let Some(name) = s.split_whitespace().next() {
                layers.push(name.to_string());
            }
            continue;
        }
        if s.starts_with("GPU") && s.ends_with(':') && s[3..s.len() - 1].chars().all(|c| c.is_ascii_digit()) {
            if let Some(d) = cur.take() {
                devices.push(d);
            }
            cur = Some(VulkanDevice {
                index: s[..s.len() - 1].to_string(),
                ..Default::default()
            });
            continue;
        }
        if let (Some(d), Some((k, v))) = (cur.as_mut(), s.split_once('=')) {
            let key = k.trim();
            let val = v.trim();
            match key {
                "apiVersion" => d.api_version = val.to_string(),
                "driverVersion" => d.driver_version = val.to_string(),
                "vendorID" => d.vendor_id = val.to_string(),
                "deviceID" => d.device_id = val.to_string(),
                "deviceType" => d.device_type = val.to_string(),
                "deviceName" => d.device_name = val.to_string(),
                "driverID" => d.driver_id = val.to_string(),
                "driverName" => d.driver_name = val.to_string(),
                "driverInfo" => d.driver_info = val.to_string(),
                _ => {}
            }
        }
    }
    if let Some(d) = cur {
        devices.push(d);
    }
    (devices, layers)
}

fn read_os_info(runner: &dyn CmdRunner) -> OsInfo {
    let mut kv = BTreeMap::new();
    if let Ok(text) = fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                kv.insert(k.trim().to_string(), v.trim().trim_matches('"').to_string());
            }
        }
    }
    let id = kv.get("ID").cloned().unwrap_or_else(|| "unknown".into());
    let id_like = kv.get("ID_LIKE").cloned().unwrap_or_default();
    let pretty_name = kv
        .get("PRETTY_NAME")
        .cloned()
        .unwrap_or_else(|| "Linux".into());
    let kernel_res = runner.run(&["uname".into(), "-r".into()], &[]);
    let kernel = if kernel_res.code == 0 {
        kernel_res.stdout.trim().to_string()
    } else {
        "unknown".into()
    };
    let xdg_rt = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let pipewire_socket = xdg_rt
        .as_ref()
        .is_some_and(|d| d.join("pipewire-0").exists());
    let ptrace_scope = fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok());
    let apparmor_restrict_userns =
        fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
            .ok()
            .and_then(|s| s.trim().parse::<i64>().ok());
    let has_all_proxy = env::var("ALL_PROXY")
        .ok()
        .or_else(|| env::var("all_proxy").ok())
        .is_some_and(|v| !v.trim().is_empty());

    OsInfo {
        is_cachyos: id.eq_ignore_ascii_case("cachyos"),
        is_arch_like: format!("{id} {id_like}").to_ascii_lowercase().contains("arch"),
        id,
        pretty_name,
        kernel,
        session_type: env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into()),
        desktop: env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into()),
        egl_platform: env::var("EGL_PLATFORM").ok(),
        mutter_sw_cursor: env::var("MUTTER_DEBUG_DISABLE_HW_CURSORS").ok().as_deref() == Some("1"),
        kwin_sw_cursor: env::var("KWIN_FORCE_SW_CURSOR").ok().as_deref() == Some("1"),
        pipewire_socket,
        nvidia_modeset_present: Path::new("/dev/nvidia-modeset").exists(),
        ptrace_scope,
        apparmor_restrict_userns,
        has_all_proxy,
    }
}

fn extract_nvidia_runtimes(out: &str) -> Vec<String> {
    let prefix = "org.freedesktop.Platform.GL.nvidia-";
    let mut set = Vec::new();
    for line in out.lines() {
        if let Some(pos) = line.find(prefix) {
            let tail = &line[pos + prefix.len()..];
            let ver: String = tail
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            if !ver.is_empty() {
                let dotted = ver.replace('-', ".");
                if !set.contains(&dotted) {
                    set.push(dotted);
                }
            }
        }
    }
    set.sort();
    set
}

fn extract_mesa_runtime(out: &str) -> Option<String> {
    for line in out.lines() {
        if line.contains("org.freedesktop.Platform.GL.default") {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 3 && !cols[2].trim().is_empty() {
                return Some(cols[2].trim().to_string());
            }
        }
    }
    None
}

fn extract_mesa_version(driver_info: &str) -> Option<String> {
    let idx = driver_info.find("Mesa ")?;
    let tail = &driver_info[idx + 5..];
    let ver: String = tail
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if ver.is_empty() { None } else { Some(ver) }
}

fn norm_connector(name: &str) -> String {
    // DRM uses HDMI-A-1 while xrandr uses HDMI-1.
    name.replace("HDMI-A-", "HDMI-").replace("DP-A-", "DP-")
}

pub fn parse_xrandr_outputs(text: &str) -> Vec<DisplayOutput> {
    let mut out: Vec<DisplayOutput> = Vec::new();
    let mut cur: Option<DisplayOutput> = None;
    for line in text.lines() {
        if let Some(idx) = line.find(" connected") {
            if let Some(prev) = cur.take() {
                out.push(prev);
            }
            let name = line[..idx].trim().to_string();
            let primary = line.contains(" primary ");
            cur = Some(DisplayOutput {
                name,
                primary,
                ..Default::default()
            });
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some(prev) = cur.take() {
                out.push(prev);
            }
            continue;
        }
        if let Some(d) = cur.as_mut()
            && line.contains('*')
        {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if let Some(res) = parts.first()
                && let Some((w, h)) = res.split_once('x')
            {
                d.width = w.parse().unwrap_or(0);
                d.height = h.parse().unwrap_or(0);
            }
            for token in parts.iter().skip(1) {
                if token.contains('*') {
                    let clean: String = token
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '.')
                        .collect();
                    if let Ok(hz) = clean.parse::<f64>() {
                        d.refresh_hz = hz;
                    }
                    break;
                }
            }
        }
    }
    if let Some(prev) = cur {
        out.push(prev);
    }
    out
}

fn drm_connector_drivers() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(rd) = fs::read_dir("/sys/class/drm") else {
        return map;
    };
    for entry in rd.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((card, conn)) = name.split_once('-') else {
            continue;
        };
        let status_path = entry.path().join("status");
        if fs::read_to_string(status_path)
            .ok()
            .is_none_or(|s| s.trim() != "connected")
        {
            continue;
        }
        let drv_link = Path::new("/sys/class/drm")
            .join(card)
            .join("device/driver");
        if let Ok(target) = fs::read_link(drv_link)
            && let Some(drv) = target.file_name().and_then(|n| n.to_str())
        {
            map.insert(norm_connector(conn), drv.to_string());
        }
    }
    map
}

pub fn detect_display_topology(runner: &dyn CmdRunner) -> Vec<DisplayOutput> {
    let drv_map = drm_connector_drivers();
    let res = runner.run(&["xrandr".into(), "--query".into()], &[]);
    if res.code == 0 {
        let mut outs = parse_xrandr_outputs(&res.stdout);
        for d in &mut outs {
            d.drm_driver = drv_map.get(&norm_connector(&d.name)).cloned();
        }
        if !outs.is_empty() {
            return outs;
        }
    }
    drv_map
        .into_iter()
        .map(|(name, drv)| DisplayOutput {
            name,
            drm_driver: Some(drv),
            ..Default::default()
        })
        .collect()
}

pub fn is_sober_running(runner: &dyn CmdRunner) -> bool {
    let res = runner.run(
        &[
            "flatpak".into(),
            "ps".into(),
            "--columns=application".into(),
        ],
        &[],
    );
    res.code == 0 && res.stdout.lines().any(|l| l.trim() == SOBER_APP_ID)
}

fn read_roblox_xml_tag(path: &Path, tag: &str, name: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let open = format!("<{tag} name=\"{name}\">");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim().to_string())
}

pub fn read_roblox_xml_int(path: &Path, name: &str) -> Option<i64> {
    read_roblox_xml_tag(path, "int", name)?.parse::<i64>().ok()
}

pub fn read_roblox_xml_bool(path: &Path, name: &str) -> Option<bool> {
    match read_roblox_xml_tag(path, "bool", name)?.as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn patch_roblox_xml_tag(
    path: &Path,
    tag: &str,
    name: &str,
    value: &str,
    paths: &Paths,
    runner: &dyn CmdRunner,
) -> Result<PathBuf, String> {
    if is_sober_running(runner) {
        return Err("Close Sober before changing GlobalBasicSettings_13.xml (Roblox overwrites it on exit).".into());
    }
    if !path.exists() {
        return Err("GlobalBasicSettings_13.xml does not exist yet. Launch Sober once first.".into());
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let open = format!("<{tag} name=\"{name}\">");
    let close = format!("</{tag}>");
    let start = text
        .find(&open)
        .ok_or_else(|| format!("Tag <{tag} name=\"{name}\"> not found in {}", path.display()))?
        + open.len();
    let end = text[start..]
        .find(&close)
        .ok_or_else(|| format!("Malformed XML closing tag for {name}"))?
        + start;
    let bkp = backup_file(path, &paths.backup_dir, "GlobalBasicSettings_13.xml")?;
    let updated = format!("{}{value}{}", &text[..start], &text[end..]);
    atomic_write(path, &updated)?;
    Ok(bkp.unwrap_or_else(|| path.to_path_buf()))
}

pub fn patch_roblox_xml_int(
    path: &Path,
    name: &str,
    value: i64,
    paths: &Paths,
    runner: &dyn CmdRunner,
) -> Result<PathBuf, String> {
    patch_roblox_xml_tag(path, "int", name, &value.to_string(), paths, runner)
}

pub fn patch_roblox_xml_bool(
    path: &Path,
    name: &str,
    value: bool,
    paths: &Paths,
    runner: &dyn CmdRunner,
) -> Result<PathBuf, String> {
    patch_roblox_xml_tag(path, "bool", name, if value { "true" } else { "false" }, paths, runner)
}

struct SingleLogStats {
    renderer: Option<String>,
    gpu: Option<String>,
    vram_cap_mb: Option<u64>,
    swapchain_info: Option<String>,
    session_secs: Option<u64>,
    alloc_hits: usize,
    vk_recreate_hits: usize,
    vk_err: usize,
    oom_hits: usize,
    shader_err: usize,
    gl_cache: usize,
    sqlite_wal: usize,
    teardown_overflow: usize,
    lua_app_video_fails: usize,
    render_view_recreates: usize,
    created_window: bool,
    clean_exit: bool,
    warnings: Vec<String>,
}

fn scan_single_log(text: &str) -> SingleLogStats {
    let mut st = SingleLogStats {
        renderer: None,
        gpu: None,
        vram_cap_mb: None,
        swapchain_info: None,
        session_secs: None,
        alloc_hits: 0,
        vk_recreate_hits: 0,
        vk_err: 0,
        oom_hits: 0,
        shader_err: 0,
        gl_cache: 0,
        sqlite_wal: 0,
        teardown_overflow: 0,
        lua_app_video_fails: 0,
        render_view_recreates: 0,
        created_window: false,
        clean_exit: false,
        warnings: Vec::new(),
    };

    for line in text.lines() {
        if line.contains("create_vulkan=true") {
            st.created_window = true;
            st.renderer = Some("vulkan".to_string());
        } else if line.contains("create_opengl=true") {
            st.created_window = true;
            st.renderer = Some("opengl".to_string());
        }
        if let Some((_, rhs)) = line.split_once("Vulkan Device:") {
            if !rhs.contains("Vendor") && !rhs.contains("Driver") && !rhs.contains("API") {
                st.gpu = Some(rhs.trim().to_string());
            }
        } else if let Some((_, rhs)) = line.split_once("GL Renderer:") {
            st.gpu = Some(rhs.trim().to_string());
        }
        if let Some((_, rhs)) = line.split_once("setting caps.videoMemory = ") {
            let digits: String = rhs.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(bytes) = digits.parse::<u64>() {
                st.vram_cap_mb = Some(bytes / (1024 * 1024));
            }
        }
        if let Some((_, rhs)) = line.split_once("Vulkan: swapchain ") {
            st.swapchain_info = Some(rhs.trim().to_string());
        }
        if let Some((_, rhs)) = line.split_once("will_do_clean_exit delta=") {
            let num: String = rhs
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(ms) = num.parse::<f64>() {
                st.session_secs = Some((ms / 1000.0).round() as u64);
            }
        }
        if line.contains("broken Vulkan memory allocator") {
            st.alloc_hits += 1;
            st.warnings.push("Broken Vulkan memory allocator reported by Sober".to_string());
        }
        if line.contains("Destroying and recreating Vulkan instances") {
            st.vk_recreate_hits += 1;
            st.warnings.push("Third-party Vulkan layer recreation warning".to_string());
        }
        if line.contains("VK_ERROR_") || line.contains("DEVICE_LOST") || line.contains("device_lost") {
            st.vk_err += 1;
            st.warnings.push(line.trim().chars().take(160).collect());
        }
        let lower = line.to_ascii_lowercase();
        if (lower.contains("out of memory") || line.contains("OutOfMemory"))
            && !line.contains("mi_option_retry_on_oom")
            && !line.contains("broken Vulkan memory allocator")
        {
            st.oom_hits += 1;
            st.warnings.push("Out-of-memory error detected in Sober log".to_string());
        }
        if line.contains("failed to create shader") {
            st.shader_err += 1;
        }
        if line.contains("GL shader program cache file missing or truncated") {
            st.gl_cache += 1;
        }
        if line.contains("sqlite3_error_log: 283") {
            st.sqlite_wal += 1;
        }
        if line.contains("buffer overflow detected") {
            st.teardown_overflow += 1;
        }
        if line.contains("Asset (Video)")
            && line.contains("LuaAppScreenGui")
            && line.contains("load failed")
        {
            st.lua_app_video_fails += 1;
        }
        if line.contains("RenderView destroyed[") {
            st.render_view_recreates += 1;
        }
        if line.contains("clean_exit_success") {
            st.clean_exit = true;
        }
    }
    st
}

pub fn scan_sober_logs(logs_dir: &Path, crashes_dir: &Path) -> LogSummary {
    let mut s = LogSummary::default();
    if let Ok(rd) = fs::read_dir(crashes_dir) {
        s.crash_files_count = rd.filter_map(Result::ok).filter(|e| e.path().is_file()).count();
    }
    let Ok(rd) = fs::read_dir(logs_dir) else {
        return s;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|x| x.to_str()) == Some("log")
                && p.file_name().and_then(|n| n.to_str()) != Some("latest.log")
        })
        .collect();
    files.sort();
    s.log_count = files.len();
    if files.is_empty() {
        return s;
    }
    let start = files.len().saturating_sub(10);
    let recent = &files[start..];
    s.last_log = recent
        .last()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());

    let mut seen = HashSet::new();
    for path in recent {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let st = scan_single_log(&text);
        s.broken_vulkan_allocator_hits += st.alloc_hits;
        s.vk_recreate_warn_hits += st.vk_recreate_hits;
        s.vk_error_hits += st.vk_err;
        s.oom_hits += st.oom_hits;
        s.shader_error_hits += st.shader_err;
        s.gl_cache_corrupt_hits += st.gl_cache;
        s.sqlite_wal_recovery_hits += st.sqlite_wal;
        s.teardown_overflow_hits += st.teardown_overflow;
        s.lua_app_video_fail_hits += st.lua_app_video_fails;
        s.render_view_recreates += st.render_view_recreates;
        if st.created_window && !st.clean_exit {
            s.unclean_exit_hits += 1;
        }
        if st.renderer.is_some() {
            s.last_renderer = st.renderer;
        }
        if st.gpu.is_some() {
            s.last_gpu = st.gpu;
        }
        if st.vram_cap_mb.is_some() {
            s.vram_cap_mb = st.vram_cap_mb;
        }
        if st.swapchain_info.is_some() {
            s.last_swapchain_info = st.swapchain_info;
        }
        if st.session_secs.is_some() {
            s.last_session_secs = st.session_secs;
        }
        for w in st.warnings {
            if seen.insert(w.clone()) && s.last_warnings.len() < 6 {
                s.last_warnings.push(w);
            }
        }
    }
    s
}

fn severity_rank(sev: &str) -> u8 {
    match sev {
        "error" => 0,
        "warn" => 1,
        "info" => 2,
        _ => 3,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_findings(
    os: &OsInfo,
    tools: &ToolFlags,
    fp: &FlatpakInfo,
    gpu: &GpuInfo,
    displays: &[DisplayOutput],
    framerate_cap: Option<i64>,
    reduced_motion: Option<bool>,
    rbx_storage_cache_mb: u64,
    cfg: &Map<String, Value>,
    config_error: &Option<String>,
    oom_stage: i64,
    logs: &LogSummary,
) -> Vec<Finding> {
    let mut f = Vec::new();
    let mut add = |severity: &str, code: &str, title: &str, detail: String, fix: Option<&str>| {
        f.push(Finding {
            severity: severity.to_string(),
            code: code.to_string(),
            title: title.to_string(),
            detail,
            fix_preset: fix.map(ToOwned::to_owned),
        });
    };

    if !fp.installed {
        add("error", "flatpak_missing", "Flatpak is missing", "Install flatpak to run Sober.".into(), None);
    } else if !fp.sober_installed {
        add(
            "error",
            "sober_missing",
            "Sober is not installed",
            format!("Run: flatpak install flathub {SOBER_APP_ID}"),
            None,
        );
    }
    if let Some(err) = config_error {
        add("error", "config_corrupt", "Sober config.json could not be parsed", err.clone(), None);
    }
    if gpu.has_nvidia && fp.installed {
        match &gpu.nvidia_host_driver {
            None => add(
                "warn",
                "nvidia_smi_missing",
                "NVIDIA host driver version unavailable",
                "nvidia-smi did not return a driver version; verify NVIDIA kernel modules.".into(),
                None,
            ),
            Some(host) if fp.nvidia_runtimes.is_empty() => add(
                "error",
                "nvidia_runtime_missing",
                "Missing Flatpak NVIDIA GL runtime",
                format!("Host driver is {host}, no Flatpak NVIDIA runtime installed. Run: flatpak update"),
                None,
            ),
            Some(host) if !fp.nvidia_runtimes.contains(host) => add(
                "error",
                "nvidia_runtime_mismatch",
                "NVIDIA Flatpak runtime mismatch",
                format!(
                    "Host is {host}, Flatpak has {}. On {}, run: flatpak update",
                    fp.nvidia_runtimes.join(", "),
                    os.pretty_name
                ),
                None,
            ),
            Some(host) => add(
                "ok",
                "nvidia_runtime_ok",
                "NVIDIA driver and Flatpak runtime match",
                format!("Both host and Flatpak use NVIDIA {host}."),
                None,
            ),
        }
    }
    if os.mutter_sw_cursor {
        add(
            "warn",
            "mutter_sw_cursor",
            "Software cursor forced (MUTTER_DEBUG_DISABLE_HW_CURSORS=1)",
            "GNOME Mutter is drawing the cursor in software, which causes severe cursor lag during 3D games. Disable it in ~/.config/environment.d/ and log out/in.".into(),
            None,
        );
    }
    if os.kwin_sw_cursor {
        add(
            "warn",
            "kwin_sw_cursor",
            "KDE software cursor forced (KWIN_FORCE_SW_CURSOR=1)",
            "KWin is drawing the cursor in software; remove it if cursor lags during Sober.".into(),
            None,
        );
    }
    if gpu.has_nvidia && !os.nvidia_modeset_present {
        add(
            "warn",
            "nvidia_modeset_missing",
            "/dev/nvidia-modeset is missing (Sober #1332)",
            "Run `nvidia-modprobe -m` (or add a udev rule) so Vulkan/Wayland can initialize NVIDIA properly.".into(),
            None,
        );
    }
    if os.ptrace_scope.is_some_and(|v| v > 1) {
        add(
            "warn",
            "ptrace_scope_restricted",
            "Restricted ptrace_scope detected",
            format!(
                "/proc/sys/kernel/yama/ptrace_scope={} — Sober's security initialization expects 1 if launch fails.",
                os.ptrace_scope.unwrap_or(0)
            ),
            None,
        );
    }
    if os.apparmor_restrict_userns == Some(1) {
        add(
            "warn",
            "apparmor_userns",
            "Ubuntu AppArmor restricts unprivileged user namespaces",
            "If Flatpak/bwrap crashes launching Sober, install apparmor-profiles for bwrap (see Ubuntu 24.04+ docs).".into(),
            None,
        );
    }
    if os.has_all_proxy {
        add(
            "info",
            "proxy_env_set",
            "ALL_PROXY / all_proxy is set",
            "If Sober fails to download Roblox packages (Sober #2485), try unsetting ALL_PROXY before launching.".into(),
            None,
        );
    }
    if os.pipewire_socket && !fp.user_overrides.env.contains_key("SDL_AUDIO_DRIVER") {
        add(
            "info",
            "pipewire_available",
            "PipeWire detected — direct PipeWire audio preset available",
            "If voice chat mic is choppy or shows ALSA plug-in [sober], apply pipewire-audio.".into(),
            Some("pipewire-audio"),
        );
    }
    if gpu.is_hybrid && gpu.has_nvidia {
        let on_amd_igpu = logs
            .last_gpu
            .as_deref()
            .is_some_and(|g| g.contains("AMD") || g.contains("Radeon"));
        if logs.last_renderer.as_deref() == Some("opengl") && on_amd_igpu {
            add(
                "warn",
                "igpu_opengl_fallback",
                "Sober fell back to OpenGL ES on your AMD iGPU",
                "Latest run used the Radeon iGPU + OpenGL ES while your NVIDIA dGPU sat idle, causing heavy lag. Switch to Vulkan on NVIDIA dGPU (with Performance mode) or OpenGL ES on NVIDIA.".into(),
                Some("vulkan-nvidia-dgpu"),
            );
        }
    }
    if logs.broken_vulkan_allocator_hits > 0 {
        if gpu.is_hybrid && gpu.has_amd {
            add(
                "warn",
                "broken_vk_allocator",
                "Broken Vulkan memory allocator detected (Sober #2077)",
                format!(
                    "Seen {}x in recent Sober logs (known NVIDIA/Vulkan VRAM deallocation issue; no confirmed NVIDIA env-var fix). A/B test Vulkan on AMD RADV or stay on OpenGL ES.",
                    logs.broken_vulkan_allocator_hits
                ),
                Some("vulkan-amd-igpu"),
            );
        } else {
            add(
                "warn",
                "broken_vk_allocator",
                "Broken Vulkan memory allocator detected (Sober #2077)",
                format!(
                    "Seen {}x in recent Sober logs (known NVIDIA/Vulkan VRAM deallocation issue). Switching to OpenGL ES or lowering graphics quality is Sober's documented workaround.",
                    logs.broken_vulkan_allocator_hits
                ),
                Some("safe-opengl"),
            );
        }
    }
    if logs.vk_error_hits > 0 || logs.oom_hits > 0 {
        add(
            "warn",
            "vulkan_or_oom_errors",
            "Vulkan / OOM errors in Sober logs",
            format!("VK errors: {}, OOM mentions: {}.", logs.vk_error_hits, logs.oom_hits),
            Some("safe-opengl"),
        );
    }
    if logs.shader_error_hits > 0 || logs.gl_cache_corrupt_hits > 0 {
        add(
            "warn",
            "gl_shader_errors",
            "OpenGL shader errors or truncated cache",
            format!(
                "{} shader compile errors and {} truncated GL cache warning(s). Clear shader caches or test Vulkan on AMD RADV.",
                logs.shader_error_hits, logs.gl_cache_corrupt_hits
            ),
            if gpu.is_hybrid && gpu.has_amd {
                Some("vulkan-amd-igpu")
            } else {
                None
            },
        );
    }
    if cfg.get("enable_gamemode").and_then(Value::as_bool) == Some(true) && !tools.gamemoded {
        add(
            "warn",
            "gamemode_missing",
            "GameMode enabled but gamemoded is missing",
            "config.json has enable_gamemode=true, but gamemoded is not installed.".into(),
            Some("low-fps-performance"),
        );
    }
    if oom_stage > 0 {
        add(
            "warn",
            "sober_oom_stage",
            "Sober OOM workaround active",
            format!("graphics_oom_workaround_stage={oom_stage}"),
            Some("safe-opengl"),
        );
    }
    let primary_disp = displays.iter().find(|d| d.primary).or_else(|| displays.first());
    if let Some(disp) = primary_disp
        && disp.drm_driver.as_deref() == Some("nvidia")
    {
        let pinned_amd = fp
            .user_overrides
            .env
            .get("MESA_VK_DEVICE_SELECT")
            .is_some_and(|v| v.to_ascii_lowercase().starts_with("1002:"));
        if pinned_amd {
            add(
                "warn",
                "display_gpu_mismatch",
                "Sober GPU mismatches primary monitor GPU",
                format!(
                    "Primary {} ({:.0} Hz) is wired to NVIDIA, but MESA_VK_DEVICE_SELECT pins AMD — causing cross-PCIe frame copies and lag.",
                    disp.name, disp.refresh_hz
                ),
                Some("vulkan-nvidia-dgpu"),
            );
        }
    }
    if let Some(vram) = logs.vram_cap_mb
        && vram <= 128
    {
        add(
            "warn",
            "vram_low_cap",
            "Low reported VRAM cap (Sober #2077)",
            format!("Last run reported caps.videoMemory = {vram} MB, which can cause texture pop-in or OOM crashes."),
            Some("low-fps-performance"),
        );
    }
    if logs.vk_recreate_warn_hits > 0
        && !fp
            .user_overrides
            .env
            .get("VK_LOADER_LAYERS_DISABLE")
            .is_some_and(|v| v.contains("steam_overlay"))
    {
        add(
            "info",
            "vk_recreate_warn",
            "Third-party Vulkan layer recreation warning",
            "Sober logged unsafe Vulkan instance recreation with active overlay layers. Disable Steam/MangoHud/Gamescope layers.".into(),
            Some("isolate-vk-layers"),
        );
    }
    if logs.lua_app_video_fail_hits >= 5 || rbx_storage_cache_mb >= 1024 {
        let mut reasons = Vec::new();
        if logs.lua_app_video_fail_hits >= 5 {
            reasons.push(format!("{} failed LuaApp video previews", logs.lua_app_video_fail_hits));
        }
        if rbx_storage_cache_mb >= 1024 {
            reasons.push(format!("{rbx_storage_cache_mb} MB rbx-storage cache"));
        }
        let motion_hint = if reduced_motion == Some(false) {
            " Enable Reduced Motion and clear UI cache in Fixes/Settings."
        } else {
            " Clear UI cache in Fixes or try Mobile Home Screen in Settings."
        };
        add(
            "warn",
            "lua_app_ui_lag",
            "Roblox Home UI (LuaApp) stalls or bloat detected",
            format!("{}.{motion_hint}", reasons.join(" and ")),
            None,
        );
    }
    if logs.render_view_recreates >= 2
        && cfg.get("close_on_leave").and_then(Value::as_bool) != Some(true)
    {
        add(
            "info",
            "lua_app_renderview_recreate",
            "RenderView teardowns observed with close_on_leave=false",
            format!(
                "Saw {} RenderView destroyed event(s) (normal when switching between games and Home; upstream #798 reports Home can sometimes freeze after leaving a game). If it freezes, try Close on Leave or Mobile Home Screen.",
                logs.render_view_recreates
            ),
            None,
        );
    }
    if logs.teardown_overflow_hits > 0 {
        add(
            "info",
            "teardown_overflow",
            "Upstream Sober teardown buffer-overflow after clean exit",
            format!(
                "Seen {}x after clean_exit_success (harmless to gameplay; upstream Sober runtime bug).",
                logs.teardown_overflow_hits
            ),
            None,
        );
    }
    if let (Some(cap), Some(disp)) = (framerate_cap, primary_disp)
        && cap == -1
        && disp.refresh_hz >= 90.0
    {
        add(
            "info",
            "framerate_cap_hint",
            "Roblox FramerateCap is at Default (60 FPS) on a high-Hz display",
            format!(
                "{} runs at {:.0} Hz, while Roblox Default (-1) caps at 60 FPS. Set FramerateCap in Settings or run auto-tune while Sober is closed.",
                disp.name, disp.refresh_hz
            ),
            None,
        );
    }
    let risky_layers: Vec<&String> = gpu
        .vulkan_layers
        .iter()
        .filter(|ly| {
            ly.contains("MANGOHUD")
                || ly.contains("steam_fossilize")
                || ly.contains("steam_overlay")
                || ly.contains("gamescope_wsi")
        })
        .collect();
    if !risky_layers.is_empty() && !fp.user_overrides.env.contains_key("VK_LOADER_LAYERS_DISABLE") {
        add(
            "info",
            "vk_layers_present",
            "Implicit Vulkan overlay layers active",
            format!(
                "Detected {}. Disable them if Sober crashes on startup or stutters.",
                risky_layers.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ),
            Some("isolate-vk-layers"),
        );
    }
    if gpu.is_hybrid && os.session_type == "wayland" {
        add(
            "info",
            "hybrid_wayland",
            "Hybrid GPU on Wayland session",
            "Explicit GPU selection prevents Sober from picking the wrong driver; X11 fallback is available if Wayland flickers.".into(),
            None,
        );
    }
    if let (Some(h), Some(fr)) = (&gpu.host_mesa_version, &fp.mesa_runtime_version)
        && h != fr
    {
        add(
            "info",
            "mesa_version_skew",
            "Host and Flatpak Mesa versions differ",
            format!("Host Mesa {h}, Flatpak runtime Mesa {fr} (expected on rolling distros like CachyOS)."),
            None,
        );
    }
    if logs.unclean_exit_hits > 0 || logs.crash_files_count > 0 {
        add(
            "info",
            "crashes_recorded",
            "Past crashes or unclean exits recorded",
            format!(
                "Unclean exits in recent logs: {}; crash dump files: {}.",
                logs.unclean_exit_hits, logs.crash_files_count
            ),
            None,
        );
    }
    drop(add);
    if f.is_empty() {
        f.push(Finding {
            severity: "ok".to_string(),
            code: "all_good".to_string(),
            title: "No obvious Sober issues detected".to_string(),
            detail: "System and logs look healthy.".into(),
            fix_preset: None,
        });
    }
    f.sort_by_key(|item| severity_rank(&item.severity));
    f
}

pub fn diagnose(paths: &Paths, runner: &dyn CmdRunner) -> Diagnostics {
    let os = read_os_info(runner);
    let tools = ToolFlags {
        gamemoded: command_exists("gamemoded"),
        prime_run: command_exists("prime-run"),
        mangohud: command_exists("mangohud"),
        gamescope: command_exists("gamescope"),
        switcherooctl: command_exists("switcherooctl"),
        vulkaninfo: command_exists("vulkaninfo"),
        curl: command_exists("curl"),
    };

    let fp_ver = runner.run(&["flatpak".into(), "--version".into()], &[]);
    let installed = fp_ver.code == 0;
    let mut sober_installed = false;
    let mut sober_version = None;
    let mut nvidia_runtimes = Vec::new();
    let mut mesa_runtime_version = None;
    let mut user_overrides_raw = String::new();
    let mut effective_permissions = String::new();
    if installed {
        let info = runner.run(&["flatpak".into(), "info".into(), SOBER_APP_ID.into()], &[]);
        if info.code == 0 {
            sober_installed = true;
            for line in info.stdout.lines() {
                if let Some(rest) = line.trim().strip_prefix("Version:") {
                    sober_version = Some(rest.trim().to_string());
                    break;
                }
            }
        }
        let rt = runner.run(
            &[
                "flatpak".into(),
                "list".into(),
                "--runtime".into(),
                "--columns=application,branch,version".into(),
            ],
            &[],
        );
        if rt.code == 0 {
            nvidia_runtimes = extract_nvidia_runtimes(&rt.stdout);
            mesa_runtime_version = extract_mesa_runtime(&rt.stdout);
        }
        let ov = runner.run(
            &[
                "flatpak".into(),
                "override".into(),
                "--user".into(),
                "--show".into(),
                SOBER_APP_ID.into(),
            ],
            &[],
        );
        if ov.code == 0 {
            user_overrides_raw = ov.stdout;
        }
        let perm = runner.run(
            &[
                "flatpak".into(),
                "info".into(),
                "--show-permissions".into(),
                SOBER_APP_ID.into(),
            ],
            &[],
        );
        if perm.code == 0 {
            effective_permissions = perm.stdout;
        }
    }
    let user_overrides = parse_flatpak_overrides(&user_overrides_raw);
    let flatpak = FlatpakInfo {
        installed,
        version: installed.then(|| fp_ver.stdout.trim().to_string()),
        sober_installed,
        sober_version,
        nvidia_runtimes,
        mesa_runtime_version,
        user_overrides_raw,
        user_overrides,
        effective_permissions,
    };

    let (vulkan_devices, vulkan_layers) = if tools.vulkaninfo {
        let vk = runner.run(&["vulkaninfo".into(), "--summary".into()], &[]);
        if vk.code == 0 {
            parse_vulkan_summary(&vk.stdout)
        } else {
            (Vec::new(), Vec::new())
        }
    } else {
        (Vec::new(), Vec::new())
    };
    let nvidia_host_driver = if command_exists("nvidia-smi") {
        let smi = runner.run(
            &[
                "nvidia-smi".into(),
                "--query-gpu=driver_version".into(),
                "--format=csv,noheader".into(),
            ],
            &[],
        );
        if smi.code == 0 {
            smi.stdout.lines().next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        } else {
            None
        }
    } else {
        None
    };

    let has_nvidia = vulkan_devices
        .iter()
        .any(|d| d.vendor_id.eq_ignore_ascii_case("0x10de"))
        || nvidia_host_driver.is_some();
    let amd_dev = vulkan_devices
        .iter()
        .find(|d| d.vendor_id.eq_ignore_ascii_case("0x1002"));
    let has_amd = amd_dev.is_some();
    let host_mesa_version = amd_dev.and_then(|d| extract_mesa_version(&d.driver_info));
    let amd_mesa_select = amd_dev.and_then(|d| {
        let vid = d.vendor_id.to_ascii_lowercase();
        let did = d.device_id.to_ascii_lowercase();
        let v = vid.strip_prefix("0x").unwrap_or(&vid);
        let dev = did.strip_prefix("0x").unwrap_or(&did);
        if !v.is_empty() && !dev.is_empty() {
            Some(format!("{v}:{dev}!"))
        } else {
            None
        }
    });
    let gpu = GpuInfo {
        is_hybrid: vulkan_devices.len() > 1 || (has_nvidia && has_amd),
        vulkan_devices,
        vulkan_layers,
        nvidia_host_driver,
        host_mesa_version,
        has_nvidia,
        has_amd,
        amd_mesa_select,
    };

    let (config, config_error) = match load_sober_config(&paths.config) {
        Ok((map, _)) => (map, None),
        Err(e) => (Map::new(), Some(e)),
    };
    let oom_workaround_stage = fs::read_to_string(&paths.state)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.pointer("/v5/graphics_oom_workaround_stage").and_then(Value::as_i64))
        .unwrap_or(0);
    let displays = detect_display_topology(runner);
    let sober_running = is_sober_running(runner);
    let framerate_cap = read_roblox_xml_int(&paths.basic_settings, "FramerateCap");
    let reduced_motion = read_roblox_xml_bool(&paths.basic_settings, "ReducedMotion");
    let rbx_storage_cache_mb = dir_size_bytes(&paths.cache_dir.join("rbx-storage")) / (1024 * 1024);
    let logs = scan_sober_logs(&paths.logs_dir, &paths.crashes_dir);
    let findings = build_findings(
        &os,
        &tools,
        &flatpak,
        &gpu,
        &displays,
        framerate_cap,
        reduced_motion,
        rbx_storage_cache_mb,
        &config,
        &config_error,
        oom_workaround_stage,
        &logs,
    );

    Diagnostics {
        generated_at: format!("unix:{}", timestamp_slug()),
        sober_running,
        os,
        tools,
        flatpak,
        gpu,
        displays,
        framerate_cap,
        reduced_motion,
        rbx_storage_cache_mb,
        config,
        config_error,
        oom_workaround_stage,
        logs,
        findings,
    }
}

pub fn get_presets(diag: &Diagnostics) -> Vec<Preset> {
    let amd_sel = diag.gpu.amd_mesa_select.clone();
    let nv_ready = diag.gpu.has_nvidia
        && diag
            .gpu
            .nvidia_host_driver
            .as_ref()
            .is_none_or(|h| diag.flatpak.nvidia_runtimes.contains(h));
    let using_opengl = diag.config.get("use_opengl").and_then(Value::as_bool) == Some(true);

    let mut opengl_patch = Map::new();
    opengl_patch.insert("use_opengl".into(), Value::Bool(true));

    let mut vk_patch = Map::new();
    vk_patch.insert("use_opengl".into(), Value::Bool(false));

    let mut perf_patch = Map::new();
    perf_patch.insert("graphics_optimization_mode".into(), Value::String("performance".into()));
    perf_patch.insert("enable_hidpi".into(), Value::Bool(false));
    perf_patch.insert("enable_gamemode".into(), Value::Bool(diag.tools.gamemoded));

    let mut amd_env = BTreeMap::new();
    if let Some(ref sel) = amd_sel {
        amd_env.insert("MESA_VK_DEVICE_SELECT".into(), sel.clone());
    }

    let mut nv_env = BTreeMap::new();
    nv_env.insert("__NV_PRIME_RENDER_OFFLOAD".into(), "1".into());
    nv_env.insert("__GLX_VENDOR_LIBRARY_NAME".into(), "nvidia".into());
    nv_env.insert("__VK_LAYER_NV_optimus".into(), "NVIDIA_only".into());
    nv_env.insert(
        "__EGL_VENDOR_LIBRARY_FILENAMES".into(),
        NVIDIA_EGL_VENDOR_FLATPAK.into(),
    );

    let mut layer_env = BTreeMap::new();
    layer_env.insert("MANGOHUD".into(), "0".into());
    layer_env.insert("VK_LOADER_LAYERS_DISABLE".into(), LAYER_DISABLE_FILTER.into());

    let mut x11_env = BTreeMap::new();
    x11_env.insert("EGL_PLATFORM".into(), "x11".into());
    x11_env.insert("SDL_VIDEODRIVER".into(), "x11".into());
    x11_env.insert("GDK_BACKEND".into(), "x11".into());

    let mut pw_env = BTreeMap::new();
    pw_env.insert("SDL_AUDIO_DRIVER".into(), "pipewire".into());

    let mut touch_patch = Map::new();
    touch_patch.insert("touch_mode".into(), Value::String("fake-off".into()));

    let mut gp_patch = Map::new();
    gp_patch.insert("allow_gamepad_permission".into(), Value::Bool(true));

    vec![
        Preset {
            id: "safe-opengl".into(),
            title: "Safe OpenGL ES Mode".into(),
            summary: "Official Sober workaround for broken Vulkan allocators and OutOfMemory crashes.".into(),
            category: "Renderer".into(),
            config_patch: opengl_patch.clone(),
            env_set: BTreeMap::new(),
            env_unset: Vec::new(),
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: false,
        },
        Preset {
            id: "opengl-nvidia-dgpu".into(),
            title: "OpenGL ES on NVIDIA dGPU".into(),
            summary: "Keeps OpenGL ES (avoids Vulkan #2077 OOM) while forcing EGL/GLX onto NVIDIA instead of the iGPU.".into(),
            category: "Renderer".into(),
            config_patch: opengl_patch,
            env_set: nv_env.clone(),
            env_unset: vec!["MESA_VK_DEVICE_SELECT".into()],
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: nv_ready,
            unavailable_reason: if !diag.gpu.has_nvidia {
                "No NVIDIA GPU detected.".into()
            } else {
                "Flatpak NVIDIA runtime does not match host driver; run flatpak update.".into()
            },
            ephemeral_ok: nv_ready && using_opengl,
        },
        Preset {
            id: "vulkan-amd-igpu".into(),
            title: "Vulkan on AMD RADV".into(),
            summary: match &amd_sel {
                Some(sel) => format!(
                    "Pins MESA_VK_DEVICE_SELECT={sel} to bypass NVIDIA's broken Vulkan allocator while keeping Vulkan."
                ),
                None => "Pins Sober's Vulkan renderer to an AMD RADV iGPU.".into(),
            },
            category: "Renderer".into(),
            config_patch: vk_patch.clone(),
            env_set: amd_env,
            env_unset: vec![
                "__NV_PRIME_RENDER_OFFLOAD".into(),
                "__GLX_VENDOR_LIBRARY_NAME".into(),
                "__VK_LAYER_NV_optimus".into(),
                "__EGL_VENDOR_LIBRARY_FILENAMES".into(),
            ],
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: amd_sel.is_some(),
            unavailable_reason: "No AMD Vulkan device detected.".into(),
            ephemeral_ok: amd_sel.is_some() && !using_opengl,
        },
        Preset {
            id: "vulkan-nvidia-dgpu".into(),
            title: "Vulkan on NVIDIA dGPU (PRIME)".into(),
            summary: "Forces Vulkan/EGL/GLX onto NVIDIA dGPU and clears AMD MESA_VK_DEVICE_SELECT (pair with Performance mode).".into(),
            category: "Renderer".into(),
            config_patch: vk_patch,
            env_set: nv_env,
            env_unset: vec!["MESA_VK_DEVICE_SELECT".into()],
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: nv_ready,
            unavailable_reason: if !diag.gpu.has_nvidia {
                "No NVIDIA GPU detected.".into()
            } else {
                "Flatpak NVIDIA runtime does not match host driver; run flatpak update.".into()
            },
            ephemeral_ok: nv_ready && !using_opengl,
        },
        Preset {
            id: "low-fps-performance".into(),
            title: "Low-FPS Performance Profile".into(),
            summary: format!(
                "Sets graphics_optimization_mode=performance, disables HiDPI, and {} GameMode.",
                if diag.tools.gamemoded { "enables" } else { "disables (gamemoded missing)" }
            ),
            category: "Performance".into(),
            config_patch: perf_patch,
            env_set: BTreeMap::new(),
            env_unset: Vec::new(),
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: false,
        },
        Preset {
            id: "isolate-vk-layers".into(),
            title: "Disable Conflicting Vulkan Layers".into(),
            summary: "Disables MangoHud, Steam Fossilize, Steam Overlay, and Gamescope WSI implicit layers inside Sober (keeps NV_optimus/NV_present).".into(),
            category: "Stability".into(),
            config_patch: Map::new(),
            env_set: layer_env,
            env_unset: Vec::new(),
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: true,
        },
        Preset {
            id: "x11-fallback".into(),
            title: "Force X11 / XWayland".into(),
            summary: "Switches Flatpak sockets to X11 with EGL_PLATFORM=x11, SDL_VIDEODRIVER=x11 & GDK_BACKEND=x11 (maintainer-recommended on Wayland, #636/#2509).".into(),
            category: "Windowing".into(),
            config_patch: Map::new(),
            env_set: x11_env,
            env_unset: Vec::new(),
            sockets: vec!["x11".into()],
            nosockets: vec!["wayland".into()],
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: true,
        },
        Preset {
            id: "wayland-native".into(),
            title: "Force Wayland Native".into(),
            summary: "Restores native Wayland socket and clears X11 EGL_PLATFORM/SDL_VIDEODRIVER/GDK_BACKEND overrides.".into(),
            category: "Windowing".into(),
            config_patch: Map::new(),
            env_set: BTreeMap::new(),
            env_unset: vec!["EGL_PLATFORM".into(), "SDL_VIDEODRIVER".into(), "GDK_BACKEND".into()],
            sockets: vec!["wayland".into()],
            nosockets: vec!["x11".into()],
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: true,
        },
        Preset {
            id: "pipewire-audio".into(),
            title: "Direct PipeWire Audio & Mic".into(),
            summary: "Exposes xdg-run/pipewire-0 and sets SDL_AUDIO_DRIVER=pipewire to fix choppy voice chat mic (#2612/#1703).".into(),
            category: "Audio".into(),
            config_patch: Map::new(),
            env_set: pw_env,
            env_unset: Vec::new(),
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: vec!["xdg-run/pipewire-0".into()],
            devices: Vec::new(),
            available: diag.os.pipewire_socket,
            unavailable_reason: "PipeWire socket not found in XDG_RUNTIME_DIR.".into(),
            ephemeral_ok: diag.os.pipewire_socket,
        },
        Preset {
            id: "touch-fake-off".into(),
            title: "Touch Compatibility (fake-off)".into(),
            summary: "Sets touch_mode=fake-off (desktop UI with touch enabled) to fix stuck movement in games like Entry Point (#2142).".into(),
            category: "Input".into(),
            config_patch: touch_patch,
            env_set: BTreeMap::new(),
            env_unset: Vec::new(),
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: Vec::new(),
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: false,
        },
        Preset {
            id: "gamepad-input".into(),
            title: "Enable Gamepad / Controller".into(),
            summary: "Sets allow_gamepad_permission=true and exposes --device=input (targeted permission, avoids --device=all).".into(),
            category: "Input".into(),
            config_patch: gp_patch,
            env_set: BTreeMap::new(),
            env_unset: Vec::new(),
            sockets: Vec::new(),
            nosockets: Vec::new(),
            filesystems: Vec::new(),
            devices: vec!["input".into()],
            available: true,
            unavailable_reason: String::new(),
            ephemeral_ok: false,
        },
    ]
}

pub fn build_override_flags(preset: &Preset) -> Vec<String> {
    let mut flags = Vec::new();
    for s in &preset.sockets {
        flags.push(format!("--socket={s}"));
    }
    for s in &preset.nosockets {
        flags.push(format!("--nosocket={s}"));
    }
    for f in &preset.filesystems {
        flags.push(format!("--filesystem={f}"));
    }
    for d in &preset.devices {
        flags.push(format!("--device={d}"));
    }
    for (k, v) in &preset.env_set {
        flags.push(format!("--env={k}={v}"));
    }
    for k in &preset.env_unset {
        flags.push(format!("--unset-env={k}"));
    }
    flags
}

fn strip_conflicting_override_entries(raw: &str, preset: &Preset) -> String {
    let mut out = Vec::new();
    let mut section = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            out.push(line.to_string());
            continue;
        }
        if section == "Context" && let Some(rest) = trimmed.strip_prefix("unset-environment=") {
            let kept: Vec<&str> = rest
                .split(';')
                .map(str::trim)
                .filter(|k| !k.is_empty() && !preset.env_set.contains_key(*k))
                .collect();
            if !kept.is_empty() {
                out.push(format!("unset-environment={};", kept.join(";")));
            }
            continue;
        }
        if section == "Environment" && let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if v.trim().is_empty() && preset.env_set.contains_key(key) {
                continue;
            }
            if preset.env_unset.iter().any(|u| u == key) {
                continue;
            }
        }
        out.push(line.to_string());
    }
    out.join("\n") + "\n"
}

pub fn apply_preset(
    preset_id: &str,
    diag: &Diagnostics,
    paths: &Paths,
    runner: &dyn CmdRunner,
    dry_run: bool,
) -> Result<ApplyResult, String> {
    let preset = get_presets(diag)
        .into_iter()
        .find(|p| p.id == preset_id)
        .ok_or_else(|| format!("Unknown preset: {preset_id}"))?;
    if !preset.available {
        return Err(format!(
            "Preset '{}' unavailable: {}",
            preset.id, preset.unavailable_reason
        ));
    }
    let flags = build_override_flags(&preset);
    let override_cmd = (!flags.is_empty()).then(|| {
        let mut cmd = vec!["flatpak".into(), "override".into(), "--user".into()];
        cmd.extend(flags);
        cmd.push(SOBER_APP_ID.into());
        cmd
    });
    let mut res = ApplyResult {
        preset: preset.id.clone(),
        dry_run,
        config_patch: preset.config_patch.clone(),
        override_cmd: override_cmd.clone(),
        config_backup: None,
        override_backup: None,
    };
    if dry_run {
        return Ok(res);
    }
    if !preset.config_patch.is_empty() {
        let (_, bkp) = patch_sober_config(&preset.config_patch, paths)?;
        res.config_backup = bkp.map(|p| p.display().to_string());
    }
    if let Some(cmd) = override_cmd {
        let prev_raw = fs::read_to_string(&paths.override_file).unwrap_or_default();
        let bkp = backup_override_state(paths)?;
        res.override_backup = bkp.map(|p| p.display().to_string());
        // Strip stale empty env assignments / unset-environment entries before invoking flatpak override
        let cleaned = strip_conflicting_override_entries(&prev_raw, &preset);
        if cleaned != prev_raw && !cleaned.trim().is_empty() {
            let _ = atomic_write(&paths.override_file, &cleaned);
        }
        let out = runner.run(&cmd, &[]);
        if out.code != 0 {
            return Err(format!(
                "flatpak override failed (exit {}): {}",
                out.code,
                out.stderr.trim()
            ));
        }
    }
    Ok(res)
}

pub fn restore_last_override_backup(paths: &Paths) -> Result<PathBuf, String> {
    let rd = fs::read_dir(&paths.backup_dir)
        .map_err(|_| "No Lyra backups directory found.".to_string())?;
    let mut candidates: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.ends_with("_flatpak.override") || n.ends_with("_flatpak.override.absent")
            })
        })
        .collect();
    candidates.sort();
    let latest = candidates
        .pop()
        .ok_or_else(|| "No saved Flatpak override backup found.".to_string())?;
    let is_absent = latest
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with("_flatpak.override.absent"));
    if is_absent {
        if paths.override_file.exists() {
            fs::remove_file(&paths.override_file).map_err(|e| e.to_string())?;
        }
    } else {
        let content = fs::read_to_string(&latest).map_err(|e| e.to_string())?;
        atomic_write(&paths.override_file, &content)?;
    }
    let _ = fs::remove_file(&latest);
    Ok(latest)
}

pub fn clear_lyra_env_overrides(paths: &Paths, runner: &dyn CmdRunner) -> Result<Vec<String>, String> {
    backup_override_state(paths)?;
    let mut cmd = vec!["flatpak".into(), "override".into(), "--user".into()];
    for key in MANAGED_ENV_KEYS {
        cmd.push(format!("--unset-env={key}"));
    }
    cmd.push(SOBER_APP_ID.into());
    let out = runner.run(&cmd, &[]);
    if out.code != 0 {
        return Err(format!("flatpak override unset failed (exit {}): {}", out.code, out.stderr.trim()));
    }
    Ok(cmd)
}

pub fn reset_all_overrides(paths: &Paths, runner: &dyn CmdRunner) -> Result<Vec<String>, String> {
    backup_override_state(paths)?;
    let cmd = vec![
        "flatpak".into(),
        "override".into(),
        "--user".into(),
        "--reset".into(),
        SOBER_APP_ID.into(),
    ];
    let out = runner.run(&cmd, &[]);
    if out.code != 0 {
        return Err(format!("flatpak override reset failed (exit {}): {}", out.code, out.stderr.trim()));
    }
    Ok(cmd)
}

pub fn clear_shader_caches(paths: &Paths) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    for name in SHADER_CACHE_FILES {
        let target = paths.cache_dir.join(name);
        if target.is_file() && fs::remove_file(&target).is_ok() {
            removed.push(target);
        }
    }
    removed
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| dir_size_bytes(&e.path()))
        .sum()
}

fn validate_non_symlink_dir(dir: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("Cannot inspect {}: {e}", dir.display())),
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(format!("Refusing to traverse symlinked directory: {}", dir.display()))
        }
        Ok(meta) if !meta.is_dir() => {
            Err(format!("Expected directory, found non-directory: {}", dir.display()))
        }
        Ok(_) => Ok(true),
    }
}

pub fn clear_ui_asset_cache(paths: &Paths, runner: &dyn CmdRunner) -> Result<(usize, u64), String> {
    if is_sober_running(runner) {
        return Err("Close Sober before clearing Roblox UI/asset cache.".into());
    }
    let mut groups: Vec<(&Path, &[&str])> = vec![(&paths.cache_dir, &["rbx-storage", "cache"])];
    if let Some(app_data) = paths.basic_settings.parent() {
        groups.push((app_data, &["rbx-storage.db", "rbx-storage.db-wal", "rbx-storage.db-shm"]));
    }

    let mut removed = 0usize;
    let mut freed = 0u64;
    let mut errors = Vec::new();
    for (dir, names) in groups {
        if let Some(parent) = dir.parent() {
            match validate_non_symlink_dir(parent) {
                Ok(_) => {}
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            }
        }
        let dir_exists = match validate_non_symlink_dir(dir) {
            Ok(exists) => exists,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        if !dir_exists {
            continue;
        }
        let canon_dir = match fs::canonicalize(dir) {
            Ok(c) => c,
            Err(e) => {
                errors.push(format!("Cannot resolve {}: {e}", dir.display()));
                continue;
            }
        };
        for name in names {
            let target = dir.join(name);
            let meta = match fs::symlink_metadata(&target) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => {
                    errors.push(format!("{}: {e}", target.display()));
                    continue;
                }
                Ok(m) => m,
            };
            if meta.file_type().is_symlink() {
                errors.push(format!("Refusing to remove symlink: {}", target.display()));
                continue;
            }
            match fs::canonicalize(&target) {
                Ok(canon_target) if canon_target.starts_with(&canon_dir) => {}
                Ok(_) => {
                    errors.push(format!("Refusing to remove path outside {}: {}", dir.display(), target.display()));
                    continue;
                }
                Err(e) => {
                    errors.push(format!("{}: {e}", target.display()));
                    continue;
                }
            }
            let bytes = dir_size_bytes(&target);
            let res = if meta.is_dir() {
                fs::remove_dir_all(&target)
            } else {
                fs::remove_file(&target)
            };
            match res {
                Ok(()) => {
                    removed += 1;
                    freed += bytes;
                }
                Err(e) => errors.push(format!("{}: {e}", target.display())),
            }
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "Cleared {removed} item(s) ({:.1} MB), but failed on: {}",
            freed as f64 / (1024.0 * 1024.0),
            errors.join("; ")
        ));
    }
    Ok((removed, freed))
}

pub fn install_desktop_branding(paths: &Paths, exe_path: &Path) -> Result<PathBuf, String> {
    atomic_write(&paths.icon_file, LYRA_ICON_SVG)?;
    let exec_str = exe_path.display().to_string();
    let desktop = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Lyra Launcher\n\
         Comment=Cosmic launcher, friends & skin viewer, and Vulkan/CachyOS optimizer for Sober\n\
         Exec=\"{exec_str}\"\n\
         Icon=lyra-launcher\n\
         Terminal=false\n\
         Categories=Game;Utility;\n\
         StartupWMClass=io.github.lyra.Launcher\n"
    );
    atomic_write(&paths.desktop_file, &desktop)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&paths.icon_file) {
            let mut perms = meta.permissions();
            perms.set_mode(0o644);
            let _ = fs::set_permissions(&paths.icon_file, perms);
        }
        if let Ok(meta) = fs::metadata(&paths.desktop_file) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&paths.desktop_file, perms);
        }
    }
    Ok(paths.desktop_file.clone())
}

fn tail_string(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}

pub fn launch_sober(
    uri: Option<&str>,
    temp_preset_id: Option<&str>,
    diag: &Diagnostics,
    paths: &Paths,
    runner: &dyn CmdRunner,
) -> Result<LaunchResult, String> {
    let preset = if let Some(pid) = temp_preset_id {
        let p = get_presets(diag)
            .into_iter()
            .find(|item| item.id == pid)
            .ok_or_else(|| format!("Unknown preset: {pid}"))?;
        if !p.available {
            return Err(format!("Preset '{}' unavailable: {}", p.id, p.unavailable_reason));
        }
        if !p.ephemeral_ok {
            return Err(format!(
                "Preset '{}' needs config.json changes (e.g., use_opengl); click Apply first.",
                p.id
            ));
        }
        Some(p)
    } else {
        None
    };

    let pre_logs = scan_sober_logs(&paths.logs_dir, &paths.crashes_dir);
    let mut cmd = vec!["flatpak".into(), "run".into()];
    let mut unset = Vec::new();
    if let Some(p) = &preset {
        cmd.extend(build_override_flags(p));
        unset.extend(p.env_unset.iter().cloned());
    }
    cmd.push(SOBER_APP_ID.into());
    if let Some(u) = uri {
        cmd.push(u.to_string());
    }

    let out = runner.run(&cmd, &unset);
    let post_logs = scan_sober_logs(&paths.logs_dir, &paths.crashes_dir);
    let mut new_warnings = Vec::new();
    if post_logs.broken_vulkan_allocator_hits > pre_logs.broken_vulkan_allocator_hits {
        new_warnings.push("New broken Vulkan memory allocator warning detected.".into());
    }
    if post_logs.vk_error_hits > pre_logs.vk_error_hits {
        new_warnings.push("New Vulkan error / device lost detected.".into());
    }
    if post_logs.oom_hits > pre_logs.oom_hits {
        new_warnings.push("New Out-of-Memory error detected.".into());
    }
    if post_logs.shader_error_hits > pre_logs.shader_error_hits {
        new_warnings.push("New OpenGL shader compilation errors detected.".into());
    }
    let recommended_preset = if !new_warnings.is_empty() || out.code != 0 {
        if diag.gpu.is_hybrid && diag.gpu.has_amd && diag.config.get("use_opengl").and_then(Value::as_bool) == Some(true) {
            Some("vulkan-amd-igpu".into())
        } else {
            Some("safe-opengl".into())
        }
    } else {
        None
    };
    Ok(LaunchResult {
        cmd,
        returncode: out.code,
        stdout_tail: tail_string(&out.stdout, 2000),
        stderr_tail: tail_string(&out.stderr, 2000),
        new_warnings,
        recommended_preset,
    })
}

pub fn build_auto_tune_plan(diag: &Diagnostics) -> AutoTunePlan {
    let mut presets = vec!["low-fps-performance".to_string()];
    let mut notes = vec!["Performance mode, HiDPI off, GameMode matched to host.".to_string()];
    let primary_disp = diag
        .displays
        .iter()
        .find(|d| d.primary)
        .or_else(|| diag.displays.first());
    let nv_ready = diag.gpu.has_nvidia
        && diag
            .gpu
            .nvidia_host_driver
            .as_ref()
            .is_none_or(|h| diag.flatpak.nvidia_runtimes.contains(h));

    if primary_disp.and_then(|d| d.drm_driver.as_deref()) == Some("nvidia") && nv_ready {
        presets.push("vulkan-nvidia-dgpu".into());
        notes.push("Pinned Vulkan/EGL/GLX to NVIDIA to match your primary display.".into());
    } else if diag.gpu.amd_mesa_select.is_some() {
        presets.push("vulkan-amd-igpu".into());
        notes.push("Pinned Vulkan to AMD RADV to avoid broken NVIDIA allocators.".into());
    } else if diag.gpu.has_nvidia && !nv_ready {
        presets.push("safe-opengl".into());
        notes.push("Fallback to OpenGL ES until NVIDIA Flatpak runtime matches host.".into());
    }

    presets.push("isolate-vk-layers".into());
    notes.push("Disabled MangoHud, Steam overlay/fossilize, and Gamescope WSI implicit layers.".into());

    if diag.os.session_type == "wayland" && diag.gpu.has_nvidia {
        presets.push("x11-fallback".into());
        notes.push("Switched Sober to X11/XWayland to prevent GNOME/Wayland cursor confinement lag.".into());
    }

    let clear_gl_cache = diag.logs.gl_cache_corrupt_hits > 0 || diag.logs.shader_error_hits > 0;
    if clear_gl_cache {
        notes.push("Will clear broken GL shader cache (keeping warm Vulkan cache).".into());
    }

    let framerate_cap = primary_disp.and_then(|d| {
        if d.refresh_hz >= 55.0 {
            let hz = d.refresh_hz.round() as i64;
            let snapped = [60, 120, 144, 165, 200, 240]
                .into_iter()
                .min_by_key(|cand| (*cand - hz).abs())
                .unwrap_or(60);
            Some(snapped)
        } else {
            None
        }
    });
    if let Some(cap) = framerate_cap {
        notes.push(format!("Recommended FramerateCap: {cap} FPS (matches primary display Hz)."));
    }

    AutoTunePlan {
        presets,
        clear_gl_cache,
        framerate_cap,
        framerate_cap_status: if framerate_cap.is_some() {
            "planned".into()
        } else {
            "unchanged".into()
        },
        notes,
    }
}

pub fn apply_auto_tune(
    diag: &Diagnostics,
    paths: &Paths,
    runner: &dyn CmdRunner,
    dry_run: bool,
) -> Result<(AutoTunePlan, Vec<ApplyResult>), String> {
    let mut plan = build_auto_tune_plan(diag);
    let mut results = Vec::new();
    for pid in &plan.presets {
        results.push(apply_preset(pid, diag, paths, runner, dry_run)?);
    }
    if !dry_run && plan.clear_gl_cache {
        let gl_cache = paths.cache_dir.join("shadercachegl.bin");
        if gl_cache.is_file() {
            let _ = fs::remove_file(gl_cache);
        }
    }
    if !dry_run {
        plan.framerate_cap_status = match plan.framerate_cap {
            None => "unchanged (display Hz unknown)".into(),
            Some(_) if !paths.basic_settings.exists() => {
                "skipped (GlobalBasicSettings_13.xml missing — launch Sober once)".into()
            }
            Some(_) if is_sober_running(runner) => {
                "skipped (close Sober first so Roblox won't overwrite it)".into()
            }
            Some(cap) => {
                patch_roblox_xml_int(&paths.basic_settings, "FramerateCap", cap, paths, runner)?;
                format!("applied ({cap} FPS)")
            }
        };
    }
    Ok((plan, results))
}

pub fn stop_sober(runner: &dyn CmdRunner) -> Result<(), String> {
    let out = runner.run(&["flatpak".into(), "kill".into(), SOBER_APP_ID.into()], &[]);
    if out.code != 0 && !out.stderr.contains("not running") {
        return Err(format!("Failed stopping Sober: {}", out.stderr.trim()));
    }
    Ok(())
}

pub fn open_path_in_desktop(target: &Path) -> Result<(), String> {
    if !target.exists() {
        return Err(format!("Path does not exist: {}", target.display()));
    }
    Command::new("xdg-open")
        .arg(target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed opening {}: {e}", target.display()))?;
    Ok(())
}

pub fn build_diagnostics_report(diag: &Diagnostics) -> String {
    let mut lines = vec![
        "# Lyra Launcher Diagnostics Report".to_string(),
        format!("Generated: {}", diag.generated_at),
        String::new(),
        "## System".into(),
        format!("- OS: {} (kernel {})", diag.os.pretty_name, diag.os.kernel),
        format!(
            "- Session: {} / {} (EGL_PLATFORM={})",
            diag.os.desktop,
            diag.os.session_type,
            diag.os.egl_platform.as_deref().unwrap_or("unset")
        ),
        format!(
            "- Flatpak: {} | Sober: {} (running: {})",
            diag.flatpak.version.as_deref().unwrap_or("missing"),
            diag.flatpak.sober_version.as_deref().unwrap_or("not installed"),
            diag.sober_running
        ),
        format!(
            "- Host NVIDIA driver: {} | Flatpak NVIDIA runtimes: {}",
            diag.gpu.nvidia_host_driver.as_deref().unwrap_or("none"),
            if diag.flatpak.nvidia_runtimes.is_empty() {
                "none".to_string()
            } else {
                diag.flatpak.nvidia_runtimes.join(", ")
            }
        ),
        format!(
            "- Host Mesa: {} | Flatpak Mesa: {}",
            diag.gpu.host_mesa_version.as_deref().unwrap_or("n/a"),
            diag.flatpak.mesa_runtime_version.as_deref().unwrap_or("n/a")
        ),
        format!(
            "- GameMode installed: {} | FramerateCap: {} | ReducedMotion: {}",
            diag.tools.gamemoded,
            diag.framerate_cap
                .map(|v| if v == -1 { "default (-1)".into() } else { format!("{v} FPS") })
                .unwrap_or_else(|| "n/a".into()),
            diag.reduced_motion
                .map(|b| if b { "true" } else { "false" })
                .unwrap_or("n/a")
        ),
        format!("- Asset cache (rbx-storage): {} MB", diag.rbx_storage_cache_mb),
        String::new(),
        "## Displays & GPU Topology".into(),
    ];
    if diag.displays.is_empty() {
        lines.push("- None detected".into());
    } else {
        for disp in &diag.displays {
            lines.push(format!(
                "- {}{}: {}x{} @ {:.1} Hz (driver: {})",
                disp.name,
                if disp.primary { " [primary]" } else { "" },
                disp.width,
                disp.height,
                disp.refresh_hz,
                disp.drm_driver.as_deref().unwrap_or("unknown")
            ));
        }
    }
    lines.push(String::new());
    lines.push("## Vulkan GPUs".into());
    if diag.gpu.vulkan_devices.is_empty() {
        lines.push("- None detected".into());
    } else {
        for d in &diag.gpu.vulkan_devices {
            lines.push(format!(
                "- {}: {} ({}:{}) [{} {}]",
                d.index, d.device_name, d.vendor_id, d.device_id, d.driver_name, d.driver_info
            ));
        }
    }
    lines.push(String::new());
    lines.push("## Findings".into());
    for f in &diag.findings {
        let fix = f
            .fix_preset
            .as_ref()
            .map(|p| format!(" (fix: {p})"))
            .unwrap_or_default();
        lines.push(format!("- [{}] {}: {}{}", f.severity.to_ascii_uppercase(), f.title, f.detail, fix));
    }
    let ordered_cfg: BTreeMap<&String, &Value> = diag.config.iter().collect();
    let cfg_json = serde_json::to_string_pretty(&ordered_cfg).unwrap_or_else(|_| "{}".into());
    lines.extend([
        String::new(),
        "## Sober Config (cookies/secrets never read)".into(),
        "```json".into(),
        cfg_json,
        "```".into(),
        String::new(),
        "## Recent Log Summary".into(),
        format!(
            "- Logs scanned (max 10): {} | Last log: {}",
            diag.logs.log_count,
            diag.logs.last_log.as_deref().unwrap_or("none")
        ),
        format!(
            "- Last renderer/GPU: {} / {} (VRAM cap: {})",
            diag.logs.last_renderer.as_deref().unwrap_or("unknown"),
            diag.logs.last_gpu.as_deref().unwrap_or("unknown"),
            diag.logs
                .vram_cap_mb
                .map(|m| format!("{m} MB"))
                .unwrap_or_else(|| "n/a".into())
        ),
        format!(
            "- Last swapchain: {} | Last session: {}",
            diag.logs.last_swapchain_info.as_deref().unwrap_or("n/a"),
            diag.logs
                .last_session_secs
                .map(|s| format!("{s}s"))
                .unwrap_or_else(|| "n/a".into())
        ),
        format!(
            "- Broken Vulkan allocator hits: {} | Layer recreate warnings: {}",
            diag.logs.broken_vulkan_allocator_hits, diag.logs.vk_recreate_warn_hits
        ),
        format!(
            "- VK errors: {} | OOM hits: {}",
            diag.logs.vk_error_hits, diag.logs.oom_hits
        ),
        format!(
            "- Shader errors: {} | Truncated GL cache: {} | WAL recoveries: {}",
            diag.logs.shader_error_hits,
            diag.logs.gl_cache_corrupt_hits,
            diag.logs.sqlite_wal_recovery_hits
        ),
        format!(
            "- Teardown overflows: {} | Unclean exits: {} | Crash dumps: {}",
            diag.logs.teardown_overflow_hits,
            diag.logs.unclean_exit_hits,
            diag.logs.crash_files_count
        ),
        format!(
            "- LuaApp video fails: {} | RenderView destroys: {}",
            diag.logs.lua_app_video_fail_hits, diag.logs.render_view_recreates
        ),
        String::new(),
        "## Flatpak User Overrides".into(),
        "```ini".into(),
        if diag.flatpak.user_overrides_raw.trim().is_empty() {
            "(none)".into()
        } else {
            diag.flatpak.user_overrides_raw.trim().to_string()
        },
        "```".into(),
    ]);
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeRunner;

    impl CmdRunner for FakeRunner {
        fn run(&self, cmd: &[String], _extra_unset: &[String]) -> CmdResult {
            let joined = cmd.join(" ");
            if cmd.len() >= 2 && cmd[0] == "flatpak" && cmd[1] == "--version" {
                return CmdResult { code: 0, stdout: "Flatpak 1.18.6\n".into(), stderr: String::new() };
            }
            if cmd.len() >= 2 && cmd[0] == "flatpak" && cmd[1] == "info" && !joined.contains("--show-permissions") {
                return CmdResult { code: 0, stdout: "            Version: 1.8.0\n".into(), stderr: String::new() };
            }
            if joined.contains("list --runtime") {
                return CmdResult {
                    code: 0,
                    stdout: "org.freedesktop.Platform.GL.nvidia-620-85-02\t1.4\t\norg.freedesktop.Platform.GL.default\t26.08\t26.2.8\n".into(),
                    stderr: String::new(),
                };
            }
            if joined.contains("--show ") {
                return CmdResult {
                    code: 0,
                    stdout: "[Context]\nfilesystems=xdg-run/discord-ipc-0;\n".into(),
                    stderr: String::new(),
                };
            }
            if cmd.first().map(String::as_str) == Some("vulkaninfo") {
                return CmdResult {
                    code: 0,
                    stdout: "Instance Layers: count = 1\nVK_LAYER_MANGOHUD_overlay_x86_64 Vulkan 1.3.0\nDevices:\nGPU0:\n  vendorID = 0x1002\n  deviceID = 0x1681\n  deviceName = AMD Radeon 660M (RADV REMBRANDT)\n  driverName = radv\n  driverInfo = Mesa 26.3.1\nGPU1:\n  vendorID = 0x10de\n  deviceID = 0x25ac\n  deviceName = NVIDIA GeForce RTX 3050 6GB Laptop GPU\n  driverName = NVIDIA\n  driverInfo = 620.85.02\n".into(),
                    stderr: String::new(),
                };
            }
            if cmd.first().map(String::as_str) == Some("nvidia-smi") {
                return CmdResult { code: 0, stdout: "620.85.02\n".into(), stderr: String::new() };
            }
            if joined.starts_with("flatpak override --user") {
                assert!(joined.contains("MESA_VK_DEVICE_SELECT=1002:1681!"));
                assert!(joined.contains("--unset-env=__NV_PRIME_RENDER_OFFLOAD"));
                return CmdResult::default();
            }
            CmdResult::default()
        }
    }

    fn temp_paths(tag: &str) -> Paths {
        let root = env::temp_dir().join(format!("lyra_test_{tag}_{}", timestamp_slug()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Paths {
            config: root.join("config.json"),
            state: root.join("state"),
            basic_settings: root.join("GlobalBasicSettings_13.xml"),
            logs_dir: root.join("logs"),
            crashes_dir: root.join("crashes"),
            cache_dir: root.join("cache"),
            override_file: root.join("override"),
            lyra_data_dir: root.join("data"),
            backup_dir: root.join("backups"),
            prefs_file: root.join("prefs.json"),
            avatar_cache_dir: root.join("avatars"),
            desktop_file: root.join("lyra.desktop"),
            icon_file: root.join("lyra.svg"),
        }
    }

    #[test]
    fn jsonc_patch_and_reject_deprecated() {
        let p = temp_paths("jsonc");
        fs::write(
            &p.config,
            "// Header\n// https://vinegarhq.org/Sober\n{\n  \"use_opengl\": false,\n  /* block */\n  \"fflags\": {\"Url\": \"https://x.com//ok\"},\n  \"enable_gamemode\": true\n}\n",
        )
        .unwrap();
        let (cfg, header) = load_sober_config(&p.config).unwrap();
        assert_eq!(cfg["fflags"]["Url"], "https://x.com//ok");
        assert!(header.contains("vinegarhq.org"));

        let mut upd = Map::new();
        upd.insert("use_opengl".into(), Value::Bool(true));
        let (merged, bkp) = patch_sober_config(&upd, &p).unwrap();
        assert!(bkp.unwrap().exists());
        assert_eq!(merged["use_opengl"], true);
        assert_eq!(merged["enable_gamemode"], true);

        let mut bad = Map::new();
        bad.insert("bring_back_oof".into(), Value::Bool(true));
        assert!(patch_sober_config(&bad, &p).is_err());
        let _ = fs::remove_dir_all(p.config.parent().unwrap());
    }

    #[test]
    fn logs_overrides_and_shader_cleaner() {
        let ov = parse_flatpak_overrides(
            "[Context]\nfilesystems=xdg-run/discord-ipc-0;\nsockets=x11;!wayland;\n[Environment]\n__NV_PRIME_RENDER_OFFLOAD=1\nMESA_VK_DEVICE_SELECT=1002:1681!\n",
        );
        assert_eq!(ov.env.get("__NV_PRIME_RENDER_OFFLOAD").map(String::as_str), Some("1"));
        assert_eq!(ov.filesystems, vec!["xdg-run/discord-ipc-0"]);

        let p = temp_paths("logs");
        fs::create_dir_all(&p.logs_dir).unwrap();
        fs::create_dir_all(&p.crashes_dir).unwrap();
        fs::create_dir_all(&p.cache_dir).unwrap();
        fs::write(p.cache_dir.join("shadercachevk.bin"), b"vk").unwrap();
        fs::write(p.cache_dir.join("shadercachegl.bin"), b"gl").unwrap();
        fs::write(p.cache_dir.join("cookies"), b"SECRET_TOKEN").unwrap();
        fs::write(p.crashes_dir.join("dump1"), b"x").unwrap();
        fs::write(
            p.logs_dir.join("2026-12-20_10-00-00.log"),
            "create_vulkan=true\nmi_option_retry_on_oom=400\nbroken Vulkan memory allocator\nVulkan Device: NVIDIA RTX 3050\n",
        )
        .unwrap();
        fs::write(
            p.logs_dir.join("2026-12-21_10-00-00.log"),
            "create_opengl=true\nGL Renderer: NVIDIA RTX 3050\nfailed to create shader GrassVSUnified\nGL shader program cache file missing or truncated\nclean_exit_success\n",
        )
        .unwrap();
        let s = scan_sober_logs(&p.logs_dir, &p.crashes_dir);
        assert_eq!(s.broken_vulkan_allocator_hits, 1);
        assert_eq!(s.oom_hits, 0);
        assert_eq!(s.shader_error_hits, 1);
        assert_eq!(s.unclean_exit_hits, 1);
        assert_eq!(s.last_renderer.as_deref(), Some("opengl"));

        let removed = clear_shader_caches(&p);
        assert_eq!(removed.len(), 2);
        assert!(p.cache_dir.join("cookies").exists());
        let _ = fs::remove_dir_all(p.config.parent().unwrap());
    }

    #[test]
    fn diagnose_apply_and_report() {
        let p = temp_paths("apply");
        fs::write(&p.config, "{\"use_opengl\": true, \"enable_gamemode\": false}\n").unwrap();
        fs::write(&p.override_file, "[Context]\nfilesystems=xdg-run/discord-ipc-0;\n").unwrap();
        let diag = diagnose(&p, &FakeRunner);
        assert!(diag.gpu.is_hybrid);
        assert_eq!(diag.gpu.amd_mesa_select.as_deref(), Some("1002:1681!"));

        let amd = get_presets(&diag).into_iter().find(|x| x.id == "vulkan-amd-igpu").unwrap();
        assert!(!amd.ephemeral_ok);

        let res = apply_preset("vulkan-amd-igpu", &diag, &p, &FakeRunner, false).unwrap();
        assert!(res.override_cmd.is_some());
        let (reloaded, _) = load_sober_config(&p.config).unwrap();
        assert_eq!(reloaded["use_opengl"], false);

        let report = build_diagnostics_report(&diag);
        assert!(report.contains("- GPU0:") && !report.contains("GPUGPU0"));

        // Verify ephemeral flags include --unset-env so saved Flatpak overrides are shadowed
        let run_flags = build_override_flags(&amd);
        assert!(run_flags.iter().any(|f| f == "--unset-env=__NV_PRIME_RENDER_OFFLOAD"));

        let _ = fs::remove_dir_all(p.config.parent().unwrap());
    }

    #[test]
    fn undo_absent_override_and_preserve_mode() {
        let p = temp_paths("undo_mode");
        fs::write(&p.config, "{\"use_opengl\": false}\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p.config, fs::Permissions::from_mode(0o600)).unwrap();
            let mut upd = Map::new();
            upd.insert("use_opengl".into(), Value::Bool(true));
            patch_sober_config(&upd, &p).unwrap();
            let mode = fs::metadata(&p.config).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // override_file does not exist before mutation -> backup records .absent marker
        assert!(!p.override_file.exists());
        backup_override_state(&p).unwrap();
        atomic_write(&p.override_file, "[Environment]\nMESA_VK_DEVICE_SELECT=1002:1681!\n").unwrap();
        assert!(p.override_file.exists());
        restore_last_override_backup(&p).unwrap();
        assert!(!p.override_file.exists());
        let _ = fs::remove_dir_all(p.config.parent().unwrap());
    }

    #[test]
    fn topology_xml_cap_logs_and_autotune() {
        let xr = "Screen 0: minimum 16 x 16\nHDMI-1 connected primary 1920x1080+1920+0\n   1920x1080    200.00*+\neDP-1 connected 1920x1080+0+0\n   1920x1080    143.88*+\n";
        let outs = parse_xrandr_outputs(xr);
        assert_eq!(outs.len(), 2);
        assert!(outs[0].primary);
        assert_eq!(outs[0].name, "HDMI-1");
        assert!((outs[0].refresh_hz - 200.0).abs() < 0.01);
        assert_eq!(outs[1].width, 1920);

        let p = temp_paths("xml_auto");
        fs::write(
            &p.basic_settings,
            "<roblox><Properties><int name=\"FramerateCap\">-1</int></Properties></roblox>\n",
        )
        .unwrap();
        assert_eq!(read_roblox_xml_int(&p.basic_settings, "FramerateCap"), Some(-1));
        patch_roblox_xml_int(&p.basic_settings, "FramerateCap", 200, &p, &FakeRunner).unwrap();
        assert_eq!(read_roblox_xml_int(&p.basic_settings, "FramerateCap"), Some(200));

        // Ensure running Sober blocks XML mutation
        struct RunningRunner;
        impl CmdRunner for RunningRunner {
            fn run(&self, _cmd: &[String], _u: &[String]) -> CmdResult {
                CmdResult { code: 0, stdout: format!("{SOBER_APP_ID}\n"), stderr: String::new() }
            }
        }
        assert!(patch_roblox_xml_int(&p.basic_settings, "FramerateCap", 144, &p, &RunningRunner).is_err());

        // Extended log fields
        fs::create_dir_all(&p.logs_dir).unwrap();
        fs::write(
            p.logs_dir.join("2026-12-25_14-12-14.log"),
            "create_vulkan=true\n\
             WARN: vulkan: Destroying and recreating Vulkan instances\n\
             setting caps.videoMemory = 3221225472\n\
             Vulkan: swapchain images 3 present mode 0 format 44 size 1920x1080\n\
             sqlite3_error_log: 283 - recovered 6 frames\n\
             will_do_clean_exit delta=680000ms\n\
             clean_exit_success\n\
             *** buffer overflow detected ***: terminated\n",
        )
        .unwrap();
        let ls = scan_sober_logs(&p.logs_dir, &p.crashes_dir);
        assert_eq!(ls.vram_cap_mb, Some(3072));
        assert_eq!(ls.vk_recreate_warn_hits, 1);
        assert_eq!(ls.sqlite_wal_recovery_hits, 1);
        assert_eq!(ls.teardown_overflow_hits, 1);
        assert_eq!(ls.last_session_secs, Some(680));

        // Strip stale override entries while keeping Discord IPC
        let mut diag = diagnose(&p, &FakeRunner);
        diag.displays = vec![DisplayOutput {
            name: "HDMI-1".into(),
            primary: true,
            width: 1920,
            height: 1080,
            refresh_hz: 200.0,
            drm_driver: Some("nvidia".into()),
        }];
        diag.os.session_type = "wayland".into();
        let plan = build_auto_tune_plan(&diag);
        assert!(plan.presets.contains(&"vulkan-nvidia-dgpu".to_string()));
        assert!(plan.presets.contains(&"isolate-vk-layers".to_string()));
        assert!(plan.presets.contains(&"x11-fallback".to_string()));
        assert_eq!(plan.framerate_cap, Some(200));

        let nv = get_presets(&diag).into_iter().find(|x| x.id == "vulkan-nvidia-dgpu").unwrap();
        let cleaned = strip_conflicting_override_entries(
            "[Context]\nfilesystems=xdg-run/discord-ipc-0;\nunset-environment=__NV_PRIME_RENDER_OFFLOAD;OTHER;\n[Environment]\n__NV_PRIME_RENDER_OFFLOAD=\nMESA_VK_DEVICE_SELECT=1002:1681!\n",
            &nv,
        );
        assert!(cleaned.contains("discord-ipc-0"));
        assert!(cleaned.contains("unset-environment=OTHER;"));
        assert!(!cleaned.contains("MESA_VK_DEVICE_SELECT"));
        let _ = fs::remove_dir_all(p.config.parent().unwrap());
    }

    #[test]
    fn ui_lag_xml_bool_cache_and_log_metrics() {
        let p = temp_paths("ui_lag");
        let app_data = p.basic_settings.parent().unwrap();
        fs::create_dir_all(app_data).unwrap();
        fs::create_dir_all(p.cache_dir.join("rbx-storage/00")).unwrap();
        fs::create_dir_all(p.cache_dir.join("cache")).unwrap();
        fs::create_dir_all(&p.logs_dir).unwrap();
        fs::create_dir_all(&p.crashes_dir).unwrap();

        fs::write(
            &p.basic_settings,
            "<roblox><Properties><bool name=\"ReducedMotion\">false</bool></Properties></roblox>\n",
        )
        .unwrap();
        fs::write(app_data.join("cookies"), b"KEEP_ME").unwrap();
        fs::write(app_data.join("rbx-storage.db"), vec![0u8; 4096]).unwrap();
        fs::write(app_data.join("rbx-storage.db-wal"), vec![0u8; 1024]).unwrap();
        fs::write(p.cache_dir.join("shadercachevk.bin"), b"WARM_VK").unwrap();
        fs::write(p.cache_dir.join("rbx-storage/00/blob"), vec![1u8; 2048]).unwrap();
        fs::write(p.cache_dir.join("cache/flag_cache.dat"), vec![2u8; 512]).unwrap();

        struct RunningRunner;
        impl CmdRunner for RunningRunner {
            fn run(&self, _cmd: &[String], _u: &[String]) -> CmdResult {
                CmdResult { code: 0, stdout: format!("{SOBER_APP_ID}\n"), stderr: String::new() }
            }
        }
        assert_eq!(read_roblox_xml_bool(&p.basic_settings, "ReducedMotion"), Some(false));
        assert!(patch_roblox_xml_bool(&p.basic_settings, "ReducedMotion", true, &p, &RunningRunner).is_err());
        assert!(clear_ui_asset_cache(&p, &RunningRunner).is_err());

        patch_roblox_xml_bool(&p.basic_settings, "ReducedMotion", true, &p, &FakeRunner).unwrap();
        assert_eq!(read_roblox_xml_bool(&p.basic_settings, "ReducedMotion"), Some(true));

        let (removed, freed) = clear_ui_asset_cache(&p, &FakeRunner).unwrap();
        assert_eq!(removed, 4);
        assert_eq!(freed, 4096 + 1024 + 2048 + 512);
        assert!(app_data.join("cookies").exists());
        assert!(p.basic_settings.exists());
        assert!(p.cache_dir.join("shadercachevk.bin").exists());
        assert!(!p.cache_dir.join("rbx-storage").exists());
        assert!(!app_data.join("rbx-storage.db").exists());

        let log = "Asset (Video) \"\" load failed in CoreGui.LuaAppScreenGui.GameTile0.VideoFrame.Video: Request failed\n".repeat(6)
            + "Error: Failed to load video : unrelated place script\n"
            + "RenderView destroyed[1] appExiting:false\nRenderView destroyed[2] appExiting:false\n";
        fs::write(p.logs_dir.join("2026-12-25_22-28-52.log"), log).unwrap();
        let ls = scan_sober_logs(&p.logs_dir, &p.crashes_dir);
        assert_eq!(ls.lua_app_video_fail_hits, 6);
        assert_eq!(ls.render_view_recreates, 2);

        let diag = diagnose(&p, &FakeRunner);
        assert!(diag.findings.iter().any(|f| f.code == "lua_app_ui_lag"));
        assert!(diag.findings.iter().any(|f| f.code == "lua_app_renderview_recreate"));

        // Verify symlinked cache_dir is refused without deleting target contents
        #[cfg(unix)]
        {
            let sym = temp_paths("ui_lag_sym");
            let outside = sym.lyra_data_dir.join("outside_keep");
            fs::create_dir_all(outside.join("rbx-storage")).unwrap();
            fs::write(outside.join("rbx-storage/blob"), b"KEEP").unwrap();
            if let Some(parent) = sym.cache_dir.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            std::os::unix::fs::symlink(&outside, &sym.cache_dir).unwrap();
            let err = clear_ui_asset_cache(&sym, &FakeRunner).unwrap_err();
            assert!(err.contains("symlink"));
            assert!(outside.join("rbx-storage/blob").exists());
            let _ = fs::remove_dir_all(sym.config.parent().unwrap());
        }
        let _ = fs::remove_dir_all(p.config.parent().unwrap());
    }
}
