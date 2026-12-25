use gtk4::cairo::{Context, LineCap, RadialGradient};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{DrawingArea, EventControllerKey, GestureClick};
use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Instant;

const SPLASH_DURATION: f64 = 1.8;

// Normalized Lyra constellation coordinates around emblem center.
const STARS: &[(f64, f64, f64)] = &[
    (0.00, -0.78, 3.8),  // Vega
    (-0.36, -0.58, 2.2), // epsilon
    (-0.18, -0.10, 2.7), // zeta
    (0.32, 0.06, 2.9),   // beta (Sheliak)
    (0.14, 0.68, 2.7),   // gamma (Sulafat)
    (-0.34, 0.50, 2.4),  // delta
];

const EDGES: &[(usize, usize)] = &[(1, 0), (0, 2), (2, 3), (3, 4), (4, 5), (5, 2)];

fn ease_out_cubic(t: f64) -> f64 {
    let x = t.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

fn hash01(seed: u32) -> f64 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x as f64) / (u32::MAX as f64)
}

fn draw_tracked_text(cr: &Context, text: &str, cx: f64, baseline_y: f64, tracking: f64) {
    let mut total_w = 0.0;
    let chars: Vec<String> = text.chars().map(|c| c.to_string()).collect();
    let mut advances = Vec::with_capacity(chars.len());
    for (i, ch) in chars.iter().enumerate() {
        let adv = cr
            .text_extents(ch)
            .map(|ext| ext.x_advance())
            .unwrap_or(0.0);
        advances.push(adv);
        total_w += adv;
        if i + 1 < chars.len() {
            total_w += tracking;
        }
    }
    let mut x = cx - total_w * 0.5;
    for (ch, adv) in chars.iter().zip(advances.iter()) {
        cr.move_to(x, baseline_y);
        let _ = cr.show_text(ch);
        x += *adv + tracking;
    }
}

fn draw_splash(cr: &Context, w: f64, h: f64, elapsed: f64) {
    let progress = (elapsed / SPLASH_DURATION).clamp(0.0, 1.0);
    let cx = w * 0.5;
    let cy = h * 0.43;
    let radius = w.min(h) * 0.19;

    // 1. Matte deep obsidian canvas with whisper-subtle center lift
    cr.set_source_rgb(0.027, 0.031, 0.043);
    let _ = cr.paint();

    let lift_grad = RadialGradient::new(cx, cy * 0.96, 8.0, cx, cy * 0.96, w.max(h) * 0.52);
    lift_grad.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.028 * ease_out_cubic(progress * 2.2));
    lift_grad.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
    let _ = cr.set_source(&lift_grad);
    let _ = cr.paint();

    // 2. Fine, calm silver-white starfield
    let field_in = ease_out_cubic(progress * 2.6);
    for i in 0..64u32 {
        let sx = hash01(i * 3 + 1) * w;
        let sy = hash01(i * 3 + 2) * h - elapsed * (0.8 + hash01(i * 5 + 9) * 1.4);
        let base_r = 0.6 + hash01(i * 3 + 3) * 0.8;
        let phase = hash01(i * 7 + 5) * PI * 2.0;
        let twinkle = 0.5 + 0.5 * (elapsed * 1.4 + phase).sin();
        let alpha = (0.08 + 0.34 * twinkle) * field_in;
        cr.set_source_rgba(0.90, 0.93, 0.98, alpha);
        cr.arc(sx, sy.rem_euclid(h), base_r, 0.0, PI * 2.0);
        let _ = cr.fill();
    }

    // 3. Subtle architectural guide circle
    let guide_a = 0.055 * ease_out_cubic(progress * 1.9);
    cr.set_line_width(0.9);
    cr.set_source_rgba(1.0, 1.0, 1.0, guide_a);
    cr.arc(cx, cy, radius * 1.08, 0.0, PI * 2.0);
    let _ = cr.stroke();

    // 4. Razor-sharp silver-white Lyra constellation lines
    cr.set_line_cap(LineCap::Round);
    for (idx, &(a, b)) in EDGES.iter().enumerate() {
        let start = 0.06 + idx as f64 * 0.075;
        let seg = ease_out_cubic((progress - start) / 0.22);
        if seg <= 0.001 {
            continue;
        }
        let x1 = cx + STARS[a].0 * radius;
        let y1 = cy + STARS[a].1 * radius;
        let x2 = x1 + (cx + STARS[b].0 * radius - x1) * seg;
        let y2 = y1 + (cy + STARS[b].1 * radius - y1) * seg;

        cr.set_line_width(1.6);
        cr.set_source_rgba(0.910, 0.925, 0.957, 0.88 * seg);
        cr.move_to(x1, y1);
        cr.line_to(x2, y2);
        let _ = cr.stroke();

        // Crisp leading spark while drawing
        if seg < 0.995 {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.90 * (1.0 - seg));
            cr.arc(x2, y2, 1.8, 0.0, PI * 2.0);
            let _ = cr.fill();
        }
    }

    // Hairline curved lyre bridge
    let arc_p = ease_out_cubic((progress - 0.34) / 0.34);
    if arc_p > 0.01 {
        cr.set_line_width(1.1);
        cr.set_source_rgba(0.910, 0.925, 0.957, 0.34 * arc_p);
        cr.move_to(cx - radius * 0.52, cy + radius * 0.88);
        cr.curve_to(
            cx - radius * 0.22,
            cy + radius * 0.56,
            cx + radius * 0.22,
            cy + radius * 0.56,
            cx + radius * 0.52,
            cy + radius * 0.88,
        );
        let _ = cr.stroke();
    }

    // 5. Crisp star nodes + delicate 4-point Vega glint
    for (idx, &(nx, ny, r)) in STARS.iter().enumerate() {
        let sp = ease_out_cubic((progress - idx as f64 * 0.05) / 0.24);
        if sp <= 0.001 {
            continue;
        }
        let sx = cx + nx * radius;
        let sy = cy + ny * radius;

        if idx == 0 {
            let breathe = 1.0 + 0.06 * (elapsed * 3.0).sin();
            let halo_r = r * 7.5 * breathe;
            let halo = RadialGradient::new(sx, sy, 0.5, sx, sy, halo_r);
            halo.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.32 * sp);
            halo.add_color_stop_rgba(0.35, 0.576, 0.773, 0.992, 0.14 * sp);
            halo.add_color_stop_rgba(1.0, 0.576, 0.773, 0.992, 0.0);
            let _ = cr.set_source(&halo);
            cr.arc(sx, sy, halo_r, 0.0, PI * 2.0);
            let _ = cr.fill();

            // Delicate tapered 4-point star glint
            let fl = r * 4.4 * sp * breathe;
            let w_glint = 1.15 * sp;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.92 * sp);
            cr.move_to(sx, sy - fl);
            cr.curve_to(sx, sy - w_glint, sx + w_glint, sy, sx + fl, sy);
            cr.curve_to(sx + w_glint, sy, sx, sy + w_glint, sx, sy + fl);
            cr.curve_to(sx, sy + w_glint, sx - w_glint, sy, sx - fl, sy);
            cr.curve_to(sx - w_glint, sy, sx, sy - w_glint, sx, sy - fl);
            let _ = cr.fill();
        }

        cr.set_source_rgba(0.957, 0.965, 0.980, sp);
        cr.arc(sx, sy, r * sp, 0.0, PI * 2.0);
        let _ = cr.fill();
    }

    // 6. Tracked LYRA wordmark & hairline progress bar
    let text_alpha = ease_out_cubic((progress - 0.16) / 0.36);
    let lift = (1.0 - text_alpha) * 10.0;
    cr.select_font_face(
        "Sans",
        gtk4::cairo::FontSlant::Normal,
        gtk4::cairo::FontWeight::Bold,
    );
    cr.set_font_size(34.0);
    cr.set_source_rgba(0.957, 0.965, 0.980, text_alpha);
    draw_tracked_text(cr, "LYRA", cx, cy + radius * 1.48 + lift, 11.0);

    cr.select_font_face(
        "Sans",
        gtk4::cairo::FontSlant::Normal,
        gtk4::cairo::FontWeight::Normal,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(0.580, 0.612, 0.690, text_alpha * 0.78);
    draw_tracked_text(cr, "SOBER RUNTIME", cx, cy + radius * 1.70 + lift, 2.8);

    let bar_w = (w * 0.22).clamp(160.0, 240.0);
    let bar_h = 2.0;
    let bx = cx - bar_w * 0.5;
    let by = cy + radius * 1.94;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.08 * text_alpha.max(0.4));
    cr.rectangle(bx, by, bar_w, bar_h);
    let _ = cr.fill();

    cr.set_source_rgba(0.957, 0.965, 0.980, 0.95);
    cr.rectangle(bx, by, bar_w * ease_out_cubic(progress), bar_h);
    let _ = cr.fill();

    cr.set_font_size(11.0);
    let hint = "Click or Esc";
    if let Ok(ext) = cr.text_extents(hint) {
        cr.set_source_rgba(0.545, 0.576, 0.655, 0.42 * text_alpha);
        cr.move_to(cx - ext.width() * 0.5 - ext.x_bearing(), h - 26.0);
        let _ = cr.show_text(hint);
    }
}

pub fn build_splash<F: Fn() + 'static>(on_finish: F) -> (DrawingArea, Rc<dyn Fn()>, Rc<dyn Fn()>) {
    let area = DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_focusable(true);

    let start = Rc::new(Cell::new(Instant::now()));
    let finished = Rc::new(Cell::new(false));
    let tick_active = Rc::new(Cell::new(false));
    let on_finish = Rc::new(on_finish);

    let start_draw = Rc::clone(&start);
    area.set_draw_func(move |_w, cr, width, height| {
        let elapsed = start_draw.get().elapsed().as_secs_f64();
        draw_splash(cr, width as f64, height as f64, elapsed);
    });

    let arm_tick = {
        let area = area.clone();
        let fin = Rc::clone(&finished);
        let active = Rc::clone(&tick_active);
        let cb = Rc::clone(&on_finish);
        let st = Rc::clone(&start);
        Rc::new(move || {
            if active.get() {
                return;
            }
            active.set(true);
            let fin_t = Rc::clone(&fin);
            let active_t = Rc::clone(&active);
            let cb_t = Rc::clone(&cb);
            let st_t = Rc::clone(&st);
            area.add_tick_callback(move |widget, _clock| {
                if fin_t.get() {
                    active_t.set(false);
                    return glib::ControlFlow::Break;
                }
                widget.queue_draw();
                if st_t.get().elapsed().as_secs_f64() >= SPLASH_DURATION {
                    fin_t.set(true);
                    active_t.set(false);
                    cb_t();
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
        })
    };
    arm_tick();

    let skip: Rc<dyn Fn()> = {
        let fin_s = Rc::clone(&finished);
        let cb_s = Rc::clone(&on_finish);
        Rc::new(move || {
            if !fin_s.get() {
                fin_s.set(true);
                cb_s();
            }
        })
    };

    // Click to skip immediately
    let click = GestureClick::new();
    let skip_click = Rc::clone(&skip);
    click.connect_pressed(move |_g, _n, _x, _y| {
        skip_click();
    });
    area.add_controller(click);

    let key = EventControllerKey::new();
    let skip_key = Rc::clone(&skip);
    key.connect_key_pressed(move |_c, keyval, _code, _mods| {
        if keyval == gdk::Key::Escape || keyval == gdk::Key::Return || keyval == gdk::Key::space {
            skip_key();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    area.add_controller(key);

    let area_replay = area.clone();
    let fin_replay = Rc::clone(&finished);
    let start_replay = Rc::clone(&start);
    let arm_replay = Rc::clone(&arm_tick);
    let replay: Rc<dyn Fn()> = Rc::new(move || {
        start_replay.set(Instant::now());
        fin_replay.set(false);
        arm_replay();
        area_replay.queue_draw();
        let _ = area_replay.grab_focus();
    });

    (area, replay, skip)
}
