use crate::core::{
    self, Diagnostics, LaunchResult, LyraPrefs, Paths, RealRunner, FPS_CAP_CHOICES, OPT_MODES,
    TOUCH_MODES,
};
use crate::icons;
use crate::roblox::{self, FriendEntry, ProfileBundle};
use crate::splash;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GBox, Button, CssProvider, DropDown, Entry,
    EventControllerKey, FlowBox, Label, Orientation, Overlay, Picture, PolicyType, ProgressBar,
    ScrolledWindow, Stack, StackTransitionType, StringList, Switch, TextView, WrapMode,
};
use libadwaita as adw;
use adw::prelude::*;
use serde_json::{Map, Value};
use std::cell::{Cell, RefCell};
use std::env;
use std::fs;
use std::path::Path as StdPath;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const STYLE_CSS: &str = include_str!("style.css");
const VALID_TABS: &[&str] = &["home", "friends", "fixes", "settings", "diagnostics"];

enum BgEvent {
    Diagnostics(Box<Diagnostics>),
    Profile(u64, Result<ProfileBundle, String>),
    SkinPreview(u64, Result<(String, String), String>),
    LaunchDone(Result<LaunchResult, String>),
    CacheCleared(Result<(usize, u64), String>),
}

struct UiState {
    paths: Paths,
    prefs: LyraPrefs,
    diag: Option<Diagnostics>,
    profile: Option<ProfileBundle>,
    active_only_friends: bool,
    launching: bool,
    profile_req_id: u64,
    skin_req_id: u64,
    toast_gen: u64,
}

fn lbl(text: &str, classes: &[&str]) -> Label {
    let l = Label::new(Some(text));
    l.set_halign(Align::Start);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

fn clear_box(container: &GBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn presence_meta(presence: &str) -> (&'static str, &'static str, &'static str) {
    match presence {
        "in_game" => ("In Game", "lyra-status-dot-game", "lyra-pill-game"),
        "in_studio" => ("In Studio", "lyra-status-dot-studio", "lyra-pill-warn"),
        "online" => ("Online", "lyra-status-dot-online", "lyra-pill-ok"),
        "offline" => ("Offline", "lyra-status-dot-offline", "lyra-pill"),
        _ => ("Public", "lyra-status-dot-public", "lyra-pill"),
    }
}

fn sev_pill_class(sev: &str) -> &'static str {
    match sev {
        "error" => "lyra-pill-err",
        "warn" => "lyra-pill-warn",
        "ok" => "lyra-pill-ok",
        _ => "lyra-pill",
    }
}

fn load_texture(path: &str) -> Option<gdk::Texture> {
    let p = StdPath::new(path);
    p.is_file()
        .then(|| gdk::Texture::from_file(&gtk4::gio::File::for_path(p)).ok())
        .flatten()
}

fn short_gpu_name(raw: &str) -> String {
    raw.replace("NVIDIA GeForce ", "")
        .replace(" Laptop GPU", "")
        .replace(" (RADV REMBRANDT)", "")
        .replace("AMD ", "")
        .replace("Intel(R) ", "")
        .trim()
        .to_string()
}

fn make_card() -> GBox {
    let b = GBox::new(Orientation::Vertical, 8);
    b.add_css_class("lyra-card");
    b
}

fn make_scroll_page() -> (ScrolledWindow, GBox) {
    let scroll = ScrolledWindow::new();
    scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    let inner = GBox::new(Orientation::Vertical, 14);
    inner.set_margin_top(16);
    inner.set_margin_bottom(22);
    inner.set_margin_start(18);
    inner.set_margin_end(20);
    scroll.set_child(Some(&inner));
    (scroll, inner)
}

fn make_meter(fraction: f64, variant: &str) -> ProgressBar {
    let pb = ProgressBar::new();
    pb.set_fraction(fraction.clamp(0.0, 1.0));
    pb.add_css_class("lyra-meter");
    if !variant.is_empty() {
        pb.add_css_class(variant);
    }
    pb
}

fn set_meter(pb: &ProgressBar, fraction: f64, variant: &str) {
    pb.set_fraction(fraction.clamp(0.0, 1.0));
    for c in ["lyra-meter-ok", "lyra-meter-warn", "lyra-meter-err"] {
        pb.remove_css_class(c);
    }
    if !variant.is_empty() {
        pb.add_css_class(variant);
    }
}

fn make_nav_btn(icon_name: &str, text: &str) -> Button {
    let btn = Button::new();
    btn.add_css_class("lyra-nav-btn");
    let row = GBox::new(Orientation::Horizontal, 10);
    row.append(&icons::icon(icon_name, "#94A3B8", 16));
    let l = Label::new(Some(text));
    l.set_halign(Align::Start);
    row.append(&l);
    btn.set_child(Some(&row));
    btn
}

fn make_btn(icon_name: &str, text: &str, icon_color: &str, class: &str) -> Button {
    let btn = Button::new();
    btn.add_css_class(class);
    let row = GBox::new(Orientation::Horizontal, 7);
    row.set_halign(Align::Center);
    row.append(&icons::icon(icon_name, icon_color, 14));
    let l = Label::new(Some(text));
    row.append(&l);
    btn.set_child(Some(&row));
    btn
}

fn make_icon_btn(icon_name: &str, tooltip: &str) -> Button {
    let btn = Button::new();
    btn.add_css_class("lyra-icon-btn");
    btn.set_tooltip_text(Some(tooltip));
    btn.set_child(Some(&icons::icon(icon_name, "#CBD5E1", 15)));
    btn
}

fn set_nav_active(nav_buttons: &[(String, Button)], active_id: &str) {
    for (k, b) in nav_buttons {
        if k == active_id {
            b.add_css_class("active");
        } else {
            b.remove_css_class("active");
        }
    }
}

pub fn run() -> i32 {
    let app = Application::builder()
        .application_id("io.github.lyra.Launcher")
        .build();

    app.connect_startup(|_| {
        let _ = adw::init();
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        let provider = CssProvider::new();
        provider.load_from_data(STYLE_CSS);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });

    app.connect_activate(build_window);
    app.run().into()
}

fn build_window(app: &Application) {
    let paths = Paths::system();
    let prefs = LyraPrefs::load(&paths);
    let skip_intro = prefs.skip_intro;
    let initial_username = prefs.roblox_username.clone();
    let initial_display = prefs.last_display_name.clone();
    let initial_avatar = prefs.last_avatar_path.clone();
    let initial_tab = prefs
        .last_tab
        .as_deref()
        .filter(|t| VALID_TABS.contains(t))
        .unwrap_or("home")
        .to_string();

    let (tx, rx) = mpsc::channel::<BgEvent>();
    let syncing_settings = Rc::new(Cell::new(false));
    let fps_options: Rc<RefCell<Vec<(i64, String)>>> = Rc::new(RefCell::new(
        FPS_CAP_CHOICES
            .iter()
            .map(|(v, l)| (*v, (*l).to_string()))
            .collect(),
    ));

    let state = Rc::new(RefCell::new(UiState {
        paths: paths.clone(),
        prefs,
        diag: None,
        profile: None,
        active_only_friends: false,
        launching: false,
        profile_req_id: 0,
        skin_req_id: 0,
        toast_gen: 0,
    }));

    let win = adw::ApplicationWindow::builder()
        .application(app)
        .title("Lyra Launcher")
        .default_width(1200)
        .default_height(740)
        .build();
    win.set_size_request(860, 580);
    win.add_css_class("lyra-root");

    let win_box = GBox::new(Orientation::Vertical, 0);
    let header = adw::HeaderBar::new();
    header.add_css_class("lyra-header");
    let hdr_title = Label::new(Some("LYRA"));
    hdr_title.add_css_class("lyra-header-title");
    header.set_title_widget(Some(&hdr_title));
    win_box.append(&header);

    let root_stack = Stack::new();
    root_stack.set_hexpand(true);
    root_stack.set_vexpand(true);
    root_stack.set_transition_type(StackTransitionType::Crossfade);
    root_stack.set_transition_duration(320);
    win_box.append(&root_stack);
    win.set_content(Some(&win_box));

    // Splash intro
    let rs_splash = root_stack.clone();
    let (splash_area, replay_splash, skip_splash) = splash::build_splash(move || {
        rs_splash.set_visible_child_name("app");
    });
    root_stack.add_named(&splash_area, Some("splash"));

    // Window-level Escape/Return/Space skip
    let win_key = EventControllerKey::new();
    let rs_key = root_stack.clone();
    let skip_key = Rc::clone(&skip_splash);
    win_key.connect_key_pressed(move |_c, keyval, _code, _mods| {
        if rs_key.visible_child_name().as_deref() == Some("splash")
            && (keyval == gdk::Key::Escape
                || keyval == gdk::Key::Return
                || keyval == gdk::Key::space)
        {
            skip_key();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(win_key);

    // Main app shell
    let shell = GBox::new(Orientation::Horizontal, 0);
    shell.set_hexpand(true);
    shell.set_vexpand(true);
    root_stack.add_named(&shell, Some("app"));

    // Fixed-width sleek sidebar
    let sidebar = GBox::new(Orientation::Vertical, 4);
    sidebar.set_width_request(214);
    sidebar.set_hexpand(false);
    sidebar.add_css_class("lyra-sidebar");

    let brand_row = GBox::new(Orientation::Horizontal, 10);
    brand_row.set_margin_bottom(14);
    brand_row.set_margin_start(4);
    brand_row.append(&icons::picture_from_svg(core::LYRA_ICON_SVG, 34));
    let brand_text = GBox::new(Orientation::Vertical, 0);
    brand_text.set_valign(Align::Center);
    brand_text.append(&lbl("LYRA", &["lyra-brand"]));
    brand_text.append(&lbl("Sober runtime", &["lyra-brand-sub"]));
    brand_row.append(&brand_text);
    sidebar.append(&brand_row);

    let pages = Stack::new();
    pages.set_hexpand(true);
    pages.set_vexpand(true);
    pages.set_transition_type(StackTransitionType::Crossfade);
    pages.set_transition_duration(160);

    sidebar.append(&lbl("LAUNCHER", &["lyra-nav-section"]));
    let nav_buttons: Rc<RefCell<Vec<(String, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (idx, (id, icon_name, title)) in [
        ("home", "home", "Home"),
        ("friends", "friends", "Friends"),
        ("fixes", "fixes", "Graphics & Fixes"),
        ("settings", "settings", "Settings"),
        ("diagnostics", "diagnostics", "Diagnostics"),
    ]
    .into_iter()
    .enumerate()
    {
        if idx == 2 {
            sidebar.append(&lbl("SYSTEM", &["lyra-nav-section"]));
        }
        let btn = make_nav_btn(icon_name, title);
        if id == initial_tab {
            btn.add_css_class("active");
        }
        let p_clone = pages.clone();
        let nb_weak = Rc::downgrade(&nav_buttons);
        let st_nav = Rc::clone(&state);
        let id_str = id.to_string();
        btn.connect_clicked(move |_| {
            p_clone.set_visible_child_name(&id_str);
            if let Some(nb) = nb_weak.upgrade() {
                set_nav_active(&nb.borrow(), &id_str);
            }
            let mut st = st_nav.borrow_mut();
            st.prefs.last_tab = Some(id_str.clone());
            let _ = st.prefs.save(&st.paths);
        });
        nav_buttons.borrow_mut().push((id.to_string(), btn.clone()));
        sidebar.append(&btn);
    }

    let sb_spacer = GBox::new(Orientation::Vertical, 0);
    sb_spacer.set_vexpand(true);
    sidebar.append(&sb_spacer);

    let sidebar_status = GBox::new(Orientation::Vertical, 6);
    sidebar_status.add_css_class("lyra-card-tight");
    let sb_status_row = GBox::new(Orientation::Horizontal, 6);
    let sb_dot = lbl("●", &["lyra-status-dot-online"]);
    let sb_sober_lbl = lbl("Sober", &["lyra-section-title"]);
    sb_status_row.append(&sb_dot);
    sb_status_row.append(&sb_sober_lbl);
    let sb_gpu_lbl = lbl("Scanning GPUs…", &["lyra-muted"]);
    sb_gpu_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    let replay_btn = make_btn("refresh", "Replay Intro", "#CBD5E1", "lyra-ghost-btn");
    let rs_rep = root_stack.clone();
    let replay_fn = Rc::clone(&replay_splash);
    replay_btn.connect_clicked(move |_| {
        rs_rep.set_visible_child_name("splash");
        replay_fn();
    });
    sidebar_status.append(&lbl("RUNTIME", &["lyra-kpi-label"]));
    sidebar_status.append(&sb_status_row);
    sidebar_status.append(&sb_gpu_lbl);
    sidebar_status.append(&replay_btn);
    sidebar.append(&sidebar_status);
    shell.append(&sidebar);

    // Overlay content area so floating toasts NEVER shift page layout
    let overlay = Overlay::new();
    overlay.set_hexpand(true);
    overlay.set_vexpand(true);
    overlay.set_child(Some(&pages));
    shell.append(&overlay);

    let toast_box = GBox::new(Orientation::Horizontal, 10);
    toast_box.add_css_class("lyra-toast");
    toast_box.set_halign(Align::End);
    toast_box.set_valign(Align::End);
    toast_box.set_margin_end(20);
    toast_box.set_margin_bottom(14);
    toast_box.set_visible(false);
    let toast_lbl = lbl("", &[]);
    toast_lbl.set_wrap(true);
    toast_lbl.set_max_width_chars(64);
    let toast_fix_btn = Button::with_label("Apply Fix");
    toast_fix_btn.add_css_class("lyra-autotune-btn");
    toast_fix_btn.set_visible(false);
    let toast_close = Button::with_label("Dismiss");
    toast_close.add_css_class("lyra-ghost-btn");
    let tb_c = toast_box.clone();
    toast_close.connect_clicked(move |_| tb_c.set_visible(false));
    toast_box.append(&toast_lbl);
    toast_box.append(&toast_fix_btn);
    toast_box.append(&toast_close);
    overlay.add_overlay(&toast_box);

    let toast_fix_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let show_toast = {
        let toast_box = toast_box.clone();
        let toast_lbl = toast_lbl.clone();
        let toast_fix_btn = toast_fix_btn.clone();
        let toast_fix_id = Rc::clone(&toast_fix_id);
        let state = Rc::clone(&state);
        Rc::new(move |msg: &str, fix: Option<String>, sticky: bool| {
            let t_gen = {
                let mut st = state.borrow_mut();
                st.toast_gen = st.toast_gen.wrapping_add(1);
                st.toast_gen
            };
            toast_lbl.set_text(msg);
            if sticky {
                toast_box.add_css_class("lyra-toast-err");
            } else {
                toast_box.remove_css_class("lyra-toast-err");
            }
            if let Some(pid) = fix {
                toast_fix_btn.set_label(&format!("Fix: {pid}"));
                toast_fix_btn.set_visible(true);
                *toast_fix_id.borrow_mut() = Some(pid);
            } else {
                toast_fix_btn.set_visible(false);
                *toast_fix_id.borrow_mut() = None;
            }
            toast_box.set_visible(true);
            if !sticky {
                let tb = toast_box.clone();
                let st_t = Rc::clone(&state);
                glib::timeout_add_local_once(Duration::from_millis(4200), move || {
                    if st_t.borrow().toast_gen == t_gen {
                        tb.set_visible(false);
                    }
                });
            }
        })
    };

    // Triggers
    let trigger_refresh = {
        let tx = tx.clone();
        let paths = paths.clone();
        Rc::new(move || {
            let tx = tx.clone();
            let paths = paths.clone();
            thread::spawn(move || {
                let d = core::diagnose(&paths, &RealRunner);
                let _ = tx.send(BgEvent::Diagnostics(Box::new(d)));
            });
        })
    };

    let trigger_apply = {
        let state = Rc::clone(&state);
        let show_toast = Rc::clone(&show_toast);
        let trigger_refresh = Rc::clone(&trigger_refresh);
        Rc::new(move |preset_id: &str| {
            let (diag, paths) = {
                let st = state.borrow();
                let Some(d) = st.diag.clone() else {
                    show_toast("Diagnostics still loading…", None, false);
                    return;
                };
                (d, st.paths.clone())
            };
            match core::apply_preset(preset_id, &diag, &paths, &RealRunner, false) {
                Ok(_) => {
                    {
                        let mut st = state.borrow_mut();
                        st.prefs.last_preset = Some(preset_id.to_string());
                        let _ = st.prefs.save(&paths);
                    }
                    show_toast(&format!("Applied '{preset_id}' (backups saved)."), None, false);
                    trigger_refresh();
                }
                Err(e) => show_toast(&format!("Preset failed: {e}"), None, true),
            }
        })
    };

    {
        let fid = Rc::clone(&toast_fix_id);
        let ta = Rc::clone(&trigger_apply);
        toast_fix_btn.connect_clicked(move |_| {
            if let Some(pid) = fid.borrow().clone() {
                ta(&pid);
            }
        });
    }

    // ================= HOME PAGE =================
    let (home_scroll, home_box) = make_scroll_page();

    let hero = GBox::new(Orientation::Horizontal, 16);
    hero.add_css_class("lyra-hero");
    let hero_left = GBox::new(Orientation::Vertical, 6);
    hero_left.set_hexpand(true);
    let hero_pills = GBox::new(Orientation::Horizontal, 6);
    hero_pills.add_css_class("lyra-chip-bar");
    let hero_os_pill = lbl("Scanning…", &["lyra-pill"]);
    let hero_rend_pill = lbl("Vulkan", &["lyra-pill", "lyra-pill-game"]);
    let hero_run_pill = lbl("Ready", &["lyra-pill", "lyra-pill-ok"]);
    hero_pills.append(&hero_run_pill);
    hero_pills.append(&hero_os_pill);
    hero_pills.append(&hero_rend_pill);
    hero_left.append(&hero_pills);
    hero_left.append(&lbl("Roblox", &["lyra-hero-title"]));
    let hero_sub = lbl("Scanning runtime telemetry…", &["lyra-hero-sub"]);
    hero_sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    hero_left.append(&hero_sub);
    hero.append(&hero_left);

    let hero_actions = GBox::new(Orientation::Horizontal, 8);
    hero_actions.set_valign(Align::Center);
    let play_btn = make_btn("play", "Play", "#090B10", "lyra-play-btn");
    let stop_btn = make_btn("stop", "Stop", "#FFFFFF", "lyra-stop-btn");
    stop_btn.set_visible(false);
    let autotune_btn = make_btn("tune", "Auto-Tune", "#DBEAFE", "lyra-autotune-btn");
    let shaders_btn = make_icon_btn("trash", "Clear shader caches (keeps login)");
    let refresh_btn = make_icon_btn("refresh", "Refresh diagnostics");
    hero_actions.append(&play_btn);
    hero_actions.append(&stop_btn);
    hero_actions.append(&autotune_btn);
    hero_actions.append(&shaders_btn);
    hero_actions.append(&refresh_btn);
    hero.append(&hero_actions);
    home_box.append(&hero);

    let trigger_launch = {
        let tx = tx.clone();
        let state = Rc::clone(&state);
        let show_toast = Rc::clone(&show_toast);
        let play_btn = play_btn.clone();
        let stop_btn = stop_btn.clone();
        let hero_run_pill = hero_run_pill.clone();
        Rc::new(move |preset_id: Option<String>| {
            let (diag, paths) = {
                let mut st = state.borrow_mut();
                if st.launching {
                    return;
                }
                let Some(d) = st.diag.clone() else {
                    show_toast("Diagnostics still loading…", None, false);
                    return;
                };
                st.launching = true;
                (d, st.paths.clone())
            };
            play_btn.set_sensitive(false);
            stop_btn.set_visible(true);
            hero_run_pill.set_text("Running");
            show_toast(
                &match &preset_id {
                    Some(p) => format!("Testing Sober with '{p}'…"),
                    None => "Launching Sober…".into(),
                },
                None,
                false,
            );
            let tx = tx.clone();
            thread::spawn(move || {
                let res = core::launch_sober(None, preset_id.as_deref(), &diag, &paths, &RealRunner);
                let _ = tx.send(BgEvent::LaunchDone(res));
            });
        })
    };

    {
        let tl = Rc::clone(&trigger_launch);
        play_btn.connect_clicked(move |_| tl(None));
    }
    {
        let st = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        stop_btn.connect_clicked(move |_| match core::stop_sober(&RealRunner) {
            Ok(()) => {
                st("Stopped Sober.", None, false);
                tr();
            }
            Err(e) => st(&format!("Stop failed: {e}"), None, true),
        });
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        autotune_btn.connect_clicked(move |_| {
            let (diag, paths) = {
                let b = st.borrow();
                let Some(d) = b.diag.clone() else {
                    sb("Diagnostics still loading…", None, false);
                    return;
                };
                (d, b.paths.clone())
            };
            match core::apply_auto_tune(&diag, &paths, &RealRunner, false) {
                Ok((plan, _)) => {
                    sb(
                        &format!(
                            "Auto-tuned: {} • FPS cap: {}",
                            plan.presets.join(", "),
                            plan.framerate_cap_status
                        ),
                        None,
                        false,
                    );
                    tr();
                }
                Err(e) => sb(&format!("Auto-Tune failed: {e}"), None, true),
            }
        });
    }
    {
        let tr = Rc::clone(&trigger_refresh);
        refresh_btn.connect_clicked(move |_| tr());
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        shaders_btn.connect_clicked(move |_| {
            let removed = core::clear_shader_caches(&st.borrow().paths);
            sb(&format!("Cleared {} shader cache file(s).", removed.len()), None, false);
            tr();
        });
    }

    // 4-tile telemetry KPI strip with live micro-meters
    let kpi_row = GBox::new(Orientation::Horizontal, 10);
    kpi_row.set_homogeneous(true);
    let kpi_disp_val = lbl("—", &["lyra-kpi-value"]);
    let kpi_disp_sub = lbl("Scanning…", &["lyra-muted"]);
    let kpi_disp_bar = make_meter(0.0, "");
    let kpi_vram_val = lbl("—", &["lyra-kpi-value"]);
    let kpi_vram_sub = lbl("Scanning…", &["lyra-muted"]);
    let kpi_vram_bar = make_meter(0.0, "");
    let kpi_rt_val = lbl("—", &["lyra-kpi-value"]);
    let kpi_rt_sub = lbl("Scanning…", &["lyra-muted"]);
    let kpi_rt_bar = make_meter(0.0, "lyra-meter-ok");
    let kpi_fps_val = lbl("—", &["lyra-kpi-value"]);
    let kpi_fps_sub = lbl("Scanning…", &["lyra-muted"]);
    let kpi_fps_bar = make_meter(0.0, "");

    for (idx, (title, val, sub, bar)) in [
        ("DISPLAY → GPU", &kpi_disp_val, &kpi_disp_sub, &kpi_disp_bar),
        ("VRAM & SHADERS", &kpi_vram_val, &kpi_vram_sub, &kpi_vram_bar),
        ("RUNTIME MATCH", &kpi_rt_val, &kpi_rt_sub, &kpi_rt_bar),
        ("FRAMERATE CAP", &kpi_fps_val, &kpi_fps_sub, &kpi_fps_bar),
    ]
    .into_iter()
    .enumerate()
    {
        let c = make_card();
        c.add_css_class("lyra-kpi-card");
        if idx == 0 {
            c.add_css_class("lyra-kpi-accent");
        }
        val.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        c.append(&lbl(title, &["lyra-kpi-label"]));
        c.append(val);
        c.append(bar);
        c.append(sub);
        kpi_row.append(&c);
    }
    home_box.append(&kpi_row);

    // Dual showcase row (Locker Character Stage + Friends + Priority Fixes)
    let showcase_row = GBox::new(Orientation::Horizontal, 12);
    let skin_card = make_card();
    skin_card.set_width_request(290);
    skin_card.set_hexpand(false);
    skin_card.append(&lbl("AVATAR LOCKER", &["lyra-kpi-label"]));

    let pedestal = GBox::new(Orientation::Vertical, 6);
    pedestal.add_css_class("lyra-pedestal");
    let skin_pic = Picture::new();
    skin_pic.set_size_request(210, 210);
    skin_pic.set_can_shrink(true);
    skin_pic.set_halign(Align::Center);
    skin_pic.set_valign(Align::Center);
    if let Some(ref cached) = initial_avatar
        && let Some(tex) = load_texture(cached)
    {
        skin_pic.set_paintable(Some(&tex));
    } else {
        skin_pic.set_paintable(icons::picture_from_svg(core::LYRA_ICON_SVG, 120).paintable().as_ref());
    }
    let skin_name_lbl = lbl(
        initial_display.as_deref().unwrap_or("Load a profile"),
        &["lyra-section-title"],
    );
    skin_name_lbl.set_halign(Align::Center);
    let skin_sub_text = if initial_username.is_empty() {
        "Enter a Roblox username".to_string()
    } else {
        format!("@{initial_username}")
    };
    let skin_sub_lbl = lbl(&skin_sub_text, &["lyra-muted"]);
    skin_sub_lbl.set_halign(Align::Center);
    pedestal.append(&skin_pic);
    pedestal.append(&skin_name_lbl);
    pedestal.append(&skin_sub_lbl);
    skin_card.append(&pedestal);

    let home_user_bar = GBox::new(Orientation::Horizontal, 6);
    let home_user_entry = Entry::new();
    home_user_entry.set_placeholder_text(Some("Roblox username…"));
    home_user_entry.set_text(&initial_username);
    home_user_entry.add_css_class("lyra-entry");
    home_user_entry.set_hexpand(true);
    let home_load_btn = make_btn("search", "Load", "#CBD5E1", "lyra-ghost-btn");
    home_user_bar.append(&home_user_entry);
    home_user_bar.append(&home_load_btn);
    skin_card.append(&home_user_bar);
    showcase_row.append(&skin_card);

    // Right column: Friends + Health Notes stacked crisply above the fold
    let right_col = GBox::new(Orientation::Vertical, 12);
    right_col.set_hexpand(true);

    let home_friends_card = make_card();
    let hf_hdr = GBox::new(Orientation::Horizontal, 8);
    hf_hdr.append(&lbl("ACTIVE FRIENDS", &["lyra-kpi-label"]));
    let hf_sp = GBox::new(Orientation::Horizontal, 0);
    hf_sp.set_hexpand(true);
    hf_hdr.append(&hf_sp);
    let hf_mode_lbl = lbl("Public mode", &["lyra-pill"]);
    hf_hdr.append(&hf_mode_lbl);
    home_friends_card.append(&hf_hdr);
    let home_friends_list = GBox::new(Orientation::Vertical, 6);
    home_friends_card.append(&home_friends_list);
    right_col.append(&home_friends_card);

    let issues_card = make_card();
    issues_card.set_vexpand(true);
    issues_card.append(&lbl("SYSTEM HEALTH & QUICK FIXES", &["lyra-kpi-label"]));
    let home_issues_box = GBox::new(Orientation::Vertical, 6);
    issues_card.append(&home_issues_box);
    right_col.append(&issues_card);

    showcase_row.append(&right_col);
    home_box.append(&showcase_row);
    pages.add_named(&home_scroll, Some("home"));

    // ================= FRIENDS PAGE =================
    let (friends_scroll, friends_box) = make_scroll_page();
    let f_top = make_card();
    let f_bar = GBox::new(Orientation::Horizontal, 8);
    let f_entry = Entry::new();
    f_entry.set_placeholder_text(Some("Roblox username…"));
    f_entry.set_text(&initial_username);
    f_entry.add_css_class("lyra-entry");
    f_entry.set_hexpand(true);
    let f_load = make_btn("search", "Load Profile", "#090B10", "lyra-play-btn");
    let f_filter = Button::with_label("All Friends");
    f_filter.add_css_class("lyra-ghost-btn");
    f_bar.append(&f_entry);
    f_bar.append(&f_load);
    f_bar.append(&f_filter);
    f_top.append(&f_bar);
    let f_note = lbl(
        "Export LYRA_ROBLOSECURITY in your shell to unlock live friends & in-game presence (in-memory only).",
        &["lyra-muted"],
    );
    f_note.set_wrap(true);
    f_top.append(&f_note);
    friends_box.append(&f_top);

    let friends_flow = FlowBox::new();
    friends_flow.set_selection_mode(gtk4::SelectionMode::None);
    friends_flow.set_column_spacing(10);
    friends_flow.set_row_spacing(10);
    friends_flow.set_max_children_per_line(3);
    friends_flow.set_min_children_per_line(1);
    friends_box.append(&friends_flow);
    pages.add_named(&friends_scroll, Some("friends"));

    // Shared username sync & profile loader (fixes drift bug!)
    let trigger_profile = {
        let tx = tx.clone();
        let state = Rc::clone(&state);
        let show_toast = Rc::clone(&show_toast);
        let home_e = home_user_entry.clone();
        let friends_e = f_entry.clone();
        Rc::new(move |username: String| {
            let clean = username.trim().to_string();
            if clean.is_empty() {
                show_toast("Enter a Roblox username first.", None, false);
                return;
            }
            if home_e.text().as_str() != clean {
                home_e.set_text(&clean);
            }
            if friends_e.text().as_str() != clean {
                friends_e.set_text(&clean);
            }
            let (req_id, cache_dir) = {
                let mut st = state.borrow_mut();
                st.profile_req_id = st.profile_req_id.wrapping_add(1);
                st.prefs.roblox_username = clean.clone();
                let _ = st.prefs.save(&st.paths);
                (st.profile_req_id, st.paths.avatar_cache_dir.clone())
            };
            show_toast(&format!("Refreshing @{clean}…"), None, false);
            let tx = tx.clone();
            thread::spawn(move || {
                let res = roblox::load_profile_bundle(&clean, &cache_dir);
                let _ = tx.send(BgEvent::Profile(req_id, res));
            });
        })
    };

    {
        let e = home_user_entry.clone();
        let tp = Rc::clone(&trigger_profile);
        home_load_btn.connect_clicked(move |_| tp(e.text().to_string()));
    }
    {
        let tp = Rc::clone(&trigger_profile);
        home_user_entry.connect_activate(move |e| tp(e.text().to_string()));
    }
    {
        let e = f_entry.clone();
        let tp = Rc::clone(&trigger_profile);
        f_load.connect_clicked(move |_| tp(e.text().to_string()));
    }
    {
        let tp = Rc::clone(&trigger_profile);
        f_entry.connect_activate(move |e| tp(e.text().to_string()));
    }

    let trigger_skin_preview = {
        let tx = tx.clone();
        let state = Rc::clone(&state);
        Rc::new(move |friend: FriendEntry| {
            let (req_id, cache_dir) = {
                let mut st = state.borrow_mut();
                st.skin_req_id = st.skin_req_id.wrapping_add(1);
                (st.skin_req_id, st.paths.avatar_cache_dir.clone())
            };
            let tx = tx.clone();
            thread::spawn(move || {
                let res = roblox::fetch_user_skin(friend.id, &cache_dir)
                    .map(|p| (format!("{} (@{})", friend.display_name, friend.name), p));
                let _ = tx.send(BgEvent::SkinPreview(req_id, res));
            });
        })
    };

    // ================= FIXES PAGE =================
    let (fixes_scroll, fixes_box) = make_scroll_page();
    let presets_card = make_card();
    presets_card.append(&lbl("GPU, RENDERER & CROSS-DISTRO PRESETS", &["lyra-kpi-label"]));
    presets_card.append(&lbl(
        "Every preset saves backups automatically and preserves Discord IPC.",
        &["lyra-muted"],
    ));
    let presets_list = GBox::new(Orientation::Vertical, 8);
    presets_card.append(&presets_list);
    fixes_box.append(&presets_card);

    let safety_card = make_card();
    safety_card.append(&lbl("OVERRIDE ROLLBACK & CACHE", &["lyra-kpi-label"]));
    let safety_row = GBox::new(Orientation::Horizontal, 8);
    let undo_btn = Button::with_label("Undo Override");
    undo_btn.add_css_class("lyra-ghost-btn");
    let clear_env_btn = Button::with_label("Clear Envs");
    clear_env_btn.add_css_class("lyra-ghost-btn");
    let clear_cache_fixes = Button::with_label("Clear Shaders");
    clear_cache_fixes.add_css_class("lyra-ghost-btn");
    let clear_ui_cache_btn = Button::with_label("Clear UI Cache");
    clear_ui_cache_btn.add_css_class("lyra-ghost-btn");
    clear_ui_cache_btn.set_tooltip_text(Some("Clear bloated rbx-storage & flag cache (keeps cookies and Vulkan shaders)."));
    let reset_all_btn = Button::with_label("Reset Overrides");
    reset_all_btn.add_css_class("lyra-danger-btn");
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        undo_btn.connect_clicked(move |_| match core::restore_last_override_backup(&st.borrow().paths) {
            Ok(p) => {
                sb(
                    &format!("Restored {}", p.file_name().unwrap_or_default().to_string_lossy()),
                    None,
                    false,
                );
                tr();
            }
            Err(e) => sb(&format!("Undo failed: {e}"), None, true),
        });
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        clear_env_btn.connect_clicked(move |_| {
            match core::clear_lyra_env_overrides(&st.borrow().paths, &RealRunner) {
                Ok(_) => {
                    sb("Cleared Lyra-managed env vars.", None, false);
                    tr();
                }
                Err(e) => sb(&format!("Clear failed: {e}"), None, true),
            }
        });
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        clear_cache_fixes.connect_clicked(move |_| {
            let removed = core::clear_shader_caches(&st.borrow().paths);
            sb(&format!("Cleared {} shader cache file(s).", removed.len()), None, false);
            tr();
        });
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        reset_all_btn.connect_clicked(move |_| {
            match core::reset_all_overrides(&st.borrow().paths, &RealRunner) {
                Ok(_) => {
                    sb("Reset all Flatpak overrides (backup saved).", None, false);
                    tr();
                }
                Err(e) => sb(&format!("Reset failed: {e}"), None, true),
            }
        });
    }
    {
        let st = Rc::clone(&state);
        let tx = tx.clone();
        let btn_c = clear_ui_cache_btn.clone();
        clear_ui_cache_btn.connect_clicked(move |_| {
            let paths = st.borrow().paths.clone();
            btn_c.set_sensitive(false);
            let tx = tx.clone();
            thread::spawn(move || {
                let res = core::clear_ui_asset_cache(&paths, &RealRunner);
                let _ = tx.send(BgEvent::CacheCleared(res));
            });
        });
    }
    safety_row.append(&undo_btn);
    safety_row.append(&clear_env_btn);
    safety_row.append(&clear_cache_fixes);
    safety_row.append(&clear_ui_cache_btn);
    safety_row.append(&reset_all_btn);
    safety_card.append(&safety_row);
    fixes_box.append(&safety_card);
    pages.add_named(&fixes_scroll, Some("fixes"));

    // ================= SETTINGS PAGE =================
    let (settings_scroll, settings_box) = make_scroll_page();
    let s_card = make_card();
    s_card.append(&lbl("SOBER CONFIG & FRAMERATE CAP", &["lyra-kpi-label"]));

    let fps_row = GBox::new(Orientation::Horizontal, 10);
    let fps_txt = GBox::new(Orientation::Vertical, 1);
    fps_txt.set_hexpand(true);
    fps_txt.append(&lbl("Framerate Cap", &[]));
    let fps_sub = lbl("Default (-1) caps at 60 FPS; match your monitor Hz.", &["lyra-muted"]);
    fps_txt.append(&fps_sub);
    let fps_labels: Vec<&str> = FPS_CAP_CHOICES.iter().map(|(_, l)| *l).collect();
    let fps_dd = DropDown::new(Some(StringList::new(&fps_labels)), gtk4::Expression::NONE);
    fps_dd.set_valign(Align::Center);
    fps_row.append(&fps_txt);
    fps_row.append(&fps_dd);
    s_card.append(&fps_row);

    let rm_row = GBox::new(Orientation::Horizontal, 12);
    let rm_txt = GBox::new(Orientation::Vertical, 1);
    rm_txt.set_hexpand(true);
    rm_txt.append(&lbl("Reduced Motion (UI)", &[]));
    let rm_sub = lbl("Cuts Roblox menu/Home animations to prevent UI lag.", &["lyra-muted"]);
    rm_txt.append(&rm_sub);
    let rm_sw = Switch::new();
    rm_sw.set_valign(Align::Center);
    rm_row.append(&rm_txt);
    rm_row.append(&rm_sw);
    s_card.append(&rm_row);

    {
        let st = Rc::clone(&state);
        let sync_flag = Rc::clone(&syncing_settings);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        rm_sw.connect_state_set(move |_w, active| {
            if sync_flag.get() {
                return glib::Propagation::Proceed;
            }
            let paths = st.borrow().paths.clone();
            match core::patch_roblox_xml_bool(&paths.basic_settings, "ReducedMotion", active, &paths, &RealRunner) {
                Ok(_) => sb(&format!("ReducedMotion set to {active}."), None, false),
                Err(e) => sb(&format!("ReducedMotion error: {e}"), None, true),
            }
            tr();
            glib::Propagation::Proceed
        });
    }

    {
        let st = Rc::clone(&state);
        let sync_flag = Rc::clone(&syncing_settings);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        let opts = Rc::clone(&fps_options);
        fps_dd.connect_selected_notify(move |w| {
            if sync_flag.get() {
                return;
            }
            let idx = w.selected() as usize;
            let choice = opts.borrow().get(idx).cloned();
            if let Some((cap, label)) = choice {
                let paths = st.borrow().paths.clone();
                match core::patch_roblox_xml_int(&paths.basic_settings, "FramerateCap", cap, &paths, &RealRunner) {
                    Ok(_) => sb(&format!("FramerateCap set to {label}."), None, false),
                    Err(e) => sb(&format!("FramerateCap error: {e}"), None, true),
                }
                tr();
            }
        });
    }

    let opt_row = GBox::new(Orientation::Horizontal, 10);
    opt_row.append(&lbl("Graphics Optimization Mode", &[]));
    let opt_sp = GBox::new(Orientation::Horizontal, 0);
    opt_sp.set_hexpand(true);
    opt_row.append(&opt_sp);
    let opt_dd = DropDown::new(Some(StringList::new(OPT_MODES)), gtk4::Expression::NONE);
    opt_row.append(&opt_dd);
    s_card.append(&opt_row);

    let touch_row = GBox::new(Orientation::Horizontal, 10);
    touch_row.append(&lbl("Touch Mode", &[]));
    let t_sp = GBox::new(Orientation::Horizontal, 0);
    t_sp.set_hexpand(true);
    touch_row.append(&t_sp);
    let touch_dd = DropDown::new(Some(StringList::new(TOUCH_MODES)), gtk4::Expression::NONE);
    touch_row.append(&touch_dd);
    s_card.append(&touch_row);

    let switches: Rc<RefCell<Vec<(String, Switch)>>> = Rc::new(RefCell::new(Vec::new()));
    for (key, title, sub) in [
        ("use_opengl", "OpenGL ES Fallback", "Workaround for broken Vulkan VRAM allocators / OOM."),
        ("enable_gamemode", "Enable GameMode", "Requires gamemoded installed on the host."),
        ("enable_hidpi", "HiDPI Scaling", "Disable for higher FPS on high-res screens."),
        ("close_on_leave", "Close on Leave", "Exit Sober when leaving an experience (avoids #798 Home freeze)."),
        ("enable_mobile_home_screen", "Mobile Home Screen", "Lighter Home UI; skips desktop VideoFrame previews."),
        ("discord_rpc_enabled", "Discord Rich Presence", "Show active game status in Discord."),
        ("allow_gamepad_permission", "Allow Gamepad", "Enable controller / Steam Deck input."),
        ("server_location_indicator_enabled", "Server Location Indicator", "Show connected server region."),
        ("use_console_experience", "Console Experience", "TV/controller layout."),
    ] {
        let row = GBox::new(Orientation::Horizontal, 12);
        let text_col = GBox::new(Orientation::Vertical, 1);
        text_col.set_hexpand(true);
        text_col.append(&lbl(title, &[]));
        text_col.append(&lbl(sub, &["lyra-muted"]));
        let sw = Switch::new();
        sw.set_valign(Align::Center);
        let k = key.to_string();
        let st = Rc::clone(&state);
        let sync_flag = Rc::clone(&syncing_settings);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        sw.connect_state_set(move |_w, active| {
            if sync_flag.get() {
                return glib::Propagation::Proceed;
            }
            let paths = st.borrow().paths.clone();
            let mut m = Map::new();
            m.insert(k.clone(), Value::Bool(active));
            match core::patch_sober_config(&m, &paths) {
                Ok(_) => sb(&format!("Updated {k}={active}"), None, false),
                Err(e) => sb(&format!("Config error: {e}"), None, true),
            }
            // Always refresh so any failed write reverts the visible control state.
            tr();
            glib::Propagation::Proceed
        });
        switches.borrow_mut().push((key.to_string(), sw.clone()));
        row.append(&text_col);
        row.append(&sw);
        s_card.append(&row);
    }

    for (dd, key, choices) in [
        (opt_dd.clone(), "graphics_optimization_mode", OPT_MODES),
        (touch_dd.clone(), "touch_mode", TOUCH_MODES),
    ] {
        let st = Rc::clone(&state);
        let sync_flag = Rc::clone(&syncing_settings);
        let sb = Rc::clone(&show_toast);
        let tr = Rc::clone(&trigger_refresh);
        dd.connect_selected_notify(move |w| {
            if sync_flag.get() {
                return;
            }
            let paths = st.borrow().paths.clone();
            let idx = w.selected() as usize;
            if let Some(&choice) = choices.get(idx) {
                let mut m = Map::new();
                m.insert(key.to_string(), Value::String(choice.to_string()));
                match core::patch_sober_config(&m, &paths) {
                    Ok(_) => sb(&format!("Updated {key}={choice}"), None, false),
                    Err(e) => sb(&format!("Config error: {e}"), None, true),
                }
                tr();
            }
        });
    }
    settings_box.append(&s_card);

    let lyra_card = make_card();
    lyra_card.append(&lbl("LYRA LAUNCHER", &["lyra-kpi-label"]));
    let intro_row = GBox::new(Orientation::Horizontal, 12);
    let intro_txt = GBox::new(Orientation::Vertical, 1);
    intro_txt.set_hexpand(true);
    intro_txt.append(&lbl("Skip Startup Animation", &[]));
    intro_txt.append(&lbl("Open directly on the last active tab.", &["lyra-muted"]));
    let intro_sw = Switch::new();
    intro_sw.set_active(skip_intro);
    intro_sw.set_valign(Align::Center);
    {
        let st = Rc::clone(&state);
        intro_sw.connect_state_set(move |_w, active| {
            let mut st_b = st.borrow_mut();
            st_b.prefs.skip_intro = active;
            let _ = st_b.prefs.save(&st_b.paths);
            glib::Propagation::Proceed
        });
    }
    intro_row.append(&intro_txt);
    intro_row.append(&intro_sw);
    lyra_card.append(&intro_row);

    let brand_row_btns = GBox::new(Orientation::Horizontal, 8);
    let install_btn = Button::with_label("Reinstall App Menu Entry & Icon");
    install_btn.add_css_class("lyra-ghost-btn");
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        install_btn.connect_clicked(move |_| {
            let exe = env::current_exe().unwrap_or_else(|_| StdPath::new("lyra-launcher").to_path_buf());
            match core::install_desktop_branding(&st.borrow().paths, &exe) {
                Ok(dest) => sb(&format!("Installed {}", dest.display()), None, false),
                Err(e) => sb(&format!("Install failed: {e}"), None, true),
            }
        });
    }
    brand_row_btns.append(&install_btn);
    lyra_card.append(&brand_row_btns);
    let about_lbl = lbl(
        "Native Rust launcher & optimizer wrapping org.vinegarhq.Sober (closed-source proprietary runtime).",
        &["lyra-muted"],
    );
    about_lbl.set_wrap(true);
    lyra_card.append(&about_lbl);
    settings_box.append(&lyra_card);
    pages.add_named(&settings_scroll, Some("settings"));

    // ================= DIAGNOSTICS PAGE =================
    let diag_box = GBox::new(Orientation::Vertical, 10);
    diag_box.set_margin_top(16);
    diag_box.set_margin_bottom(18);
    diag_box.set_margin_start(18);
    diag_box.set_margin_end(20);
    let diag_btns = GBox::new(Orientation::Horizontal, 8);
    let copy_btn = make_btn("copy", "Copy", "#CBD5E1", "lyra-ghost-btn");
    let save_btn = make_btn("save", "Save Report", "#CBD5E1", "lyra-ghost-btn");
    let logs_btn = make_btn("folder", "Open Logs", "#CBD5E1", "lyra-ghost-btn");
    diag_btns.append(&copy_btn);
    diag_btns.append(&save_btn);
    diag_btns.append(&logs_btn);
    diag_box.append(&diag_btns);

    let report_scroll = ScrolledWindow::new();
    report_scroll.set_policy(PolicyType::Automatic, PolicyType::Automatic);
    report_scroll.set_vexpand(true);
    let report_view = TextView::new();
    report_view.set_editable(false);
    report_view.set_monospace(true);
    report_view.set_wrap_mode(WrapMode::WordChar);
    report_view.add_css_class("lyra-report");
    report_scroll.set_child(Some(&report_view));
    diag_box.append(&report_scroll);
    pages.add_named(&diag_box, Some("diagnostics"));

    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        copy_btn.connect_clicked(move |_| {
            if let Some(ref d) = st.borrow().diag
                && let Some(disp) = gdk::Display::default()
            {
                disp.clipboard().set_text(&core::build_diagnostics_report(d));
                sb("Report copied (cookies/tokens never read).", None, false);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        save_btn.connect_clicked(move |_| {
            let st_b = st.borrow();
            if let Some(ref d) = st_b.diag {
                let dest = st_b.paths.lyra_data_dir.join("diagnostics-report.md");
                if let Some(parent) = dest.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                match fs::write(&dest, core::build_diagnostics_report(d)) {
                    Ok(_) => sb(&format!("Saved {}", dest.display()), None, false),
                    Err(e) => sb(&format!("Save failed: {e}"), None, true),
                }
            }
        });
    }
    {
        let st = Rc::clone(&state);
        let sb = Rc::clone(&show_toast);
        logs_btn.connect_clicked(move |_| {
            let dir = st.borrow().paths.logs_dir.clone();
            if let Err(e) = core::open_path_in_desktop(&dir) {
                sb(&format!("Open failed: {e}"), None, true);
            }
        });
    }

    // Friends renderer with clean empty states & game icons
    let render_friends = {
        let state = Rc::clone(&state);
        let home_friends_list = home_friends_list.clone();
        let friends_flow = friends_flow.clone();
        let hf_mode_lbl = hf_mode_lbl.clone();
        let f_note = f_note.clone();
        let tsp = Rc::clone(&trigger_skin_preview);
        let pages_c = pages.clone();
        let nb_weak = Rc::downgrade(&nav_buttons);
        Rc::new(move || {
            clear_box(&home_friends_list);
            while let Some(child) = friends_flow.first_child() {
                friends_flow.remove(&child);
            }
            let st = state.borrow();
            let Some(ref prof) = st.profile else {
                hf_mode_lbl.set_text("Not loaded");
                let eh = lbl("Enter a Roblox username on the left to load your avatar & friends.", &["lyra-muted"]);
                eh.set_wrap(true);
                home_friends_list.append(&eh);
                friends_flow.insert(&lbl("Enter a Roblox username above to load friends.", &["lyra-muted"]), -1);
                return;
            };
            let active_count = prof
                .friends
                .iter()
                .filter(|f| matches!(f.presence.as_str(), "in_game" | "online" | "in_studio"))
                .count();
            hf_mode_lbl.set_text(&if prof.presence_authenticated {
                format!("{active_count} active")
            } else if prof.friends.is_empty() {
                "Public avatar".into()
            } else {
                format!("{} friends", prof.friends.len())
            });
            f_note.set_text(&prof.note);

            let shown: Vec<FriendEntry> = prof
                .friends
                .iter()
                .filter(|f| {
                    !st.active_only_friends
                        || matches!(f.presence.as_str(), "in_game" | "online" | "in_studio")
                })
                .cloned()
                .collect();
            drop(st);

            if shown.is_empty() {
                let msg = lbl(
                    "Export LYRA_ROBLOSECURITY in your shell to show friends & live status (Roblox blocks unauthenticated /friends lookups).",
                    &["lyra-muted"],
                );
                msg.set_wrap(true);
                home_friends_list.append(&msg);
                let gmsg = lbl("No friends loaded in public mode.", &["lyra-muted"]);
                friends_flow.insert(&gmsg, -1);
                return;
            }

            for friend in shown.iter().take(4) {
                let row = GBox::new(Orientation::Horizontal, 10);
                row.add_css_class("lyra-card-tight");
                let av = Picture::new();
                av.set_size_request(36, 36);
                av.set_can_shrink(true);
                if let Some(ref p) = friend.avatar_path
                    && let Some(tex) = load_texture(p)
                {
                    av.set_paintable(Some(&tex));
                } else {
                    av.set_paintable(icons::picture_from_svg(core::LYRA_ICON_SVG, 34).paintable().as_ref());
                }
                row.append(&av);

                let (status_txt, dot_cls, pill_cls) = presence_meta(&friend.presence);
                let col = GBox::new(Orientation::Vertical, 1);
                col.set_hexpand(true);
                col.append(&lbl(&friend.display_name, &[]));
                let sub = friend.last_location.as_deref().unwrap_or(&friend.name);
                let st_l = lbl(&format!("● {status_txt} · {sub}"), &[dot_cls]);
                st_l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                col.append(&st_l);
                row.append(&col);

                if let Some(ref gicon) = friend.game_icon_path
                    && let Some(tex) = load_texture(gicon)
                {
                    let gi = Picture::new();
                    gi.set_size_request(28, 28);
                    gi.set_can_shrink(true);
                    gi.set_paintable(Some(&tex));
                    row.append(&gi);
                }

                let prev_btn = Button::with_label("Skin");
                prev_btn.add_css_class("lyra-ghost-btn");
                prev_btn.add_css_class(pill_cls);
                let fr = friend.clone();
                let tsp_c = Rc::clone(&tsp);
                prev_btn.connect_clicked(move |_| tsp_c(fr.clone()));
                row.append(&prev_btn);
                home_friends_list.append(&row);
            }

            for friend in &shown {
                let card = GBox::new(Orientation::Vertical, 8);
                card.add_css_class("lyra-card-tight");
                card.set_width_request(224);
                let top = GBox::new(Orientation::Horizontal, 10);
                let av = Picture::new();
                av.set_size_request(48, 48);
                av.set_can_shrink(true);
                if let Some(ref p) = friend.avatar_path
                    && let Some(tex) = load_texture(p)
                {
                    av.set_paintable(Some(&tex));
                } else {
                    av.set_paintable(icons::picture_from_svg(core::LYRA_ICON_SVG, 44).paintable().as_ref());
                }
                top.append(&av);
                let col = GBox::new(Orientation::Vertical, 2);
                col.set_hexpand(true);
                col.append(&lbl(&friend.display_name, &[]));
                col.append(&lbl(&format!("@{}", friend.name), &["lyra-muted"]));
                let (status_txt, _, pill_cls) = presence_meta(&friend.presence);
                col.append(&lbl(status_txt, &["lyra-pill", pill_cls]));
                top.append(&col);
                card.append(&top);

                if friend.last_location.is_some() || friend.game_icon_path.is_some() {
                    let gr = GBox::new(Orientation::Horizontal, 8);
                    if let Some(ref gicon) = friend.game_icon_path
                        && let Some(tex) = load_texture(gicon)
                    {
                        let gi = Picture::new();
                        gi.set_size_request(30, 30);
                        gi.set_can_shrink(true);
                        gi.set_paintable(Some(&tex));
                        gr.append(&gi);
                    }
                    if let Some(ref loc) = friend.last_location {
                        let l = lbl(loc, &["lyra-muted"]);
                        l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        gr.append(&l);
                    }
                    card.append(&gr);
                }

                let btn = Button::with_label("Preview Skin");
                btn.add_css_class("lyra-ghost-btn");
                let fr = friend.clone();
                let tsp_c = Rc::clone(&tsp);
                let p_c = pages_c.clone();
                let nb_w = nb_weak.clone();
                let st_nav = Rc::clone(&state);
                btn.connect_clicked(move |_| {
                    tsp_c(fr.clone());
                    p_c.set_visible_child_name("home");
                    if let Some(nb) = nb_w.upgrade() {
                        set_nav_active(&nb.borrow(), "home");
                    }
                    let mut st = st_nav.borrow_mut();
                    st.prefs.last_tab = Some("home".into());
                    let _ = st.prefs.save(&st.paths);
                });
                card.append(&btn);
                friends_flow.insert(&card, -1);
            }
        })
    };
    render_friends();

    {
        let st = Rc::clone(&state);
        let rf = Rc::clone(&render_friends);
        f_filter.connect_clicked(move |b| {
            let active_only = {
                let mut s = st.borrow_mut();
                s.active_only_friends = !s.active_only_friends;
                s.active_only_friends
            };
            b.set_label(if active_only { "Active Only" } else { "All Friends" });
            rf();
        });
    }

    // Background event loop
    let rf_poll = Rc::clone(&render_friends);
    let ta_poll = Rc::clone(&trigger_apply);
    let tl_poll = Rc::clone(&trigger_launch);
    let tr_poll = Rc::clone(&trigger_refresh);
    let sb_poll = Rc::clone(&show_toast);
    let st_poll = Rc::clone(&state);
    let fps_opts_poll = Rc::clone(&fps_options);
    glib::timeout_add_local(Duration::from_millis(30), move || {
        while let Ok(ev) = rx.try_recv() {
            match ev {
                BgEvent::Diagnostics(d) => {
                    let diag = *d;
                    let is_launching = st_poll.borrow().launching;
                    let is_running = diag.sober_running || is_launching;
                    let sober_ver = diag.flatpak.sober_version.as_deref().unwrap_or("missing");
                    sb_sober_lbl.set_text(&format!("Sober {sober_ver}"));
                    for c in ["lyra-status-dot-online", "lyra-status-dot-game", "lyra-status-dot-studio"] {
                        sb_dot.remove_css_class(c);
                    }
                    sb_dot.add_css_class(if is_running {
                        "lyra-status-dot-game"
                    } else if diag.flatpak.sober_installed {
                        "lyra-status-dot-online"
                    } else {
                        "lyra-status-dot-studio"
                    });

                    let short_gpus = diag
                        .gpu
                        .vulkan_devices
                        .iter()
                        .map(|g| short_gpu_name(&g.device_name))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    sb_gpu_lbl.set_text(if short_gpus.is_empty() { "No Vulkan GPU" } else { &short_gpus });

                    hero_os_pill.set_text(&format!("{} · {}", diag.os.pretty_name, diag.os.session_type));
                    let rend = diag.logs.last_renderer.as_deref().unwrap_or("unknown");
                    hero_rend_pill.set_text(rend);
                    hero_run_pill.set_text(if is_running { "Running" } else { "Ready" });
                    stop_btn.set_visible(is_running);

                    let sess_txt = diag
                        .logs
                        .last_session_secs
                        .map(|s| format!("Last run {s}s"))
                        .unwrap_or_else(|| "Ready to launch".into());
                    let vram_inline = diag
                        .logs
                        .vram_cap_mb
                        .map(|m| format!("{m} MB VRAM"))
                        .unwrap_or_else(|| "VRAM n/a".into());
                    hero_sub.set_text(&format!("{sess_txt}  ·  {vram_inline}  ·  {short_gpus}"));

                    // KPI 1: Display -> GPU
                    let prim = diag
                        .displays
                        .iter()
                        .find(|x| x.primary)
                        .or_else(|| diag.displays.first());
                    let primary_hz = prim.map(|p| p.refresh_hz).unwrap_or(60.0);
                    if let Some(p) = prim {
                        kpi_disp_val.set_text(&format!("{} · {:.0} Hz", p.name, p.refresh_hz));
                        let drv = p.drm_driver.as_deref().unwrap_or("unknown");
                        let mismatched = diag.findings.iter().any(|f| f.code == "display_gpu_mismatch");
                        kpi_disp_sub.set_text(&format!(
                            "Driver: {drv}{}",
                            if mismatched { " (mismatch!)" } else { " (matched)" }
                        ));
                        set_meter(&kpi_disp_bar, 1.0, if mismatched { "lyra-meter-warn" } else { "lyra-meter-ok" });
                    } else {
                        kpi_disp_val.set_text(&format!("{} GPU(s)", diag.gpu.vulkan_devices.len()));
                        kpi_disp_sub.set_text(&short_gpus);
                        set_meter(&kpi_disp_bar, 0.7, "");
                    }

                    // KPI 2: VRAM & shaders
                    if let Some(vram) = diag.logs.vram_cap_mb {
                        kpi_vram_val.set_text(&format!("{vram} MB"));
                        let frac = (vram as f64 / 4096.0).clamp(0.08, 1.0);
                        let variant = if vram <= 128 { "lyra-meter-err" } else { "" };
                        set_meter(&kpi_vram_bar, frac, variant);
                    } else {
                        kpi_vram_val.set_text("n/a");
                        set_meter(&kpi_vram_bar, 0.0, "");
                    }
                    kpi_vram_sub.set_text(&format!(
                        "{} shader · {} alloc warns",
                        diag.logs.shader_error_hits, diag.logs.broken_vulkan_allocator_hits
                    ));

                    // KPI 3: Runtime match
                    let nv_ok = !diag.gpu.has_nvidia
                        || diag
                            .gpu
                            .nvidia_host_driver
                            .as_ref()
                            .is_some_and(|h| diag.flatpak.nvidia_runtimes.contains(h));
                    kpi_rt_val.set_text(if nv_ok { "Matched" } else { "Mismatch" });
                    set_meter(&kpi_rt_bar, if nv_ok { 1.0 } else { 0.35 }, if nv_ok { "lyra-meter-ok" } else { "lyra-meter-err" });
                    kpi_rt_sub.set_text(&format!(
                        "NVIDIA {} · GM {}",
                        diag.gpu.nvidia_host_driver.as_deref().unwrap_or("n/a"),
                        if diag.tools.gamemoded { "on" } else { "off" }
                    ));

                    // KPI 4: Framerate cap vs Hz
                    match diag.framerate_cap {
                        Some(-1) => {
                            kpi_fps_val.set_text("60 FPS");
                            kpi_fps_sub.set_text(&format!("Default (-1) / {:.0} Hz", primary_hz));
                            set_meter(&kpi_fps_bar, 60.0 / primary_hz.max(60.0), "lyra-meter-warn");
                        }
                        Some(v) => {
                            kpi_fps_val.set_text(&format!("{v} FPS"));
                            kpi_fps_sub.set_text(&format!("Target / {:.0} Hz display", primary_hz));
                            set_meter(&kpi_fps_bar, v as f64 / primary_hz.max(60.0), "lyra-meter-ok");
                        }
                        None => {
                            kpi_fps_val.set_text("n/a");
                            kpi_fps_sub.set_text("Launch Sober once");
                            set_meter(&kpi_fps_bar, 0.0, "");
                        }
                    }

                    // Priority findings (top 3 on Home for clean breathing room)
                    clear_box(&home_issues_box);
                    for f in diag.findings.iter().take(3) {
                        let row = GBox::new(Orientation::Horizontal, 10);
                        row.add_css_class("lyra-card-tight");
                        let pill = lbl(&f.severity.to_ascii_uppercase(), &["lyra-pill", sev_pill_class(&f.severity)]);
                        pill.set_valign(Align::Center);
                        row.append(&pill);
                        let col = GBox::new(Orientation::Vertical, 1);
                        col.set_hexpand(true);
                        let t = lbl(&f.title, &[]);
                        t.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        col.append(&t);
                        let det = lbl(&f.detail, &["lyra-muted"]);
                        det.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        det.set_tooltip_text(Some(&f.detail));
                        col.append(&det);
                        row.append(&col);
                        if let Some(ref pid) = f.fix_preset {
                            let b = Button::with_label("Fix");
                            b.set_tooltip_text(Some(&format!("Apply {pid}")));
                            b.add_css_class("lyra-ghost-btn");
                            b.set_valign(Align::Center);
                            let ta = Rc::clone(&ta_poll);
                            let pid_c = pid.clone();
                            b.connect_clicked(move |_| ta(&pid_c));
                            row.append(&b);
                        }
                        home_issues_box.append(&row);
                    }

                    // Presets list
                    clear_box(&presets_list);
                    for p in core::get_presets(&diag) {
                        let row = GBox::new(Orientation::Horizontal, 12);
                        row.add_css_class("lyra-card-tight");
                        let col = GBox::new(Orientation::Vertical, 2);
                        col.set_hexpand(true);
                        let hdr = GBox::new(Orientation::Horizontal, 8);
                        hdr.append(&lbl(&p.category, &["lyra-pill"]));
                        hdr.append(&lbl(&p.title, &[]));
                        col.append(&hdr);
                        let sub = lbl(
                            if p.available { &p.summary } else { &p.unavailable_reason },
                            &["lyra-muted"],
                        );
                        sub.set_wrap(true);
                        col.append(&sub);
                        row.append(&col);
                        if p.available && p.ephemeral_ok {
                            let tb = Button::with_label("Test Once");
                            tb.add_css_class("lyra-ghost-btn");
                            tb.set_valign(Align::Center);
                            let tl = Rc::clone(&tl_poll);
                            let pid_c = p.id.clone();
                            tb.connect_clicked(move |_| tl(Some(pid_c.clone())));
                            row.append(&tb);
                        }
                        let ab = Button::with_label("Apply");
                        ab.add_css_class("lyra-ghost-btn");
                        ab.set_valign(Align::Center);
                        ab.set_sensitive(p.available);
                        let ta = Rc::clone(&ta_poll);
                        let pid_c = p.id.clone();
                        ab.connect_clicked(move |_| ta(&pid_c));
                        row.append(&ab);
                        presets_list.append(&row);
                    }

                    // Sync Settings widgets safely (dynamic custom FPS cap item prevents false Default!)
                    syncing_settings.set(true);
                    let mut opts_vec: Vec<(i64, String)> = FPS_CAP_CHOICES
                        .iter()
                        .map(|(v, l)| (*v, (*l).to_string()))
                        .collect();
                    let selected_fps_idx = if let Some(cap) = diag.framerate_cap {
                        if let Some(pos) = opts_vec.iter().position(|(v, _)| *v == cap) {
                            pos
                        } else {
                            opts_vec.push((cap, format!("Current ({cap} FPS)")));
                            opts_vec.len() - 1
                        }
                    } else {
                        0
                    };
                    let str_refs: Vec<&str> = opts_vec.iter().map(|(_, s)| s.as_str()).collect();
                    fps_dd.set_model(Some(&StringList::new(&str_refs)));
                    fps_dd.set_selected(selected_fps_idx as u32);
                    *fps_opts_poll.borrow_mut() = opts_vec;

                    fps_dd.set_sensitive(diag.framerate_cap.is_some() && !diag.sober_running);
                    fps_sub.set_text(if diag.sober_running {
                        "Close Sober to edit FramerateCap."
                    } else if diag.framerate_cap.is_none() {
                        "Launch Sober once to generate GlobalBasicSettings_13.xml."
                    } else {
                        "Default (-1) caps at 60 FPS; match your monitor Hz."
                    });
                    rm_sw.set_active(diag.reduced_motion.unwrap_or(false));
                    rm_sw.set_sensitive(diag.reduced_motion.is_some() && !diag.sober_running);
                    rm_sub.set_text(if diag.sober_running {
                        "Close Sober to edit ReducedMotion."
                    } else if diag.reduced_motion.is_none() {
                        "Launch Sober once to generate GlobalBasicSettings_13.xml."
                    } else {
                        "Cuts Roblox menu/Home animations to prevent UI lag."
                    });
                    for (k, sw) in switches.borrow().iter() {
                        sw.set_active(diag.config.get(k).and_then(Value::as_bool).unwrap_or(false));
                    }
                    let opt = diag
                        .config
                        .get("graphics_optimization_mode")
                        .and_then(Value::as_str)
                        .unwrap_or("balanced");
                    opt_dd.set_selected(OPT_MODES.iter().position(|x| *x == opt).unwrap_or(1) as u32);
                    let touch = diag
                        .config
                        .get("touch_mode")
                        .and_then(Value::as_str)
                        .unwrap_or("off");
                    touch_dd.set_selected(TOUCH_MODES.iter().position(|x| *x == touch).unwrap_or(0) as u32);
                    syncing_settings.set(false);

                    play_btn.set_sensitive(diag.flatpak.sober_installed && !is_launching);
                    report_view.buffer().set_text(&core::build_diagnostics_report(&diag));
                    st_poll.borrow_mut().diag = Some(diag);
                }
                BgEvent::Profile(req_id, res) => {
                    if st_poll.borrow().profile_req_id != req_id {
                        continue;
                    }
                    match res {
                        Ok(bundle) => {
                            skin_name_lbl.set_text(&bundle.user.display_name);
                            skin_sub_lbl.set_text(&format!("@{} · ID {}", bundle.user.name, bundle.user.id));
                            if let Some(ref path) = bundle.user.avatar_path
                                && let Some(tex) = load_texture(path)
                            {
                                skin_pic.set_paintable(Some(&tex));
                            }
                            {
                                let mut st = st_poll.borrow_mut();
                                st.prefs.last_display_name = Some(bundle.user.display_name.clone());
                                st.prefs.last_avatar_path = bundle.user.avatar_path.clone();
                                let _ = st.prefs.save(&st.paths);
                                st.profile = Some(bundle.clone());
                            }
                            // Only toast on auth errors or first load — keep Home calm
                            if bundle.presence_authenticated || !bundle.friends.is_empty() {
                                sb_poll(&bundle.note, None, false);
                            }
                            rf_poll();
                        }
                        Err(err) => {
                            sb_poll(&format!("Roblox lookup failed: {err}"), None, true);
                        }
                    }
                }
                BgEvent::SkinPreview(req_id, res) => {
                    if st_poll.borrow().skin_req_id != req_id {
                        continue;
                    }
                    match res {
                        Ok((name, path)) => {
                            skin_name_lbl.set_text(&name);
                            skin_sub_lbl.set_text("Previewing friend skin");
                            if let Some(tex) = load_texture(&path) {
                                skin_pic.set_paintable(Some(&tex));
                            }
                        }
                        Err(e) => sb_poll(&format!("Skin preview failed: {e}"), None, true),
                    }
                }
                BgEvent::LaunchDone(res) => {
                    let can_play = {
                        let mut st = st_poll.borrow_mut();
                        st.launching = false;
                        st.diag.as_ref().is_some_and(|d| d.flatpak.sober_installed)
                    };
                    play_btn.set_sensitive(can_play);
                    stop_btn.set_visible(false);
                    hero_run_pill.set_text("Ready");
                    match res {
                        Ok(r) => {
                            if r.returncode != 0 || !r.new_warnings.is_empty() {
                                let extra = if r.new_warnings.is_empty() {
                                    String::new()
                                } else {
                                    format!(" {}", r.new_warnings.join(" "))
                                };
                                sb_poll(
                                    &format!("Sober exited ({}).{extra}", r.returncode),
                                    r.recommended_preset,
                                    true,
                                );
                            } else {
                                sb_poll("Sober closed cleanly.", None, false);
                            }
                        }
                        Err(err) => sb_poll(&format!("Launch error: {err}"), None, true),
                    }
                    tr_poll();
                }
                BgEvent::CacheCleared(res) => {
                    clear_ui_cache_btn.set_sensitive(true);
                    match res {
                        Ok((removed, bytes)) => {
                            let mb = bytes as f64 / (1024.0 * 1024.0);
                            sb_poll(
                                &format!("Cleared {removed} UI/asset cache item(s) ({mb:.1} MB)."),
                                None,
                                false,
                            );
                        }
                        Err(e) => sb_poll(&format!("Cache clear failed: {e}"), None, true),
                    }
                    tr_poll();
                }
            }
        }
        glib::ControlFlow::Continue
    });

    pages.set_visible_child_name(&initial_tab);
    root_stack.set_visible_child_name(if skip_intro { "app" } else { "splash" });
    if !skip_intro {
        let _ = splash_area.grab_focus();
    }
    win.present();
    trigger_refresh();
    if !initial_username.trim().is_empty() {
        trigger_profile(initial_username);
    }
}
