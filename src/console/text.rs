//! Text measured in console columns: East Asian wide characters (an iPad named in Chinese,
//! say) take two, so a line is cut and padded by what it shows, not by its characters.

/// How many columns text takes.
///
/// Parameters:
///     Mandatory:
///         - text (&str): Plain text, no colour codes.
/// Returns:
///     usize: e.g. 2 for "AB", 6 for "AB設定".
pub fn width(text: &str) -> usize {
    text.chars().map(charWidth).sum()
}

/// Cut text to fit, ending in "..." when something was cut off.
///
/// Parameters:
///     Mandatory:
///         - text (&str): Plain text.
///         - columns (usize): The most it may take.
/// Returns:
///     String: The text, or its start and "..." within `columns`.
/// Example:
///     ("NVIDIA GeForce", 10) -> "NVIDIA ..."
pub fn cut(text: &str, columns: usize) -> String {
    if width(text) <= columns {
        return text.into();
    }
    let budget = columns.saturating_sub(3);
    let mut used = 0;
    let mut end = 0;
    for (index, eachChar) in text.char_indices() {
        used += charWidth(eachChar);
        if used > budget {
            break;
        }
        end = index + eachChar.len_utf8();
    }

    format!("{}{}", &text[..end], &"..."[..columns.min(3)])
}

/// Pad text with spaces to a width.
///
/// Parameters:
///     Mandatory:
///         - text (&str): Plain text.
///         - columns (usize): The width to reach.
/// Returns:
///     String: The text and enough spaces; unchanged when already as wide.
pub fn pad(text: &str, columns: usize) -> String {
    let missing = columns.saturating_sub(width(text));

    format!("{text}{}", " ".repeat(missing))
}

/// Break text into lines that fit, at line breaks and at the last space before a line is
/// full. A word longer than a line, or text with no spaces such as Chinese, breaks where
/// the line is full.
///
/// Parameters:
///     Mandatory:
///         - text (&str): Plain text, may hold "\n".
///         - columns (usize): The width of a line.
/// Returns:
///     Vec<String>: The lines; none for empty text.
/// Example:
///     ("one two three", 8) -> ["one two", "three"]
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for eachParagraph in text.split('\n').filter(|each| !each.is_empty()) {
        let mut line = String::new();
        let mut used = 0;
        for eachChar in eachParagraph.chars() {
            let charColumns = charWidth(eachChar);
            if used + charColumns > columns && !line.is_empty() {
                // The word being written moves down whole; a space at the break is dropped.
                let carried = match line.rfind(' ') {
                    Some(space) if eachChar != ' ' => line.split_off(space + 1),
                    _ => String::new(),
                };
                lines.push(line.trim_end().to_string());
                line = carried;
                used = width(&line);
                if eachChar == ' ' {
                    continue;
                }
            }
            line.push(eachChar);
            used += charColumns;
        }
        lines.push(line);
    }

    lines
}

/// How many columns one character takes.
///
/// Parameters:
///     Mandatory:
///         - character (char): Any character.
/// Returns:
///     usize: 2 for East Asian wide characters, 0 for control characters, otherwise 1.
fn charWidth(character: char) -> usize {
    match u32::from(character) {
        0..0x20 | 0x7F..0xA0 => 0,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wideCharactersTakeTwoColumns() {
        assert_eq!(width("AB設定"), 6);
        assert_eq!(width("ヾ(*´∀ ˋ*)ﾉ"), 11);
    }

    #[test]
    fn longTextIsCutWithDots() {
        assert_eq!(cut("NVIDIA GeForce", 10), "NVIDIA ...");
        assert_eq!(cut("顯示卡名稱", 7), "顯示...");
        assert_eq!(cut("短", 7), "短");
    }

    #[test]
    fn paddingCountsColumns() {
        assert_eq!(pad("設定", 6), "設定  ");
    }

    #[test]
    fn wrapBreaksFullLines() {
        assert_eq!(wrap("one two three", 8), ["one two", "three"]);
        assert_eq!(wrap("abc defgh", 6), ["abc", "defgh"]);
        assert_eq!(wrap("abcdefgh", 5), ["abcde", "fgh"]);
        assert_eq!(wrap("一二三四五", 4), ["一二", "三四", "五"]);
        assert_eq!(wrap("a\nb", 10), ["a", "b"]);
        assert!(wrap("", 10).is_empty());
    }
}
