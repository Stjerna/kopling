//! Finding by letters in order, like `rpk` in `RepoPicker`: the repo
//! picker and find-a-file both use it. No GPUI.
//!
//! Places in a text are counted in chars, not bytes.

/// Where a query's letters land in a text, and how good the fit is.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub score: f64,
    /// The places of the letters that matched, in chars, in order.
    pub hits: Vec<usize>,
}

const BREAKS: &str = "/\\._- ";

/// A char in lower case, one for one, so places stay the same.
fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn word_start(text: &[char], i: usize) -> bool {
    if i == 0 || BREAKS.contains(text[i - 1]) {
        return true;
    }
    // A capital after a small letter starts a word: `RepoPicker`.
    text[i] != lower(text[i]) && text[i - 1] == lower(text[i - 1])
}

/// Whether `q` from letter `j` on appears in `t` from `i` on.
fn fits(t: &[char], q: &[char], mut j: usize, i: usize) -> bool {
    for &c in t.iter().skip(i) {
        if j == q.len() {
            break;
        }
        if c == q[j] {
            j += 1;
        }
    }
    j == q.len()
}

/// Matches when the query's letters appear in the text in order, like
/// `rpk` in `RepoPicker`. Case and spaces in the query don't count.
/// Letters in a row, at the start of a word, or in the last part of a
/// path score higher. `None` when it doesn't match.
pub fn fuzzy(query: &str, text: &str) -> Option<Match> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(lower)
        .collect();
    if q.is_empty() {
        return Some(Match {
            score: 0.0,
            hits: Vec::new(),
        });
    }
    let original: Vec<char> = text.chars().collect();
    let t: Vec<char> = original.iter().map(|&c| lower(c)).collect();
    let name_from = original
        .iter()
        .rposition(|&c| c == '/' || c == '\\')
        .map_or(0, |i| i + 1);
    let mut best: Option<Match> = None;
    // Try each place the first letter shows, then take the rest greedily.
    for start in (0..t.len()).filter(|&i| t[i] == q[0]) {
        let mut hits = vec![start];
        let (mut i, mut j) = (start + 1, 1);
        while j < q.len() && i < t.len() {
            if t[i] != q[j] {
                i += 1;
                continue;
            }
            // Skip ahead to a word start with the same letter, if the rest
            // still fits after it.
            if !word_start(&original, i)
                && hits.last() != Some(&(i - 1))
                && let Some(k) = (i + 1..t.len()).find(|&k| {
                    t[k] == q[j] && word_start(&original, k) && fits(&t, &q, j + 1, k + 1)
                })
            {
                i = k;
            }
            hits.push(i);
            j += 1;
            i += 1;
        }
        if hits.len() < q.len() {
            break;
        }
        let mut score = 0.0;
        for (k, &at) in hits.iter().enumerate() {
            score += 1.0;
            if k > 0 && at == hits[k - 1] + 1 {
                score += 5.0;
            } else if k > 0 {
                score -= ((at - hits[k - 1]).min(10)) as f64 / 5.0;
            }
            if word_start(&original, at) {
                score += 8.0;
            }
            if at >= name_from {
                score += 3.0;
            }
        }
        // Shorter texts win ties.
        score -= original.len() as f64 / 100.0;
        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(Match { score, hits });
        }
    }
    best
}

/// One item that matched, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Found<T> {
    pub item: T,
    pub hits: Vec<usize>,
}

/// The items that match, best first. With no query, all of them as they
/// were.
pub fn fuzzy_filter<T: Clone>(
    items: &[T],
    query: &str,
    text: impl Fn(&T) -> &str,
) -> Vec<Found<T>> {
    if query.trim().is_empty() {
        return items
            .iter()
            .map(|item| Found {
                item: item.clone(),
                hits: Vec::new(),
            })
            .collect();
    }
    let mut found: Vec<(f64, Found<T>)> = items
        .iter()
        .filter_map(|item| {
            let m = fuzzy(query, text(item))?;
            Some((
                m.score,
                Found {
                    item: item.clone(),
                    hits: m.hits,
                },
            ))
        })
        .collect();
    // Stable: equal scores keep their order.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().map(|(_, f)| f).collect()
}

/// Where the matched letters are in `text`, as byte ranges, to draw
/// them in the accent color. Letters next to each other make one range.
pub fn spans(text: &str, hits: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, (at, c)) in text.char_indices().enumerate() {
        if !hits.contains(&i) {
            continue;
        }
        match spans.last_mut() {
            Some(last) if last.end == at => last.end = at + c.len_utf8(),
            _ => spans.push(at..at + c.len_utf8()),
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::{fuzzy, fuzzy_filter, spans};

    fn hits(query: &str, text: &str) -> Option<Vec<usize>> {
        fuzzy(query, text).map(|m| m.hits)
    }

    #[test]
    fn letters_in_order_match() {
        assert_eq!(hits("rpk", "RepoPicker"), Some(vec![0, 4, 7]));
        assert_eq!(hits("abc", "a-b-c"), Some(vec![0, 2, 4]));
    }

    #[test]
    fn letters_out_of_order_dont() {
        assert_eq!(hits("kpr", "RepoPicker"), None);
        assert_eq!(hits("zz", "RepoPicker"), None);
        assert_eq!(hits("repos", "repo"), None);
    }

    #[test]
    fn case_and_spaces_in_the_query_dont_count() {
        assert_eq!(hits("R P", "repopicker"), hits("rp", "repopicker"));
        assert!(fuzzy("KOPLING", "kopling").is_some());
    }

    #[test]
    fn an_empty_query_matches_everything() {
        assert_eq!(
            fuzzy("  ", "anything"),
            Some(super::Match {
                score: 0.0,
                hits: vec![]
            })
        );
    }

    #[test]
    fn it_jumps_to_a_word_start() {
        // `p` at the start of `picker`, not the one in `repo`.
        assert_eq!(hits("rp", "repo_picker"), Some(vec![0, 5]));
        // Unless the rest no longer fits after it.
        assert_eq!(hits("rpo", "repo_picker"), Some(vec![0, 2, 3]));
    }

    #[test]
    fn letters_in_a_row_score_higher() {
        let row = fuzzy("abc", "abcxyz").unwrap().score;
        let apart = fuzzy("abc", "axbycz").unwrap().score;
        assert!(row > apart);
    }

    #[test]
    fn the_last_part_of_a_path_scores_higher() {
        let name = fuzzy("main", "src/lib/main.rs").unwrap().score;
        let folder = fuzzy("main", "main/lib/app.rs").unwrap().score;
        assert!(name > folder);
    }

    #[test]
    fn shorter_texts_win_ties() {
        let short = fuzzy("app", "app").unwrap().score;
        let long = fuzzy("app", "app-with-a-long-name").unwrap().score;
        assert!(short > long);
    }

    #[test]
    fn places_are_chars_not_bytes() {
        assert_eq!(hits("ab", "äab"), Some(vec![1, 2]));
        assert_eq!(hits("öb", "Öb"), Some(vec![0, 1]));
    }

    #[test]
    fn filter_keeps_the_order_with_no_query() {
        let items = ["b", "a", "c"];
        let found = fuzzy_filter(&items, " ", |s| s);
        let order: Vec<_> = found.iter().map(|f| f.item).collect();
        assert_eq!(order, ["b", "a", "c"]);
    }

    #[test]
    fn filter_drops_misses_and_puts_the_best_first() {
        let items = ["canvas-review", "kopling", "my-kopling-fork", "other"];
        let found = fuzzy_filter(&items, "kop", |s| s);
        let order: Vec<_> = found.iter().map(|f| f.item).collect();
        assert_eq!(order, ["kopling", "my-kopling-fork"]);
        assert_eq!(found[0].hits, vec![0, 1, 2]);
    }

    #[test]
    fn spans_are_bytes_and_join_up() {
        assert_eq!(spans("repo", &[0, 1, 3]), vec![0..2, 3..4]);
        assert!(spans("repo", &[]).is_empty());
        // `ä` takes two bytes.
        assert_eq!(spans("äb", &[0, 1]), vec![0..3]);
    }
}
