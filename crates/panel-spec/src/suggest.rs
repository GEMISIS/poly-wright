//! Near-name suggestions for unknown ids: "did you mean ...?".
//!
//! Distances are optimal string alignment edit distances by `char`, so a
//! swap of two neighbours (`titel` for `title`) is one edit.

/// The most suggestions [`near`] returns.
pub const MAX_SUGGESTIONS: usize = 3;

/// The candidate closest to `word` by edit distance, when it is close
/// enough to be a likely typo (at most a third of `word`'s length, and at
/// least 1).
pub fn closest<'a>(word: &str, candidates: &[&'a str]) -> Option<&'a str> {
    near(word, candidates).first().copied()
}

/// `did you mean "x"?` for the [`closest`] candidate, if any.
pub fn did_you_mean(word: &str, candidates: &[&str]) -> Option<String> {
    closest(word, candidates).map(|c| format!("did you mean {c:?}?"))
}

/// Up to [`MAX_SUGGESTIONS`] candidates close to `word`, nearest first
/// (ties in the candidates' order). A candidate that contains `word`, or
/// that `word` contains, counts as close too, so `sprite` suggests
/// `game.sprite`.
pub fn near<'a>(word: &str, candidates: &[&'a str]) -> Vec<&'a str> {
    let limit = (word.chars().count() / 3).max(1);
    let mut scored: Vec<(usize, usize, &'a str)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| **candidate != word)
        .filter_map(|(index, candidate)| {
            let d = distance(word, candidate);
            let contains =
                !word.is_empty() && (candidate.contains(word) || word.contains(*candidate));
            (d <= limit || contains).then_some((d, index, *candidate))
        })
        .collect();
    scored.sort();
    let mut seen = std::collections::BTreeSet::new();
    scored.retain(|(_, _, candidate)| seen.insert(*candidate));
    scored
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, _, candidate)| candidate)
        .collect()
}

/// [`near`] over owned names, as owned strings.
pub fn near_owned(word: &str, candidates: &[String]) -> Vec<String> {
    let borrowed: Vec<&str> = candidates.iter().map(String::as_str).collect();
    near(word, &borrowed)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The edit distance between `a` and `b`, by chars, counting a swap of
/// two neighbours as one edit (optimal string alignment).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut rows: Vec<Vec<usize>> = (0..=a.len())
        .map(|i| (0..=b.len()).map(|j| if i == 0 { j } else { i }).collect())
        .collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos_find_their_word() {
        assert_eq!(distance("titel", "title"), 1);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(closest("titel", &["title", "type"]), Some("title"));
        assert_eq!(closest("zzzzzz", &["title"]), None);
        assert_eq!(
            did_you_mean("view.tabel", &["view.table", "view.tree"]),
            Some("did you mean \"view.table\"?".to_owned())
        );
        assert_eq!(did_you_mean("q", &[]), None);
    }

    #[test]
    fn near_ranks_and_caps() {
        let names = ["game.sprite", "sprite", "sprit", "spirte", "sprites", "x"];
        assert_eq!(near("sprite", &names), vec!["sprit", "spirte", "sprites"]);
        assert_eq!(near("", &["a"]), vec!["a"]);
        assert_eq!(near("abc", &["abc"]), Vec::<&str>::new());
        assert_eq!(near("ab", &["ab", "xab", "xab"]), vec!["xab"]);
        assert_eq!(
            near_owned("sprite", &["game.sprite".to_owned()]),
            vec!["game.sprite".to_owned()]
        );
    }
}
