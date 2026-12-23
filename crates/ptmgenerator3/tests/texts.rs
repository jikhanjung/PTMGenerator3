//! Every text the window shows must have a Korean translation, and no translation may be
//! left over. The sources are searched for text literals in calls that translate them.

use std::collections::BTreeSet;

use ptmgenerator3_core::i18n::KOREAN;

const SOURCES: [&str; 3] = [
    include_str!("../src/app.rs"),
    include_str!("../src/dialogs.rs"),
    include_str!("../src/preview.rs"),
];

#[test]
fn texts_and_translations_match() {
    let mut used = BTreeSet::new();
    let literals: BTreeSet<String> = SOURCES.iter().flat_map(|s| literals(s)).collect();
    for (english, _) in KOREAN {
        assert!(literals.contains(*english), "no longer used: {english:?}");
        used.insert((*english).to_owned());
    }
    for source in SOURCES {
        for call in ["t(", "text(", "number(", "report_io("] {
            for (at, _) in source.match_indices(call) {
                // Only a call whose first argument is a literal; `cell(` ends in no `t(`.
                let before = source[..at].chars().next_back().unwrap_or(' ');
                let after = source[at + call.len()..].trim_start();
                if after.starts_with('"') && !before.is_alphanumeric() && before != '_' {
                    let text = literals_in_order(after).remove(0);
                    assert!(used.contains(&text), "no Korean for {text:?}");
                }
            }
        }
    }
}

fn literals(source: &str) -> BTreeSet<String> {
    literals_in_order(source).into_iter().collect()
}

/// The plain string literals of a source file. Good enough for these files: they hold no raw
/// strings, and no quote in a character literal.
fn literals_in_order(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in source
        .split('\n')
        .filter(|l| !l.trim_start().starts_with("//"))
    {
        let mut characters = line.chars();
        while characters.by_ref().any(|c| c == '"') {
            let mut text = String::new();
            while let Some(c) = characters.next() {
                match c {
                    '"' => break,
                    '\\' => match characters.next() {
                        Some('n') => text.push('\n'),
                        Some(escaped) => text.push(escaped),
                        None => {}
                    },
                    c => text.push(c),
                }
            }
            found.push(text);
        }
    }
    found
}
