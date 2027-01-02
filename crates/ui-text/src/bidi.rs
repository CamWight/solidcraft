//! Right-to-left interface text. egui shapes each run of one font with harfrust, which draws a
//! run of Hebrew letters right to left, but it has no bidirectional layout: the runs of a line
//! (words, spaces, numbers, punctuation) are placed left to right in the order they are stored, so
//! a Hebrew sentence would show its words in the wrong order and its punctuation on the wrong
//! side. [`visual`] runs the Unicode Bidirectional Algorithm (UAX #9) over a string and returns
//! the order egui needs: the runs of the line in display order, brackets inside right-to-left
//! text mirrored, and the letters of each right-to-left run left in reading order for the shaper
//! to reverse.
//!
//! This is for translated interface text, which is stored in reading (logical) order in the
//! catalogs. Each line is its own paragraph and takes its direction from its first strong
//! character, so English text comes back unchanged. The layout itself stays left to right, and
//! text egui wraps onto several lines keeps the order of the whole string, so long right-to-left
//! messages are best kept to one line, split with `\n` or wrapped by [`wrapped_lines`].

use std::borrow::Cow;

/// Wraps a run that must stay one left-to-right unit inside right-to-left text: a left-to-right
/// override inside an isolate, so the run is placed as a whole and keeps its own order.
const UNIT_START: &str = "\u{2066}\u{202D}";
const UNIT_END: &str = "\u{202C}\u{2069}";

/// Whether `text` has a character from a right-to-left script (Hebrew, Arabic, Syriac, Thaana,
/// N'Ko, Samaritan, Mandaic and their presentation forms).
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}'))
}

/// `text` in the order egui draws correctly (see the module notes). Text without right-to-left
/// characters is returned as it is.
pub fn visual(text: &str) -> Cow<'_, str> {
    if !has_rtl(text) {
        return Cow::Borrowed(text);
    }
    let on_screen = screen_order(text);
    // The shaper reverses each run of right-to-left letters itself, so put those back in reading
    // order; everything between them stays where the algorithm placed it.
    let mut output = String::with_capacity(on_screen.len());
    let mut letters: Vec<char> = Vec::new();
    for c in on_screen.chars() {
        // Joining controls belong to the word: splitting here swaps its fragments.
        if has_rtl(c.encode_utf8(&mut [0; 4])) || matches!(c, '\u{200C}' | '\u{200D}') {
            letters.push(c);
        } else {
            output.extend(letters.drain(..).rev());
            output.push(c);
        }
    }
    output.extend(letters.drain(..).rev());
    Cow::Owned(output)
}

/// `text` as it appears on screen, read left to right: what [`visual`] makes egui draw.
pub fn screen_order(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
        }
        visual_line(line, &mut output);
    }
    output
}

/// A catalog message in display order (see [`visual`]), with each `{placeholder}` kept whole
/// where it stands, so a value substituted afterwards lands in the right place and keeps its own
/// order: a number, a file name, or a label that is already in display order.
pub fn visual_template(text: &str) -> Cow<'_, str> {
    if !has_rtl(text) || !text.contains('{') {
        return visual(text);
    }
    let mut marked = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        marked.push_str(before);
        let Some((name, remaining)) = after.split_once('}') else {
            marked.push('{');
            rest = after;
            continue;
        };
        marked.push_str(UNIT_START);
        marked.push('{');
        marked.push_str(name);
        marked.push('}');
        marked.push_str(UNIT_END);
        rest = remaining;
    }
    marked.push_str(rest);
    Cow::Owned(visual(&marked).into_owned())
}

/// The lines that right-to-left `text`, in display order (see [`visual`]), wraps to from the top down,
/// each in display order: as many words as `fits` takes, one at least, and what is left on the last when
/// there are `most`. It breaks at spaces and after `/`. Such text reads from its right end, but for the
/// words of the other direction in it, such as an English reason in an Arabic message: they keep
/// their own reading order across the lines, with the numbers beside them.
pub fn wrapped_lines(text: &str, most: usize, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let words = broken(text.trim());
    // In one line the words stand in the order they have in the whole text.
    let shown = |line: &[usize]| {
        let mut line = line.to_vec();
        line.sort_unstable();
        let joined: String = line.iter().filter_map(|at| words.get(*at).copied()).collect();
        joined.trim().to_owned()
    };
    let (mut lines, mut line) = (Vec::new(), Vec::new());
    for word in reading_order(&words) {
        line.push(word);
        if line.len() > 1 && lines.len() + 1 < most && !fits(&shown(&line)) {
            line.pop();
            lines.push(shown(&line));
            line = vec![word];
        }
    }
    if !line.is_empty() {
        lines.push(shown(&line));
    }
    lines
}

/// `text` cut where a line can break: after each run of spaces and each `/`.
fn broken(text: &str) -> Vec<&str> {
    let (mut words, mut rest) = (Vec::new(), text);
    while !rest.is_empty() {
        let end = rest.find(|c: char| c.is_whitespace() || c == '/').map_or(rest.len(), |at| {
            let after = rest.get(at..).unwrap_or_default();
            let after = after.strip_prefix('/').unwrap_or(after);
            rest.len() - after.trim_start().len()
        });
        let (word, left) = rest.split_at(end);
        words.push(word);
        rest = left;
    }
    words
}

/// The places of `words`, in display order, in the order they are read.
fn reading_order(words: &[&str]) -> Vec<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum Way {
        Right,
        Left,
        Number,
        Neither,
    }
    let ways: Vec<Way> = words
        .iter()
        .map(|word| match () {
            () if has_rtl(word) => Way::Right,
            () if word.chars().any(char::is_alphabetic) => Way::Left,
            () if word.chars().any(char::is_numeric) => Way::Number,
            () => Way::Neither,
        })
        .collect();
    // A right-to-left line starts with such a word, at its right end.
    let from_right = ways.iter().rev().find(|way| matches!(way, Way::Right | Way::Left)) == Some(&Way::Right);
    let (along, against) = if from_right { (Way::Right, Way::Left) } else { (Way::Left, Way::Right) };
    // Numbers read left to right, so in a right-to-left line they belong to the words against it.
    let ends = |way: &Way| *way == against || (from_right && *way == Way::Number);
    let mut order: Vec<usize> = (0..words.len()).collect();
    let mut at = 0;
    while let Some(way) = ways.get(at) {
        if !ends(way) {
            at += 1;
            continue;
        }
        let run: Vec<Way> = ways.iter().skip(at).copied().take_while(|way| *way != along).collect();
        let len = run.iter().rposition(ends).map_or(1, |last| last + 1);
        if run.contains(&against)
            && let Some(run) = order.get_mut(at..at + len)
        {
            run.reverse();
        }
        at += len;
    }
    if from_right {
        order.reverse();
    }
    order
}

fn visual_line(line: &str, output: &mut String) {
    // Empty paragraphs have no bidi levels. Their separators are kept by screen_order.
    if line.is_empty() {
        return;
    }
    let info = unicode_bidi::ParagraphBidiInfo::new(line, None);
    let (levels, runs) = info.visual_runs(0..line.len());
    for run in runs {
        let Some(text) = line.get(run.clone()) else { continue };
        let rtl = levels.get(run.start).is_some_and(|level| level.is_rtl());
        if rtl {
            output.extend(text.chars().rev().filter(|c| !is_control(*c)).map(mirrored));
        } else {
            output.extend(text.chars().filter(|c| !is_control(*c)));
        }
    }
}

/// Directional formatting characters: they steer the algorithm and have no glyph to draw.
fn is_control(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// The mirrored form of a paired punctuation mark drawn inside a right-to-left run (UAX #9 L4),
/// for the marks interface text uses.
fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        '≤' => '≥',
        '≥' => '≤',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_to_right_text_is_unchanged() {
        for text in ["Extrude", "Save changes to Bracket?", "Units: mm", "", "a\nb", "↖ 2 selected", "a\u{200C}b", "a\u{200D}b", "\u{200C}"] {
            assert!(matches!(visual(text), Cow::Borrowed(t) if t == text), "{text}");
        }
    }

    /// One Hebrew word is one run the shaper reverses itself; the words of a sentence swap
    /// places, so the first word ends up on the right.
    #[test]
    fn words_swap_places_and_letters_stay_in_reading_order() {
        assert_eq!(visual("שלום"), "שלום");
        assert_eq!(screen_order("שלום"), "םולש");
        assert_eq!(visual("שמור בשם"), "בשם שמור");
        assert_eq!(screen_order("שמור בשם"), "םשב רומש");
    }

    #[test]
    fn rtl_join_controls_do_not_reorder_word_fragments() {
        for word in ["باز\u{200C}یابی", "ابزار\u{200C}ها", "پیش\u{200C}فرض", "ذخیره\u{200C}شده", "واحد\u{200C}ها", "ل\u{200D}ا"]
        {
            assert_eq!(visual(word), word, "a joining control must stay inside its word");
        }
    }

    #[test]
    fn rtl_join_controls_keep_mixed_text_and_placeholders() {
        assert_eq!(visual("ابزار\u{200C}ها STEP"), "STEP ابزار\u{200C}ها");
        assert_eq!(visual("فارسی a\u{200C}b"), "a\u{200C}b فارسی");
        assert_eq!(visual_template("ابزار\u{200C}ها: {count}"), "{count} :ابزار\u{200C}ها");
    }

    #[test]
    fn numbers_units_and_latin_words_keep_their_order() {
        // "Units: mm": the colon follows the Hebrew word, so on screen it sits on its left.
        assert_eq!(visual("יחידות: mm"), "mm :יחידות");
        assert_eq!(screen_order("יחידות: mm"), "mm :תודיחי");
        assert_eq!(visual("סקיצה12"), "12סקיצה");
        assert_eq!(visual("ייצוא STEP"), "STEP ייצוא");
        assert_eq!(visual("עומק 20.5 mm"), "mm 20.5 עומק");
    }

    #[test]
    fn brackets_inside_right_to_left_text_are_mirrored() {
        // "Parameters (5)": the parentheses still open towards the number.
        assert_eq!(visual("פרמטרים (5)"), "(5) פרמטרים");
    }

    #[test]
    fn each_line_is_its_own_paragraph() {
        assert_eq!(visual("שלום עולם\nworld"), "עולם שלום\nworld");
        assert_eq!(visual("\nשלום עולם\n\nworld\n"), "\nעולם שלום\n\nworld\n");
        assert_eq!(visual_template("שלום\n\n{count}"), "שלום\n\n{count}");
        assert_eq!(screen_order("\n\n"), "\n\n");
    }

    /// Wrapped at any width, the lines from the top down hold every word once in reading order, and
    /// each fits or is a single word.
    #[test]
    fn wrapped_lines_keep_the_reading_order_at_any_width() {
        for logical in ["אחת שתיים שלוש ארבע חמש שש", "العمق 20.5 مم أقل من الحد", "שלום", ""] {
            let shown = visual(logical);
            for width in 0..=logical.chars().count() + 1 {
                let fits = |line: &str| line.chars().count() <= width;
                let lines = wrapped_lines(&shown, usize::MAX, fits);
                assert!(lines.iter().all(|line| fits(line) || !line.contains(' ')), "{logical} at {width}: {lines:?}");
                let read: Vec<&str> = lines.iter().flat_map(|line| line.split(' ').rev()).collect();
                assert_eq!(read, logical.split_whitespace().collect::<Vec<_>>(), "{logical} at {width}");
            }
        }
        assert_eq!(wrapped_lines("ב/א", usize::MAX, |_| false), ["א", "ב/"]);
        assert_eq!(wrapped_lines("ג ב א", 2, |_| false), ["א", "ג ב"], "the second line takes the rest");
    }

    /// Words of the other direction keep their own reading order over the lines (#32741): an English
    /// reason after a Hebrew word, one between two, one with numbers, and a Hebrew name in English text.
    #[test]
    fn words_of_the_other_direction_wrap_in_their_own_order() {
        for (logical, width, lines) in [
            ("לא: a half line must turn away", 12, vec!["a half :לא", "line must", "turn away"]),
            ("לא: a half line must turn away", 0, vec![":לא", "a", "half", "line", "must", "turn", "away"]),
            ("לא: a half line must turn away", 99, vec!["a half line must turn away :לא"]),
            ("לא a half line כן", 8, vec!["a לא", "half", "כן line"]),
            ("לא: at least 0.5 mm apart", 10, vec!["at :לא", "least 0.5", "mm apart"]),
            ("Rename אחת שתיים now", 10, vec!["Rename אחת", "שתיים now"]),
        ] {
            let shown = visual(logical);
            assert_eq!(wrapped_lines(&shown, usize::MAX, |line| line.chars().count() <= width), lines, "{logical} at {width}");
        }
        // Numbers with no word of the other direction beside them are read from the right, as the rest is.
        assert_eq!(wrapped_lines(&visual("מ־ 20 עד 30 40"), usize::MAX, |_| false), ["מ־", "20", "עד", "30", "40"]);
    }

    #[test]
    fn placeholders_stay_whole_where_they_stand() {
        // "Save the changes to {name}?": the question mark ends the sentence on the left.
        assert_eq!(visual_template("לשמור את השינויים ב־{name}?"), "?{name}ב־ השינויים את לשמור");
        assert_eq!(visual_template("{count} נבחרו"), "נבחרו {count}");
        assert_eq!(visual_template("Save {name}?"), "Save {name}?");
        // Unmarked, the Latin placeholder name would make the whole line left to right.
        assert_eq!(screen_order("{count} נבחרו"), "{count} ורחבנ");
        assert_eq!(visual_template("סגור {"), visual("סגור {"));
    }
}
