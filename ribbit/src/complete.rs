// Tab completion at the shell prompt.

use alloc::vec::Vec;
use core::cmp::Ordering;

// The names that start with token `word`, sorted and ignoring case.
pub fn matches<'a>(word: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut found: Vec<&str> = names.into_iter().filter(|name| starts_with(name, word)).collect();
    sort(&mut found);
    found
}

// Sorts names alphabetically, ignoring case.
pub fn sort(names: &mut [&str]) {
    for i in 1..names.len() {
        let mut j = i;
        while j > 0 && order(names[j - 1], names[j]) == Ordering::Greater {
            names.swap(j - 1, j);
            j -= 1;
        }
    }
}

// Which of `count` matches a Tab press will show next.
pub fn next(at: Option<usize>, count: usize, back: bool) -> usize {
    match (at, back) {
        (None, false) => 0,
        (None, true) => count - 1,
        (Some(at), false) => (at + 1) % count,
        (Some(at), true) => (at + count - 1) % count,
    }
}

// Whether `name` starts with `word`, ignoring case.
fn starts_with(name: &str, word: &str) -> bool {
    name.as_bytes().get(..word.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(word.as_bytes()))
}

// The comparison of `a` and `b` alphabetically, ignoring case.
fn order(a: &str, b: &str) -> Ordering {
    a.bytes().map(|byte| byte.to_ascii_lowercase())
        .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
}
