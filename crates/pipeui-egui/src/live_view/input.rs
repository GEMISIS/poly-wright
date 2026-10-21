//! The user's input as the live view protocol's messages: pointer and wheel
//! over the frame, mapped into frame pixels, and keys and text while the
//! view has focus, swallowed so nothing else acts on them.

use egui::{Event, KeyboardShortcut, Modifiers, MouseWheelUnit, Pos2, Rect, Ui, Vec2};
use pipeui_core::wellknown::{KeyKind, PointerButton, PointerKind, SurfaceInput, WheelUnit};

use super::fit;
use super::keys::{self, is_reserved};

/// Where the frame is on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Geometry {
    /// The view's box.
    pub content: Rect,
    /// Where the frame is drawn, which may overflow the box.
    pub dest: Rect,
    /// The frame's size in pixels.
    pub size: Vec2,
}

impl Geometry {
    /// The frame pixel under `pos`.
    fn frame(&self, pos: Pos2) -> Pos2 {
        fit::to_frame(pos, self.dest, self.size)
    }

    /// Whether `pos` is over the frame as drawn: in the box, off the
    /// letterbox.
    fn over(&self, pos: Pos2) -> bool {
        self.content.contains(pos) && self.dest.contains(pos)
    }
}

/// The pointer as the app last heard of it.
#[derive(Debug, Default)]
pub(crate) struct Pointer {
    /// Whether it is over the frame.
    pub inside: bool,
    /// The buttons that went down over the frame and are held.
    pub held: Vec<PointerButton>,
    /// The frame pixel it was last at.
    pub at: Pos2,
}

/// What a frame's pointer input was: the messages, and whether a button
/// went down over the frame (`Some(true)`) or elsewhere (`Some(false)`).
#[derive(Debug, Default)]
pub(crate) struct Pointed {
    /// The messages, in order.
    pub events: Vec<SurfaceInput>,
    /// Where a button went down, if one did.
    pub pressed: Option<bool>,
}

/// A frame pixel coordinate as the protocol sends it: to 1/100 pixel.
fn coord(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// A pointer message of `kind` at frame pixel `at`.
fn pointer_event(
    kind: PointerKind,
    button: Option<PointerButton>,
    at: Pos2,
    buttons: Vec<PointerButton>,
    held: Modifiers,
) -> SurfaceInput {
    SurfaceInput::Pointer {
        kind,
        button,
        x: coord(at.x),
        y: coord(at.y),
        buttons,
        mods: keys::mods(held),
    }
}

/// egui's button as the protocol names it.
fn button(button: egui::PointerButton) -> PointerButton {
    match button {
        egui::PointerButton::Primary => PointerButton::Left,
        egui::PointerButton::Secondary => PointerButton::Right,
        egui::PointerButton::Middle => PointerButton::Middle,
        egui::PointerButton::Extra1 => PointerButton::Back,
        egui::PointerButton::Extra2 => PointerButton::Forward,
    }
}

/// This frame's pointer and wheel input over `geo`. Moves are coalesced:
/// at most one between any two other pointer messages, so one a frame
/// unless a button or the wheel acted too. `mine` says whether a point is
/// on this view's layer rather than under a popup.
pub(crate) fn pointer(
    ui: &Ui,
    pointer: &mut Pointer,
    geo: &Geometry,
    mine: &dyn Fn(Pos2) -> bool,
) -> Pointed {
    let (events, now) = ui.input(|input| (input.events.clone(), input.modifiers));
    let mut out = Pointed::default();
    let mut moved: Option<Pos2> = None;
    let flush = |moved: &mut Option<Pos2>, pointer: &mut Pointer, out: &mut Pointed| {
        if let Some(pos) = moved.take() {
            pointer.at = geo.frame(pos);
            let held = pointer.held.clone();
            let event = pointer_event(PointerKind::Move, None, pointer.at, held, now);
            out.events.push(event);
        }
    };
    for event in &events {
        match event {
            Event::PointerMoved(pos) => {
                let over = geo.over(*pos) && mine(*pos);
                if over != pointer.inside {
                    flush(&mut moved, pointer, &mut out);
                    pointer.inside = over;
                    pointer.at = geo.frame(*pos);
                    let kind = if over {
                        PointerKind::Enter
                    } else {
                        PointerKind::Leave
                    };
                    out.events
                        .push(pointer_event(kind, None, pointer.at, vec![], now));
                }
                if over || !pointer.held.is_empty() {
                    moved = Some(*pos);
                }
            }
            Event::PointerButton {
                pos,
                button: which,
                pressed,
                modifiers,
            } => {
                flush(&mut moved, pointer, &mut out);
                let which = button(*which);
                let at = geo.frame(*pos);
                if *pressed {
                    let over = geo.over(*pos) && mine(*pos);
                    out.pressed = Some(over || out.pressed == Some(true));
                    if over {
                        pointer.held.push(which);
                        let event =
                            pointer_event(PointerKind::Down, Some(which), at, vec![], *modifiers);
                        out.events.push(event);
                    }
                } else if pointer.held.contains(&which) {
                    pointer.held.retain(|held| *held != which);
                    let event = pointer_event(PointerKind::Up, Some(which), at, vec![], *modifiers);
                    out.events.push(event);
                }
            }
            Event::PointerGone => {
                flush(&mut moved, pointer, &mut out);
                out.events.extend(lost(pointer));
            }
            Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if pointer.inside => {
                flush(&mut moved, pointer, &mut out);
                out.events
                    .push(wheel(*unit, *delta, geo, pointer.at, *modifiers));
            }
            _ => {}
        }
    }
    flush(&mut moved, pointer, &mut out);
    out
}

/// A wheel message: egui's content-moving delta turned to the W3C sense
/// (a positive `dy` scrolls down), in lines, or in frame pixels for point
/// and page deltas.
fn wheel(
    unit: MouseWheelUnit,
    delta: Vec2,
    geo: &Geometry,
    at: Pos2,
    held: Modifiers,
) -> SurfaceInput {
    let (scale, unit) = match unit {
        MouseWheelUnit::Line => (Vec2::splat(1.0), WheelUnit::Lines),
        MouseWheelUnit::Point => (
            Vec2::splat(fit::pixels_per_point(geo.dest, geo.size)),
            WheelUnit::Pixels,
        ),
        MouseWheelUnit::Page => (geo.size, WheelUnit::Pixels),
    };
    SurfaceInput::Wheel {
        dx: coord(-delta.x * scale.x),
        dy: coord(-delta.y * scale.y),
        unit,
        x: coord(at.x),
        y: coord(at.y),
        mods: keys::mods(held),
    }
}

/// The pointer is gone (it left the window, or the view stopped showing):
/// `cancel` for a held gesture, then `leave`.
pub(crate) fn lost(pointer: &mut Pointer) -> Vec<SurfaceInput> {
    let mut out = Vec::new();
    if !pointer.held.is_empty() {
        pointer.held.clear();
        out.push(pointer_event(
            PointerKind::Cancel,
            None,
            pointer.at,
            vec![],
            Modifiers::NONE,
        ));
    }
    if pointer.inside {
        pointer.inside = false;
        out.push(pointer_event(
            PointerKind::Leave,
            None,
            pointer.at,
            vec![],
            Modifiers::NONE,
        ));
    }
    out
}

/// `event` as a message for the app, when it goes to the app (and so
/// nothing else gets it): every key but `reserved`'s shortcuts, and typed
/// text.
fn for_app(event: &Event, reserved: &[KeyboardShortcut]) -> Option<SurfaceInput> {
    match event {
        Event::Key {
            key,
            physical_key,
            pressed,
            repeat,
            modifiers,
        } if !is_reserved(reserved, *key, *physical_key, *modifiers) => Some(SurfaceInput::Key {
            kind: if *pressed { KeyKind::Down } else { KeyKind::Up },
            code: keys::code(physical_key.unwrap_or(*key)).to_owned(),
            repeat: *repeat,
            mods: keys::mods(*modifiers),
        }),
        Event::Text(text) => Some(SurfaceInput::Text { text: text.clone() }),
        _ => None,
    }
}

/// This frame's keys and text for a focused view, taken out of the input
/// so no shortcut or other widget acts on them; `reserved`'s shortcuts are
/// left for PolyWright.
pub(crate) fn keyboard(ui: &mut Ui, reserved: &[KeyboardShortcut]) -> Vec<SurfaceInput> {
    let events = ui.input(|input| input.events.clone());
    let out = events
        .iter()
        .filter_map(|event| for_app(event, reserved))
        .collect();
    ui.input_mut(|input| {
        input
            .events
            .retain(|event| for_app(event, reserved).is_none());
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_egui_button_has_a_protocol_name() {
        let all = [
            (egui::PointerButton::Primary, PointerButton::Left),
            (egui::PointerButton::Secondary, PointerButton::Right),
            (egui::PointerButton::Middle, PointerButton::Middle),
            (egui::PointerButton::Extra1, PointerButton::Back),
            (egui::PointerButton::Extra2, PointerButton::Forward),
        ];
        for (egui, named) in all {
            assert_eq!(button(egui), named);
        }
    }
}
