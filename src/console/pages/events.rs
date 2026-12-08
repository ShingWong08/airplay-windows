//! The log page: every console line of this run, newest last. While the newest line is
//! selected the page follows new lines; moving up stops it there.

use super::{Action, Context, Page, levelColor};
use crate::console::keys::Key;
use crate::console::list::List;
use crate::console::render::{Row, View};
use crate::log;

/// The log page.
#[derive(Default)]
pub struct EventsPage {
    list: List,
    // Rows when last drawn: the newest row was selected if the selection was its last.
    lastCount: usize,
}

impl Page for EventsPage {
    fn view(&mut self, context: &Context) -> View {
        let mut rows: Vec<Row> = log::recent(|lines| {
            lines
                .iter()
                .map(|line| {
                    let text = format!("{}{}", line.level.prefix(), line.text);
                    Row {
                        label: line.time.clone(),
                        value: text.clone(),
                        detail: text,
                        color: levelColor(line.level),
                    }
                })
                .collect()
        });
        if rows.is_empty() {
            rows.push(Row::new("", "No messages yet", ""));
        }
        if self.list.selected + 1 >= self.lastCount {
            self.list.selected = rows.len() - 1;
        }
        self.lastCount = rows.len();

        View {
            status: format!(
                "Full log (every request and per-second statistics): {}",
                context.logFile
            ),
            ..View::new(
                "Log",
                rows,
                "↑↓ PgUp PgDn scroll   Home End oldest/newest   Esc back",
            )
        }
    }

    fn list(&mut self) -> &mut List {
        &mut self.list
    }

    fn key(&mut self, _key: Key, _context: &Context) -> Action {
        Action::Ignored
    }
}
