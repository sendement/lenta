//! A finger on the screen. egui turns it into a mouse with its button
//! down, which scrolls nothing here; this makes a moving finger the wheel
//! every list already listens to, with a glide after a flick. Held still
//! first, the finger picks something up instead (a card, a menu).

use egui::{Context, Id, Order, Pos2, Rect, Ui, Vec2, vec2};

/// How long a still finger takes to pick something up, seconds.
const HOLD: f64 = 0.45;
/// Moved further than this, points, it is no longer a tap (a finger is
/// shakier than a mouse).
const TAP: f32 = 12.0;
const MOUSE_TAP: f32 = 6.0;
/// The glide: the slowest worth it, the fastest (points a second), and how
/// soon it dies down.
const SLOW: f32 = 60.0;
const FAST: f32 = 4500.0;
const DRAG: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Across,
    Along,
}

#[derive(Clone, Copy, Debug, Default)]
struct Finger {
    down: bool,
    /// Where it was put down: what it scrolls is there, wherever it goes.
    at: Pos2,
    since: f64,
    way: Option<Way>,
    /// Held long enough: true on that frame only.
    held: bool,
    was_held: bool,
    /// Something took the finger for itself: no scrolling.
    claimed: bool,
    speed: f32,
    /// Points a second, after the finger is gone.
    glide: f32,
    /// A window is up: what's under it stays still.
    modal: bool,
}

fn id() -> Id {
    Id::new("lenta_finger")
}

fn get(ctx: &Context) -> Finger {
    ctx.data(|d| d.get_temp(id())).unwrap_or_default()
}

fn set(ctx: &Context, f: Finger) {
    ctx.data_mut(|d| d.insert_temp(id(), f));
}

/// Once a frame, before anything looks at the input.
pub fn tick(ctx: &Context, modal: bool) {
    let mut f = get(ctx);
    if f.modal != modal {
        f.glide = 0.0;
    }
    f.modal = modal;
    f.held = false;
    let (down, origin, total, delta, now, dt, wheel) = ctx.input(|i| {
        (
            i.any_touches() && i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.total_drag_delta().unwrap_or_default(),
            i.pointer.delta(),
            i.time,
            i.unstable_dt.clamp(0.001, 0.1),
            i.smooth_scroll_delta,
        )
    });
    let mut scroll = Vec2::ZERO;
    // Taken till the frame after it is lifted, no longer: the mouse opens
    // menus too, and its clicks after that are not a taken finger's.
    if !down && !f.down {
        f.claimed = false;
    }
    if down {
        if !f.down {
            f = Finger {
                down: true,
                at: origin.unwrap_or_default(),
                since: now,
                modal,
                ..Default::default()
            };
            ctx.options_mut(|o| o.input_options.max_click_dist = TAP);
        }
        if f.way.is_none() {
            if total.length() > TAP {
                f.way = Some(if total.x.abs() > total.y.abs() {
                    Way::Across
                } else {
                    Way::Along
                });
            } else if !f.was_held && now - f.since >= HOLD {
                f.held = true;
                f.was_held = true;
            }
        }
        if !f.claimed {
            match f.way {
                Some(Way::Along) => scroll = vec2(0.0, delta.y),
                Some(Way::Across) => scroll = vec2(delta.x, 0.0),
                None => {}
            }
        }
        f.speed = f.speed * 0.6 + scroll.y / dt * 0.4;
        // The hold, and a finger stopping, come with no events of their own.
        ctx.request_repaint();
    } else if f.down {
        f.down = false;
        ctx.options_mut(|o| o.input_options.max_click_dist = MOUSE_TAP);
        if f.way == Some(Way::Along) && !f.claimed && f.speed.abs() > SLOW {
            f.glide = f.speed.clamp(-FAST, FAST);
        }
    } else if f.glide != 0.0 {
        if wheel != Vec2::ZERO {
            f.glide = 0.0;
        } else {
            scroll = vec2(0.0, f.glide * dt);
            f.glide *= (-dt * DRAG).exp();
            if f.glide.abs() < SLOW / 2.0 {
                f.glide = 0.0;
            }
        }
        ctx.request_repaint();
    }
    if scroll != Vec2::ZERO {
        ctx.input_mut(|i| i.smooth_scroll_delta = scroll);
    }
    set(ctx, f);
}

/// The pad or a key took over: nothing glides on.
pub fn stop(ctx: &Context) {
    let mut f = get(ctx);
    if f.glide != 0.0 {
        f.glide = 0.0;
        set(ctx, f);
    }
}

/// Is what scrolls (the wheel, a finger, its glide) meant for `rect`?
pub fn over(ui: &Ui, rect: Rect) -> bool {
    let f = get(ui.ctx());
    // Windows are drawn on layers of their own, which egui's own check
    // (`rect_contains_pointer`) knows nothing of.
    if f.modal && ui.layer_id().order == Order::Background {
        return false;
    }
    if f.down || f.glide != 0.0 {
        return rect.contains(f.at);
    }
    ui.input(|i| i.pointer.interact_pos())
        .is_some_and(|p| rect.contains(p))
}

/// A finger is on the screen, or was lifted this very frame.
pub fn active(ctx: &Context) -> bool {
    get(ctx).down || ctx.input(|i| i.any_touches())
}

/// The finger was just held still long enough to pick up what's under it.
pub fn held(ui: &Ui) -> Option<Pos2> {
    let f = get(ui.ctx());
    (f.held && !(f.modal && ui.layer_id().order == Order::Background)).then_some(f.at)
}

/// Take the finger: it scrolls nothing, and lifted it taps nothing.
pub fn claim(ctx: &Context) {
    let mut f = get(ctx);
    f.claimed = true;
    set(ctx, f);
}

/// The finger was taken (still true on the frame it's lifted).
pub fn claimed(ctx: &Context) -> bool {
    get(ctx).claimed
}

/// The finger hasn't moved since it was put down.
pub fn still(ctx: &Context) -> bool {
    get(ctx).way.is_none()
}

/// May a slider at `rect` follow the pointer? The mouse always; a finger
/// only put down on it and going sideways, which takes the finger.
pub fn slides(ctx: &Context, rect: Rect) -> bool {
    if !active(ctx) {
        return true;
    }
    let f = get(ctx);
    let ok = f.way == Some(Way::Across) && rect.contains(f.at);
    if ok && !f.claimed {
        claim(ctx);
    }
    ok
}
