//! A mouse and a keyboard that exist only inside the program. The tests use
//! them, and test builds also for pictures of menus and dialogs. The finished
//! program doesn't contain any of this.
use crate::widgets::spots;
use eframe::egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, TouchPhase, pos2};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Robot {
    steps: VecDeque<String>,
    frames: VecDeque<(Modifiers, Vec<Event>)>,
    /// How far its clock is ahead. A person takes a moment for each step, and
    /// two quick clicks would count as a double click.
    ahead: f64,
    /// What Ctrl+V pastes.
    pub clipboard: String,
    /// Takes the graphics card away from the window.
    pub lose: bool,
}

impl Robot {
    /// Adds what to do, such as "click Merge; key Ctrl+S; type abc". A place is
    /// the name of something on screen, optionally with an offset, or two numbers.
    pub fn plan(&mut self, script: &str) {
        self.steps.extend(script.split(';').map(|s| s.trim_start().to_string()).filter(|s| !s.is_empty()));
    }

    pub fn done(&self) -> bool {
        self.steps.is_empty() && self.frames.is_empty()
    }

    /// Adds the events of the next frame.
    pub fn play(&mut self, input: &mut RawInput) {
        spots::tick();
        // A window for pictures never gets the keyboard, which only counts here.
        input.focused = true;
        if self.frames.is_empty()
            && let Some(s) = self.steps.pop_front()
        {
            self.ahead += 0.5;
            self.expand(&s);
        }
        input.time = input.time.map(|t| t + self.ahead);
        if let Some((m, events)) = self.frames.pop_front() {
            input.events.push(Event::ModifiersChanged(m));
            input.events.extend(events);
        }
    }

    fn place(what: &str) -> Pos2 {
        let numbers: Vec<f32> = what.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        if let ([x, y], 2) = (&numbers[..], what.split_whitespace().count()) {
            return pos2(*x, *y);
        }
        // "name @ 10 5" means a place inside: 10 from its left and 5 from its top.
        let (name, inside) = what.split_once(" @ ").map_or((what, None), |(n, at)| (n, Some(Self::place(at))));
        let r = spots::find(name).unwrap_or_else(|| panic!("“{name}” isn't on screen"));
        inside.map_or(r.center(), |i| r.min + i.to_vec2())
    }

    fn expand(&mut self, step: &str) {
        let (what, rest) = step.split_once(' ').unwrap_or((step, ""));
        let mut frame = |m: Modifiers, e: Vec<Event>| self.frames.push_back((m, e));
        let none = Modifiers::NONE;
        match what {
            "click" | "right" | "middle" | "double" | "triple" | "ctrl-click" | "shift-click" => {
                let at = Self::place(rest);
                let button = match what {
                    "right" => PointerButton::Secondary,
                    "middle" => PointerButton::Middle,
                    _ => PointerButton::Primary,
                };
                let m = match what {
                    "ctrl-click" => Modifiers::COMMAND | Modifiers::CTRL,
                    "shift-click" => Modifiers::SHIFT,
                    _ => none,
                };
                let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: m };
                frame(m, vec![Event::PointerMoved(at)]);
                for _ in 0..[1, 2, 3][(what == "double") as usize + 2 * (what == "triple") as usize] {
                    frame(m, vec![press(true)]);
                    frame(m, vec![press(false)]);
                }
                frame(none, vec![]);
            }
            "lose" => {
                self.lose = true;
                // The window needs some frames to close.
                (0..4).for_each(|_| self.frames.push_back((none, vec![])));
            }
            "move" => {
                let at = Self::place(rest);
                (0..3).for_each(|_| frame(none, vec![Event::PointerMoved(at)]));
            }
            "drag" => {
                let (from, to) = rest.split_once(" to ").expect("drag A to B");
                let (a, b) = (Self::place(from), Self::place(to));
                let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: none };
                frame(none, vec![Event::PointerMoved(a)]);
                frame(none, vec![press(a, true)]);
                (1..=4).for_each(|n| frame(none, vec![Event::PointerMoved(a + (b - a) * (n as f32 / 4.0))]));
                frame(none, vec![press(b, false)]);
                frame(none, vec![]);
            }
            "wheel" => {
                let delta = -Self::place(rest).to_vec2();
                frame(
                    none,
                    vec![Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta,
                        phase: TouchPhase::Move,
                        source: MouseWheelSource::Wheel,
                        modifiers: none,
                    }],
                );
                (0..12).for_each(|_| frame(none, vec![]));
            }
            "key" => {
                let mut m = none;
                let mut keys = rest.split('+').peekable();
                let mut name = "";
                while let Some(k) = keys.next() {
                    match k {
                        "Ctrl" => m = m | Modifiers::COMMAND | Modifiers::CTRL,
                        "Shift" => m |= Modifiers::SHIFT,
                        "Alt" => m |= Modifiers::ALT,
                        // "Ctrl++" ends with the key + itself.
                        "" if keys.peek().is_some() => {}
                        k => name = if k.is_empty() { "+" } else { k },
                    }
                }
                let key = Key::from_name(name).unwrap_or_else(|| panic!("no key {name}"));
                let press = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m };
                let clipboard = match (key, m.command) {
                    (Key::C, true) => Some(Event::Copy),
                    (Key::X, true) => Some(Event::Cut),
                    (Key::V, true) => Some(Event::Paste(self.clipboard.clone())),
                    _ => None,
                };
                let mut frame = |m: Modifiers, e: Vec<Event>| self.frames.push_back((m, e));
                match clipboard {
                    Some(e) => frame(m, vec![e]),
                    None => {
                        let letter = key.symbol_or_name();
                        let mut now = vec![press(true)];
                        // Arrows have signs for names, but they don't write them.
                        if !m.command && letter.len() == 1 {
                            now.push(Event::Text(if m.shift { letter.to_string() } else { letter.to_lowercase() }));
                        }
                        frame(m, now);
                    }
                }
                frame(none, vec![press(false)]);
                frame(none, vec![]);
            }
            "type" => {
                for c in rest.chars() {
                    frame(none, vec![Event::Text(c.to_string())]);
                }
                frame(none, vec![]);
            }
            "wait" => (0..rest.parse().unwrap_or(1)).for_each(|_| frame(none, vec![])),
            _ => panic!("no step {what}"),
        }
    }
}
