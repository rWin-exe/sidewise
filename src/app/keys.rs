//! Turns keys into commands.
use super::*;
use crate::command::{Place, Shortcut, shortcuts};
use crate::paths;

/// How long the second key of a shortcut may take.
const PATIENCE: Duration = Duration::from_secs(5);

/// Whether the cursor is in a text field, which needs most keys for itself.
pub(super) fn in_field(ctx: &Context) -> bool {
    ctx.memory(|m| m.focused()).is_some_and(|id| TextEdit::load_state(ctx, id).is_some())
}

impl App {
    fn here(&self, place: Place) -> bool {
        place == Place::Everywhere || self.front().is_some_and(|v| v.place() == place)
    }

    pub(super) fn keys(&mut self, ctx: &Context) {
        let all = shortcuts();
        if let Some((first, _)) = self.first_key.filter(|k| k.1.elapsed() < PATIENCE) {
            return self.second_key(ctx, first, &all);
        }
        self.first_key = None;
        let field = in_field(ctx);
        // Keys like Delete are meant for the list only while it has the cursor.
        let list = matches!(self.front(), Some(View::Folders(v)) if v.has_keys(ctx));
        let mut todo = vec![];
        for s in all.iter().filter(|s| self.here(s.place)) {
            let own = match s.cmd {
                Cmd::Undo | Cmd::Redo | Cmd::SelectAll => field,
                // The list knows what Enter means for it.
                Cmd::CompareSelected => true,
                Cmd::FindInside | Cmd::RefreshSelected => false,
                _ => s.place == Place::Folders && !list,
            };
            if own || !ctx.input_mut(|i| i.consume_shortcut(&s.keys)) {
                continue;
            }
            if s.then.is_none() {
                todo.push(s.cmd);
                continue;
            }
            let next: Vec<&str> =
                all.iter().filter(|x| x.keys == s.keys && self.here(x.place)).filter_map(|x| x.then).map(|k| k.symbol_or_name()).collect();
            let (last, others) = next.split_last().unwrap();
            let list = if others.is_empty() { last.to_string() } else { format!("{} or {last}", others.join(", ")) };
            self.first_key = Some((s.keys.logical_key, Instant::now()));
            return self.say(format!("{} was pressed. Now press {list}.", ctx.format_shortcut(&s.keys)));
        }
        // The key × of the number block is not a key of its own here.
        if list && ctx.input(|i| i.modifiers.alt && i.events.iter().any(|e| matches!(e, Input::Text(t) if t == "*"))) {
            todo.push(Cmd::SelectModified);
        }
        for c in todo {
            self.run(c, ctx);
        }
        // Holding the key down must not close one thing after the other.
        let escape = |e: &Input| matches!(e, Input::Key { key: Key::Escape, pressed: true, repeat: false, .. });
        if ctx.input(|i| i.events.iter().any(escape)) && !widgets::menu_open(ctx) {
            let inside = self.front_mut().is_some_and(|v| v.escape());
            // In a text field it only takes the cursor out of there.
            if !inside && !self.field {
                self.run(Cmd::Close, ctx);
            }
        }
        if !field && !self.here(Place::Files) {
            let text = ctx.input(|i| i.events.iter().find_map(|e| if let Input::Paste(t) = e { Some(t.clone()) } else { None }));
            if let Some(paths) = text.and_then(|t| paths::pasted(&t)) {
                // The files that open now must not get them as text.
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Input::Paste(_))));
                self.receive(&paths, None);
            }
        }
    }

    /// Completes a shortcut of two keys. The second one works with Ctrl as well.
    fn second_key(&mut self, ctx: &Context, first: Key, all: &[Shortcut]) {
        let key = ctx.input_mut(|i| {
            let key = i.events.iter().find_map(|e| match e {
                Input::Key { key, pressed: true, .. } => Some(*key),
                // This one never arrives as a key.
                Input::Copy => Some(Key::C),
                _ => None,
            })?;
            i.events.retain(|e| !matches!(e, Input::Key { pressed: true, .. } | Input::Text(_) | Input::Copy));
            Some(key)
        });
        // Whoever goes on with the mouse has forgotten about the first key.
        if key.is_none() && ctx.input(|i| i.pointer.any_pressed()) {
            return (self.first_key, self.toast) = (None, None);
        }
        let Some(key) = key else { return ctx.request_repaint_after(PATIENCE) };
        (self.first_key, self.toast) = (None, None);
        match all.iter().find(|s| s.keys.logical_key == first && s.then == Some(key) && self.here(s.place)) {
            Some(s) => self.run(s.cmd, ctx),
            None if key == Key::Escape => {}
            None => self.say(format!("Ctrl+{}, {} means nothing here.", first.symbol_or_name(), key.symbol_or_name())),
        }
    }
}
