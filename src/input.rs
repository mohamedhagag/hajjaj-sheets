//! Hands input to the interface one action at a time.
//!
//! When a frame takes long (a big workbook recalculates, the desktop is busy), several key
//! presses and clicks arrive together. The interface looks at one state per frame, so it
//! would mix up their order or miss some: "7, Enter, 8, Enter" must fill two cells.

use eframe::egui::{Event, ImeEvent, Modifiers, RawInput};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Queue {
    held: VecDeque<Event>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Typed text. Any amount of it is fine in one frame.
    Text,
    /// Something that acts, and what follows depends on the result.
    Act,
    /// The pointer moved, which matters only after a button did something at the old place.
    Move,
    Other,
}

fn kind(e: &Event, next: Option<&Event>) -> Kind {
    match e {
        // A letter key comes with its text right behind it.
        Event::Key { pressed: true, .. } if matches!(next, Some(Event::Text(_))) => Kind::Text,
        Event::Text(_) | Event::Ime(ImeEvent::Commit(_) | ImeEvent::Preedit { .. }) => Kind::Text,
        Event::Key { pressed: true, .. } | Event::PointerButton { .. } | Event::Copy | Event::Cut | Event::Paste(_) => Kind::Act,
        Event::PointerMoved(_) => Kind::Move,
        _ => Kind::Other,
    }
}

impl Queue {
    pub fn waiting(&self) -> bool {
        !self.held.is_empty()
    }

    /// Leaves in `raw` what this frame should see, and keeps the rest for the next ones.
    pub fn pace(&mut self, raw: &mut RawInput) {
        self.held.extend(raw.events.drain(..));
        let (mut text, mut act, mut button) = (false, false, false);
        let mut mods: Option<Modifiers> = None;
        while let Some(e) = self.held.front() {
            let k = kind(e, self.held.get(1));
            let stop = match k {
                Kind::Text => act,
                Kind::Act => act || text,
                Kind::Move => button,
                Kind::Other => false,
            };
            if stop {
                break;
            }
            text |= k == Kind::Text;
            act |= k == Kind::Act;
            button |= matches!(e, Event::PointerButton { .. });
            if let Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } = e {
                mods = Some(*modifiers);
            }
            raw.events.extend(self.held.pop_front());
        }
        // The modifiers in `raw` are the latest ones; these events may be older.
        if let (true, Some(m)) = (self.waiting(), mods) {
            raw.modifiers = m;
        }
    }
}
