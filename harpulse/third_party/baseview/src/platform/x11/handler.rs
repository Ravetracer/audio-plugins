use crate::platform::x11::error::FatalError;
use crate::{DamageArea, Event, EventStatus, TimerHandle, WindowHandler, WindowSize};
use keyboard_types::{Code, Key, KeyState, KeyboardEvent, Location, Modifiers, NamedKey};
use std::cell::Cell;

pub struct Handler {
    handler: Box<dyn WindowHandler>,
    shift: Cell<bool>,
}

impl Handler {
    pub fn new(handler: Box<dyn WindowHandler>) -> Self {
        Self { handler, shift: Cell::new(false) }
    }

    pub fn draw(&self) -> Result<(), FatalError> {
        self.handler.draw().map_err(|e| FatalError::Redraw(e.to_string()))
    }

    pub fn resize(&self, new_size: WindowSize) -> Result<(), ()> {
        if let Err(e) = self.handler.resized(new_size) {
            crate::warn!("Failed to resize window: {}", e);
            Err(())
        } else {
            Ok(())
        }
    }

    pub fn poll(&self) {
        self.handler.poll()
    }

    pub fn on_event(&self, event: crate::Event) -> EventStatus {
        self.handler.on_event(event)
    }

    /// Shift, as a pointer event reports it. Key events only come while the window
    /// has the keyboard, and in a host it often does not; so a change is passed on
    /// as the key it was.
    pub fn sync_shift(&self, modifiers: Modifiers) {
        let down = modifiers.contains(Modifiers::SHIFT);
        if self.shift.replace(down) != down {
            self.on_event(Event::Keyboard(KeyboardEvent {
                state: if down { KeyState::Down } else { KeyState::Up },
                key: Key::Named(NamedKey::Shift),
                code: Code::ShiftLeft,
                location: Location::Left,
                modifiers,
                repeat: false,
                is_composing: false,
            }));
        }
    }

    pub fn on_timer(&self, handle: &TimerHandle) {
        self.handler.on_timer(handle)
    }

    pub fn damage(&self, area: DamageArea) {
        self.handler.damage(area)
    }
}
