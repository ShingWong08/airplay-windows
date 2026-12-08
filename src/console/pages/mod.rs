//! The menu's pages and how keys move between them. Each page builds its rows fresh for
//! every frame from the shared state (log, iPad, settings, system), so nothing it shows
//! can go stale.

mod events;
mod home;
mod ipad;
mod settings;
mod system;

use std::sync::Arc;
use std::time::Duration;

use super::keys::{BACKSPACE, ESCAPE, Key, LEFT};
use super::list::List;
use super::render::{self, RED, View, YELLOW};
use crate::log::Level;
use crate::receiver::Receiver;

/// What every page may need besides the shared state.
pub struct Context {
    pub receiver: Arc<Receiver>,
    pub logFile: String,
}

/// The pages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    Home,
    Ipad,
    System,
    Settings,
    Events,
}

/// What a key did on a page.
pub enum Action {
    // Not the page's key: the list moves, or Esc goes back.
    Ignored,
    Done,
    Open(PageId),
    Quit,
}

/// Whether the program goes on after a key.
#[derive(PartialEq, Eq)]
pub enum Flow {
    Stay,
    Quit,
}

/// A page of the menu.
pub trait Page {
    /// What the page shows now.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - context (&Context): The receiver and the log file.
    /// Returns:
    ///     View: Its title, rows and keys.
    fn view(&mut self, context: &Context) -> View;

    /// The list whose row is selected.
    fn list(&mut self) -> &mut List;

    /// Handle a key the page has a use for.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - key (Key): The key pressed.
    ///         - context (&Context): The receiver and the log file.
    /// Returns:
    ///     Action: Ignored for keys left to the menu.
    fn key(&mut self, key: Key, context: &Context) -> Action;
}

/// The menu: every page and which one is shown.
pub struct Screen {
    context: Context,
    current: PageId,
    home: home::Home,
    ipad: ipad::IpadPage,
    system: system::SystemPage,
    settings: settings::SettingsPage,
    events: events::EventsPage,
}

impl Screen {
    /// The menu on its home page.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - context (Context): The receiver and the log file.
    pub fn new(context: Context) -> Self {
        Self {
            context,
            current: PageId::Home,
            home: home::Home::default(),
            ipad: ipad::IpadPage::default(),
            system: system::SystemPage::default(),
            settings: settings::SettingsPage::default(),
            events: events::EventsPage::default(),
        }
    }

    /// Lay out the current page.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - columns (usize): The console's width.
    ///         - rows (usize): The console's height.
    /// Returns:
    ///     String: The frame to write.
    pub fn render(&mut self, columns: usize, rows: usize) -> String {
        let (context, page) = self.parts();
        let view = page.view(context);

        render::frame(&view, page.list(), columns, rows)
    }

    /// Act on a key: the page first, then moving the list or going back.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - key (Key): The key pressed.
    /// Returns:
    ///     Flow: Quit when the person chose to end the program.
    pub fn key(&mut self, key: Key) -> Flow {
        let isHome = self.current == PageId::Home;
        let (context, page) = self.parts();

        match page.key(key, context) {
            Action::Done => {}
            Action::Open(next) => self.current = next,
            Action::Quit => return Flow::Quit,
            Action::Ignored => {
                let count = page.view(context).rows.len();
                let isBack = matches!(key.code, ESCAPE | BACKSPACE | LEFT);
                if !page.list().navigate(key.code, count) && isBack && !isHome {
                    self.current = PageId::Home;
                }
            }
        }

        Flow::Stay
    }

    /// The shared context and the current page, borrowed apart.
    ///
    /// Returns:
    ///     (&Context, &mut dyn Page): Both at once.
    fn parts(&mut self) -> (&Context, &mut dyn Page) {
        let page: &mut dyn Page = match self.current {
            PageId::Home => &mut self.home,
            PageId::Ipad => &mut self.ipad,
            PageId::System => &mut self.system,
            PageId::Settings => &mut self.settings,
            PageId::Events => &mut self.events,
        };

        (&self.context, page)
    }
}

/// A length of time as people say it.
///
/// Parameters:
///     Mandatory:
///         - elapsed (Duration): e.g. since mirroring started.
/// Returns:
///     String: e.g. "2 min 5 s", or "45 s" under a minute.
fn spoken(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    if seconds < 60 {
        return format!("{seconds} s");
    }

    format!("{} min {} s", seconds / 60, seconds % 60)
}

/// The colour of a log line in the console.
///
/// Parameters:
///     Mandatory:
///         - level (Level): The line's level.
/// Returns:
///     &str: YELLOW for warnings, RED for errors, otherwise the console's own.
fn levelColor(level: Level) -> &'static str {
    match level {
        Level::Warning => YELLOW,
        Level::Error => RED,
        Level::Detail | Level::Info => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::keys::{DOWN, ENTER, HOME};

    /// Press a key that types nothing.
    fn press(screen: &mut Screen, code: u16) -> Flow {
        screen.key(Key {
            code,
            character: None,
        })
    }

    /// Enter opens each home row's page, which draws, and Esc comes back to the same row.
    /// On the home page Esc first moves to Quit, and a second Esc ends the program.
    #[test]
    fn keysMoveBetweenPages() {
        let receiver = Arc::new(Receiver::new("Test", 0).unwrap());
        let mut screen = Screen::new(Context {
            receiver,
            logFile: "test.log".into(),
        });
        let pages = [
            PageId::Ipad,
            PageId::System,
            PageId::Settings,
            PageId::Events,
        ];

        for eachPage in pages {
            assert!(press(&mut screen, ENTER) == Flow::Stay);
            assert!(screen.current == eachPage);
            assert!(screen.render(80, 25).contains('>'));
            press(&mut screen, ESCAPE);
            assert!(screen.current == PageId::Home);
            press(&mut screen, DOWN);
        }
        press(&mut screen, HOME);
        assert!(press(&mut screen, ESCAPE) == Flow::Stay);
        assert!(press(&mut screen, ESCAPE) == Flow::Quit);
    }
}
