//! Turn a page into a screen, in the layout of the user's PowerShell menus: a cyan title,
//! the list with "> " and black on grey for the selected row, its details in dark grey
//! under the list, and a line of keys last. Long lines are cut with "...".

use super::list::List;
use super::text::{cut, pad, width, wrap};

pub const GREY: &str = "\x1b[90m";
pub const YELLOW: &str = "\x1b[93m";
pub const RED: &str = "\x1b[91m";
const CYAN: &str = "\x1b[96m";
const SELECTED: &str = "\x1b[30;47m";
const RESET: &str = "\x1b[0m";
// Start and end of a frame: draw from the top-left corner, and ask terminals that can
// to show the frame at once instead of line by line.
const FRAME_START: &str = "\x1b[?2026h\x1b[H";
const FRAME_END: &str = "\x1b[J\x1b[?2026l";
// Clears the rest of a line, so a shorter line leaves nothing of the longer one before.
const CLEAR_LINE: &str = "\x1b[K";
// Lines of a selected row's details; more would push the list off a small console.
const MAX_DETAIL_LINES: usize = 4;
// Columns between a row's label and its value.
const GAP: &str = "  ";

/// One row of a list.
pub struct Row {
    pub label: String,
    pub value: String,
    // Shown under the list while the row is selected.
    pub detail: String,
    // Colour of the value, e.g. YELLOW; empty for the console's own.
    pub color: &'static str,
}

/// A line of text being typed, shown in place of the details.
pub struct Prompt {
    pub label: String,
    pub text: String,
    // Why the last try was refused; empty when there was none.
    pub problem: String,
}

/// Everything a page shows.
pub struct View {
    pub title: String,
    // A line under the title, e.g. what the receiver is doing; may be empty.
    pub status: String,
    pub rows: Vec<Row>,
    // Lines under the details that cannot be selected, e.g. the latest events.
    pub footer: Vec<Row>,
    pub prompt: Option<Prompt>,
    pub hint: String,
}

impl Row {
    /// A row with the console's own colour.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - label (impl Into<String>): e.g. "GPU 1".
    ///         - value (impl Into<String>): e.g. "NVIDIA GeForce GTX 1650 Ti".
    ///         - detail (impl Into<String>): Shown while it is selected; may be empty.
    pub fn new(
        label: impl Into<String>,
        value: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            detail: detail.into(),
            color: "",
        }
    }
}

impl View {
    /// A page with rows and nothing else but a title and keys.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - title (impl Into<String>): e.g. "System".
    ///         - rows (Vec<Row>): The list.
    ///         - hint (impl Into<String>): The keys, e.g. "↑↓ select   Esc back".
    pub fn new(title: impl Into<String>, rows: Vec<Row>, hint: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            status: String::new(),
            rows,
            footer: Vec::new(),
            prompt: None,
            hint: hint.into(),
        }
    }
}

/// Lay out a page for a console of a given size.
///
/// Parameters:
///     Mandatory:
///         - view (&View): What the page shows.
///         - list (&mut List): Its selection; scrolled here to keep it on screen.
///         - columns (usize): The console's width.
///         - rows (usize): The console's height.
/// Returns:
///     String: The frame, with colour and cursor sequences, ready to write.
pub fn frame(view: &View, list: &mut List, columns: usize, rows: usize) -> String {
    // The last column is left empty: writing it makes some consoles wrap the line.
    let columns = columns.saturating_sub(1).max(20);
    let mut lines = vec![paint(CYAN, &cut(&view.title, columns))];
    if !view.status.is_empty() {
        lines.push(paint(GREY, &cut(&view.status, columns)));
    }
    lines.push(String::new());

    let below = below(view, list.selected, columns);
    let fixedLines = lines.len() + 1 + below.len();
    let visible = rows
        .saturating_sub(fixedLines)
        .clamp(1, view.rows.len().max(1));
    let shown = list.window(view.rows.len(), visible);
    let labelWidth = labelWidth(&view.rows);
    let rowWidth = view
        .rows
        .iter()
        .map(|each| 2 + width(&rowText(each, labelWidth)))
        .max()
        .unwrap_or(0)
        .min(columns);
    for index in shown {
        let row = &view.rows[index];
        lines.push(if index == list.selected {
            let text = cut(&format!("> {}", rowText(row, labelWidth)), columns);
            format!("{SELECTED}{}{RESET}", pad(&text, rowWidth))
        } else {
            rowLine(row, labelWidth, columns, "")
        });
    }
    lines.push(String::new());
    lines.extend(below);
    if view.rows.len() > visible {
        let last = lines.len() - 1;
        let position = format!("   line {} / {}", list.selected + 1, view.rows.len());
        lines[last] = paint(GREY, &cut(&format!("{}{position}", view.hint), columns));
    }
    lines.truncate(rows.max(1));

    let mut frame = String::with_capacity(columns * rows * 2);
    frame.push_str(FRAME_START);
    frame.push_str(&lines.join(&format!("{CLEAR_LINE}\r\n")));
    frame.push_str(CLEAR_LINE);
    frame.push_str(FRAME_END);

    frame
}

/// The lines under the list: the selected row's details or the prompt, the footer and
/// the keys.
///
/// Parameters:
///     Mandatory:
///         - view (&View): The page.
///         - selected (usize): The selected row.
///         - columns (usize): Usable width.
/// Returns:
///     Vec<String>: Lines with colour sequences.
fn below(view: &View, selected: usize, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    match &view.prompt {
        Some(prompt) => {
            lines.push(cut(&format!("{}{}_", prompt.label, prompt.text), columns));
            if !prompt.problem.is_empty() {
                lines.push(paint(YELLOW, &cut(&prompt.problem, columns)));
            }
        }
        None => {
            let detail = view
                .rows
                .get(selected)
                .map_or("", |row| row.detail.as_str());
            lines.extend(
                wrap(detail, columns)
                    .iter()
                    .take(MAX_DETAIL_LINES)
                    .map(|each| paint(GREY, each)),
            );
        }
    }
    if !view.footer.is_empty() {
        lines.push(String::new());
        let labelWidth = labelWidth(&view.footer);
        lines.extend(
            view.footer
                .iter()
                .map(|each| rowLine(each, labelWidth, columns, GREY)),
        );
    }
    lines.push(String::new());
    lines.push(paint(GREY, &cut(&view.hint, columns)));

    lines
}

/// A row that is not selected: two spaces, the label, then the value in its colour.
///
/// Parameters:
///     Mandatory:
///         - row (&Row): The row.
///         - labelWidth (usize): Width of the label column.
///         - columns (usize): Usable width.
///         - labelColor (&str): Colour of the label, e.g. GREY; empty for none.
/// Returns:
///     String: The line with colour sequences.
fn rowLine(row: &Row, labelWidth: usize, columns: usize, labelColor: &str) -> String {
    let head = if row.label.is_empty() {
        "  ".to_string()
    } else {
        format!("  {}{GAP}", pad(&row.label, labelWidth))
    };
    let line = cut(&format!("{head}{}", row.value), columns);
    // The head never holds "...", so a cut inside it leaves nothing of the value.
    let Some(value) = line.strip_prefix(head.as_str()) else {
        return line;
    };

    format!("{}{}", paint(labelColor, &head), paint(row.color, value))
}

/// A row's text without the "> " or indent: the padded label and the value.
///
/// Parameters:
///     Mandatory:
///         - row (&Row): The row.
///         - labelWidth (usize): Width of the label column.
/// Returns:
///     String: e.g. "PC name  DESKTOP-4K2Q9".
fn rowText(row: &Row, labelWidth: usize) -> String {
    if row.label.is_empty() {
        return row.value.clone();
    }

    format!("{}{GAP}{}", pad(&row.label, labelWidth), row.value)
}

/// The width of the widest label.
///
/// Parameters:
///     Mandatory:
///         - rows (&[Row]): A list.
/// Returns:
///     usize: 0 when no row has a label.
fn labelWidth(rows: &[Row]) -> usize {
    rows.iter()
        .map(|each| width(&each.label))
        .max()
        .unwrap_or(0)
}

/// Text in a colour.
///
/// Parameters:
///     Mandatory:
///         - color (&str): A colour sequence, or empty for the console's own.
///         - text (&str): Plain text.
/// Returns:
///     String: The text wrapped in the colour and a reset.
fn paint(color: &str, text: &str) -> String {
    if color.is_empty() || text.is_empty() {
        return text.into();
    }

    format!("{color}{text}{RESET}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strip colour and cursor sequences, leaving what a person sees.
    fn plain(frame: &str) -> String {
        let mut text = String::new();
        let mut isInSequence = false;
        for eachChar in frame.chars() {
            match eachChar {
                '\x1b' => isInSequence = true,
                letter if isInSequence && letter.is_ascii_alphabetic() => isInSequence = false,
                _ if isInSequence => {}
                other => text.push(other),
            }
        }
        text
    }

    #[test]
    fn selectedRowIsMarkedAndDetailed() {
        let view = View::new(
            "Title",
            vec![
                Row::new("A", "one", "About A"),
                Row::new("BBB", "two", "About BBB"),
            ],
            "Esc back",
        );
        let mut list = List::default();
        list.selected = 1;
        let lines: Vec<String> = plain(&frame(&view, &mut list, 40, 20))
            .split("\r\n")
            .map(|each| each.trim_end().to_string())
            .collect();
        assert_eq!(
            lines,
            [
                "Title",
                "",
                "  A    one",
                "> BBB  two",
                "",
                "About BBB",
                "",
                "Esc back"
            ]
        );
    }

    #[test]
    fn longListsScrollAndSayWhere() {
        let rows = (0..30)
            .map(|index| Row::new("", format!("Item {index}"), ""))
            .collect();
        let view = View::new("Title", rows, "↑↓");
        let mut list = List::default();
        list.selected = 29;
        let text = plain(&frame(&view, &mut list, 40, 10));
        assert_eq!(text.split("\r\n").count(), 10);
        assert!(text.contains("> Item 29"));
        assert!(text.contains("line 30 / 30"));
    }
}
