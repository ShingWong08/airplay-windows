//! The console: an arrow-key menu in the layout of the user's PowerShell tools. The home
//! page shows what the receiver is doing and the latest events; its rows open pages for
//! the iPad, this PC, the settings and the whole log.
//!
//! One thread owns the screen and redraws it when something happens: a key, a log line,
//! the mirror's statistics, a resized console. Nothing polls. When input or output is
//! redirected there is no menu, and log lines are printed as they come.

mod keys;
mod list;
mod pages;
mod render;
mod terminal;
mod text;

use std::io::{self, Write};
use std::iter::once;
use std::sync::mpsc::{self, Receiver as Events, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;

use keys::Key;
use pages::{Context, Flow, Screen};

use crate::log;
use crate::receiver::Receiver;

static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();

/// Something that may change what the screen shows.
pub enum Event {
    Key(Key),
    // A log line, new statistics, new system facts or a resized console.
    Changed,
}

/// Show the menu, or print log lines when there is no console to draw on. From now on
/// every console line goes through this module's thread.
///
/// Parameters:
///     Mandatory:
///         - receiver (Arc<Receiver>): The receiver's name and screen.
///         - logFile (String): The log file's path, to show.
pub fn start(receiver: Arc<Receiver>, logFile: String) {
    let (sender, events) = mpsc::channel();
    let hasMenu = terminal::isInteractive()
        && terminal::enter()
            .inspect_err(|error| detail!("No menu, printing messages only: {error}"))
            .is_ok();
    // Lines so far were printed by `log` itself; the plain printer goes on after them.
    let printed = log::recent(|lines| lines.back().map_or(0, |line| line.number));
    if EVENTS.set(sender.clone()).is_err() {
        return;
    }

    if !hasMenu {
        thread::spawn(move || printLines(&events, printed));
        return;
    }
    keys::spawn(sender);
    thread::spawn(move || {
        let mut screen = Screen::new(Context { receiver, logFile });
        runMenu(&mut screen, &events);
    });
}

/// Tell the console something it shows may have changed; safe from any thread and cheap,
/// since several changes before a redraw cost one frame.
pub fn changed() {
    if let Some(events) = EVENTS.get() {
        // Fails only when the console thread is gone, as the program ends.
        let _ = events.send(Event::Changed);
    }
}

/// Whether console lines go through this module yet.
///
/// Returns:
///     bool: false until `start`.
pub fn isRunning() -> bool {
    EVENTS.get().is_some()
}

/// Give the console back as it was before the menu, e.g. when the program ends.
pub fn leave() {
    terminal::leave();
}

/// Draw the menu, then redraw after each batch of events, until the person chooses to end
/// the program.
///
/// Parameters:
///     Mandatory:
///         - screen (&mut Screen): The menu.
///         - events (&Events<Event>): Keys and changes.
fn runMenu(screen: &mut Screen, events: &Events<Event>) {
    loop {
        let (columns, rows) = terminal::size();
        terminal::draw(&screen.render(columns, rows));

        let Ok(first) = events.recv() else {
            return;
        };
        for eachEvent in once(first).chain(events.try_iter()) {
            if let Event::Key(key) = eachEvent
                && screen.key(key) == Flow::Quit
            {
                info!("Program ended (Quit chosen in the menu)");
                leave();
                std::process::exit(0);
            }
        }
    }
}

/// Print each new log line as plain text, for a console that cannot show the menu.
///
/// Parameters:
///     Mandatory:
///         - events (&Events<Event>): Wakes the printer when lines arrive.
///         - printed (u64): The number of the last line already printed.
fn printLines(events: &Events<Event>, mut printed: u64) {
    for _ in events {
        let since = printed;
        let text = log::recent(|lines| {
            let mut text = String::new();
            for eachLine in lines.iter().filter(|line| line.number > since) {
                text.push_str(&format!(
                    "  {}  {}{}\n",
                    eachLine.time,
                    eachLine.level.prefix(),
                    eachLine.text
                ));
                printed = eachLine.number;
            }
            text
        });
        // Output that is gone has nobody to read it; the file still has every line.
        let _ = io::stdout().write_all(text.as_bytes());
    }
}
