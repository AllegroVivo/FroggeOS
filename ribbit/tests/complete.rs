// Tab completion: which names a word could become, sorted ignoring case,
// and which one Tab shows next.

use ribbit::complete::{matches, next, sort};

// Names as the shell gives them, with a '/' after each directory's.
const NAMES: [&str; 6] = ["rmdir", "README.txt", "docs/", "rm", "Data/", "readme2.txt"];

#[test]
fn a_word_matches_the_names_it_starts_ignoring_case() {
    assert_eq!(matches("rm", NAMES), ["rm", "rmdir"]);
    assert_eq!(matches("REA", NAMES), ["README.txt", "readme2.txt"]);
    assert_eq!(matches("d", NAMES), ["Data/", "docs/"]);
    // A whole name matches itself, and a longer word matches nothing.
    assert_eq!(matches("docs/", NAMES), ["docs/"]);
    assert_eq!(matches("rmdirs", NAMES), Vec::<&str>::new());
    assert_eq!(matches("x", NAMES), Vec::<&str>::new());
}

#[test]
fn an_empty_word_matches_every_name() {
    assert_eq!(matches("", NAMES), ["Data/", "docs/", "README.txt", "readme2.txt", "rm", "rmdir"]);
}

#[test]
fn names_sort_alphabetically_ignoring_case() {
    let mut names = ["mv", "Zeta", "cat", "Alpha", "cd", "beta"];
    sort(&mut names);
    assert_eq!(names, ["Alpha", "beta", "cat", "cd", "mv", "Zeta"]);
    // A name comes before the longer ones it starts.
    let mut names = ["rmdir", "rm"];
    sort(&mut names);
    assert_eq!(names, ["rm", "rmdir"]);
    let mut none: [&str; 0] = [];
    sort(&mut none);
}

#[test]
fn tab_goes_round_the_matches_and_shift_tab_goes_back() {
    // Tab starts at the first match and goes round.
    assert_eq!(next(None, 3, false), 0);
    assert_eq!(next(Some(0), 3, false), 1);
    assert_eq!(next(Some(2), 3, false), 0);
    // Shift+Tab starts at the last and goes back round.
    assert_eq!(next(None, 3, true), 2);
    assert_eq!(next(Some(2), 3, true), 1);
    assert_eq!(next(Some(0), 3, true), 2);
    // With one match, both stay on it.
    assert_eq!(next(Some(0), 1, false), 0);
    assert_eq!(next(Some(0), 1, true), 0);
}
