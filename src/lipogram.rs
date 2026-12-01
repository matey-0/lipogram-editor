use std::collections::HashSet;

/// A case-insensitive set of forbidden characters.
#[derive(Clone, Debug, Default)]
pub struct ForbiddenSet {
    chars: HashSet<char>,
    display: Vec<char>,
}

impl ForbiddenSet {
    /// Parses comma- or whitespace-separated letters. Case variants are folded
    /// together, so `e, E` becomes a single forbidden letter.
    pub fn parse(input: &str) -> Self {
        let mut chars = HashSet::new();
        let mut display = Vec::new();
        let mut seen = HashSet::new();

        for ch in input.chars() {
            if ch.is_whitespace() || ch == ',' {
                continue;
            }

            let key = ch.to_lowercase().next().unwrap_or(ch);
            if seen.insert(key) {
                display.push(key);
            }

            chars.insert(ch);
            chars.extend(ch.to_lowercase());
            chars.extend(ch.to_uppercase());
        }

        display.sort_unstable();

        Self { chars, display }
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn len(&self) -> usize {
        self.display.len()
    }

    pub fn contains(&self, ch: char) -> bool {
        if self.chars.contains(&ch) {
            return true;
        }

        ch.to_lowercase().any(|lower| self.chars.contains(&lower))
            || ch.to_uppercase().any(|upper| self.chars.contains(&upper))
    }

    pub fn display_string(&self) -> String {
        self.display
            .iter()
            .map(|ch| ch.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Returns merged character ranges (start, end) that contain forbidden
/// characters. Adjacent forbidden characters are merged into one range.
pub fn find_ranges(text: &str, forbidden: &ForbiddenSet) -> Vec<(i32, i32)> {
    let mut ranges = Vec::new();
    let mut run_start = None;

    for (index, ch) in text.chars().enumerate() {
        if forbidden.contains(ch) {
            if run_start.is_none() {
                run_start = Some(index as i32);
            }
        } else if let Some(start) = run_start.take() {
            ranges.push((start, index as i32));
        }
    }

    if let Some(start) = run_start {
        ranges.push((start, text.chars().count() as i32));
    }

    ranges
}

pub fn count_forbidden(text: &str, forbidden: &ForbiddenSet) -> usize {
    text.chars().filter(|ch| forbidden.contains(*ch)).count()
}

#[derive(Clone, Debug)]
pub struct Stats {
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
    pub forbidden: usize,
    pub letters: [u32; 26],
}

pub fn stats(text: &str, forbidden: &ForbiddenSet) -> Stats {
    let mut letters = [0u32; 26];
    let mut forbidden_count = 0;

    for ch in text.chars() {
        if forbidden.contains(ch) {
            forbidden_count += 1;
        }
        if ch.is_ascii_alphabetic() {
            let index = (ch.to_ascii_lowercase() as u8 - b'a') as usize;
            letters[index] += 1;
        }
    }

    Stats {
        chars: text.chars().count(),
        words: text.split_whitespace().count(),
        lines: text.split('\n').count(),
        forbidden: forbidden_count,
        letters,
    }
}

fn chars_eq_ignore_case(left: char, right: char) -> bool {
    left == right || left.to_lowercase().eq(right.to_lowercase())
}

/// Finds character ranges for a search query. Character offsets match
/// `GtkTextIter` offsets, which are also character based.
pub fn find_matches(text: &str, query: &str, match_case: bool) -> Vec<(i32, i32)> {
    if query.is_empty() {
        return Vec::new();
    }

    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();

    if needle.len() > haystack.len() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    for start in 0..=haystack.len() - needle.len() {
        let is_match = needle.iter().enumerate().all(|(offset, query_char)| {
            let text_char = haystack[start + offset];
            if match_case {
                text_char == *query_char
            } else {
                chars_eq_ignore_case(text_char, *query_char)
            }
        });

        if is_match {
            matches.push((start as i32, (start + needle.len()) as i32));
        }
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_is_case_insensitive_and_deduplicated() {
        let set = ForbiddenSet::parse("e, E t,a");
        assert!(set.contains('e'));
        assert!(set.contains('E'));
        assert!(set.contains('t'));
        assert!(set.contains('T'));
        assert!(set.contains('a'));
        assert!(!set.contains('x'));
        assert_eq!(set.len(), 3);
        assert_eq!(set.display_string(), "a, e, t");
    }

    #[test]
    fn parsing_handles_unicode_case() {
        let set = ForbiddenSet::parse("é");
        assert!(set.contains('É'));
        assert!(set.contains('é'));
    }

    #[test]
    fn ranges_merge_adjacent_characters() {
        let set = ForbiddenSet::parse("e");
        assert_eq!(
            find_ranges("delete the bee", &set),
            vec![(1, 2), (3, 4), (5, 6), (9, 10), (12, 14)]
        );
    }

    #[test]
    fn filtering_removes_and_counts() {
        let set = ForbiddenSet::parse("e");
        let (filtered, blocked) = (
            "Hello there"
                .chars()
                .filter(|ch| !set.contains(*ch))
                .collect::<String>(),
            count_forbidden("Hello there", &set),
        );
        assert_eq!(filtered, "Hllo thr");
        assert_eq!(blocked, 3);
    }

    #[test]
    fn stats_count_words_and_letters() {
        let set = ForbiddenSet::parse("e");
        let stats = stats("One two\nthree", &set);
        assert_eq!(stats.chars, 13);
        assert_eq!(stats.words, 3);
        assert_eq!(stats.lines, 2);
        assert_eq!(stats.forbidden, 3);
        assert_eq!(stats.letters[4], 3); // e
    }

    #[test]
    fn search_respects_case_option() {
        assert_eq!(find_matches("Hello hello", "hello", false).len(), 2);
        assert_eq!(find_matches("Hello hello", "hello", true).len(), 1);
        assert_eq!(find_matches("abc", "abcd", false), Vec::new());
    }
}
