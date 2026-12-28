use crate::{Event, MouseEvent};
use keyboard_types::{Code, Key, KeyState, KeyboardEvent, Location, Modifiers, NamedKey};
use std::cell::Cell;

/// Shift, as pointer events report it. Key events only come while the window has
/// the keyboard, and in a host it often does not; so a change is passed on as the
/// key it was.
#[derive(Default)]
pub struct ShiftSync(Cell<bool>);

impl ShiftSync {
    /// The key event to deliver before `event`, if Shift has changed since the
    /// last one.
    pub fn before(&self, event: &Event) -> Option<Event> {
        let modifiers = match event {
            Event::Mouse(
                MouseEvent::CursorMoved { modifiers, .. }
                | MouseEvent::ButtonPressed { modifiers, .. }
                | MouseEvent::ButtonReleased { modifiers, .. }
                | MouseEvent::WheelScrolled { modifiers, .. },
            ) => *modifiers,
            _ => return None,
        };
        let down = modifiers.contains(Modifiers::SHIFT);
        (self.0.replace(down) != down).then(|| {
            Event::Keyboard(KeyboardEvent {
                state: if down { KeyState::Down } else { KeyState::Up },
                key: Key::Named(NamedKey::Shift),
                code: Code::ShiftLeft,
                location: Location::Left,
                modifiers,
                repeat: false,
                is_composing: false,
            })
        })
    }
}
