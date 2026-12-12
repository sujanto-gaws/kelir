//! Nothing fallible stands between a commit and its audit call ([#1061]).
//!
//! **What went wrong.** A write committed, then ran another statement with
//! `?`, then wrote its audit row. When that statement failed the change was
//! stored, the request answered 500, and the audit row was never written:
//! `update_user`'s and `update_tenant`'s revokes, `delete_party`'s history row,
//! `sign_in`'s count reset, and fifteen reads back on the pool. Coding Standard
//! §2.8 says the audit call comes after the commit; nothing said what may come
//! between, and nothing checked it.
//!
//! [`no_question_mark_stands_between_a_commit_and_its_audit`] reads every
//! `.rs` file under `src/modules`. For each `.commit().await?`, it reads
//! forward from that `?` to the first audit call (`record_or_warn`,
//! `audit::record(` or `.record(`) or, if none comes, to the end of the
//! function, and refuses any `?` or `return Err` in between. Comments, strings
//! and character literals are blanked first, so a `?` in prose or in SQL is
//! not one.
//!
//! # What this does not read
//!
//! - **A write with no `.commit()`**: an autocommit on the pool, followed by a
//!   `?` and an audit. `deactivate_user` and `delete_tenant` had that shape,
//!   and now commit a transaction. `commit_then_audit.rs`'s `ReadFault` and
//!   `WriteFault` tests reach a site by what it does, not by its text.
//! - **A commit written another way**: `.commit().await.map_err(…)?`, or a
//!   commit inside a helper the service calls.
//! - **A call that cannot fail but panics**, or an `.unwrap()`.
//! - `src` outside `modules`: `db.rs`, the workers' own loops, `main.rs`.
//!
//! # Seen to fail (coding standard §2.9)
//!
//! **Seen red, 2026-12-12**, with a scratch edit restoring two of the shapes
//! #1061 removed, each alone: `sign_in`'s `record_successful_login(…).await?`
//! after its commit, and `deactivate_user` committing its soft delete before a
//! `revoke_all_for_user(&state.pool, …).await?`. Each named its file, line and
//! function. [`the_reader_finds_a_question_mark_and_nothing_else`] holds the
//! reader to a `?` on the commit's own line, and to none in a comment or a
//! string.
//!
//! [#1061]: https://github.com/sujanto-gaws/kelir/issues/1061

use std::fs;
use std::path::{Path, PathBuf};

fn modules_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("modules")
}

fn rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("the directory reads") {
        let path = entry.expect("an entry").path();

        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// `source` with every comment, string literal and character literal blanked
/// to spaces, line breaks kept, so that offsets and line numbers still hold.
fn code_only(source: &str) -> Vec<char> {
    let text: Vec<char> = source.chars().collect();
    let mut out = text.clone();
    let blank = |out: &mut Vec<char>, from: usize, to: usize| {
        for c in out.iter_mut().take(to).skip(from) {
            if *c != '\n' {
                *c = ' ';
            }
        }
    };

    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let next = text.get(i + 1).copied();

        // A line comment, doc comments included.
        if c == '/' && next == Some('/') {
            let end = text[i..]
                .iter()
                .position(|&c| c == '\n')
                .map_or(text.len(), |at| i + at);
            blank(&mut out, i, end);
            i = end;
            continue;
        }

        // A block comment, which nests.
        if c == '/' && next == Some('*') {
            let mut depth = 0;
            let mut j = i;
            while j < text.len() {
                if text[j] == '/' && text.get(j + 1) == Some(&'*') {
                    depth += 1;
                    j += 2;
                } else if text[j] == '*' && text.get(j + 1) == Some(&'/') {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            blank(&mut out, i, j);
            i = j;
            continue;
        }

        // A raw string, `r"…"`, `r#"…"#`, `br#"…"#`, not part of an identifier.
        let starts_word = i == 0 || !(text[i - 1].is_alphanumeric() || text[i - 1] == '_');
        let raw_at = if c == 'r' && starts_word {
            Some(i + 1)
        } else if c == 'b' && next == Some('r') && starts_word {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_at {
            let mut hashes = 0;
            while text.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if text.get(j) == Some(&'"') {
                let mut k = j + 1;
                loop {
                    if k >= text.len() {
                        break;
                    }
                    if text[k] == '"' && (1..=hashes).all(|h| text.get(k + h) == Some(&'#')) {
                        k += 1 + hashes;
                        break;
                    }
                    k += 1;
                }
                blank(&mut out, i, k);
                i = k;
                continue;
            }
        }

        // An ordinary or byte string.
        if c == '"' {
            let mut k = i + 1;
            while k < text.len() && text[k] != '"' {
                if text[k] == '\\' {
                    k += 1;
                }
                k += 1;
            }
            blank(&mut out, i, k + 1);
            i = k + 1;
            continue;
        }

        // A character literal, and not a lifetime: `'x'`, `'\n'`, `'\u{1F600}'`.
        if c == '\'' {
            let close = if next == Some('\\') {
                text[i + 2..]
                    .iter()
                    .position(|&c| c == '\'')
                    .map(|at| i + 2 + at)
            } else if text.get(i + 2) == Some(&'\'') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(close) = close {
                blank(&mut out, i, close + 1);
                i = close + 1;
                continue;
            }
        }

        i += 1;
    }

    out
}

/// Each function body in `code`, as `(name, open, close)`: the offsets of its
/// `{` and its matching `}`.
fn function_bodies(code: &[char]) -> Vec<(String, usize, usize)> {
    let text: String = code.iter().collect();
    let mut bodies = Vec::new();
    let mut search = 0;

    while let Some(at) = text[search..].find("fn ") {
        let start = search + at;
        search = start + 3;
        // A word of its own.
        if start > 0 {
            let before = text.as_bytes()[start - 1];
            if before.is_ascii_alphanumeric() || before == b'_' {
                continue;
            }
        }
        let name: String = text[start + 3..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if name.is_empty() {
            continue;
        }
        // The body opens at the first `{` after the signature; a `;` first is
        // a declaration with none.
        let rest = &text[start..];
        let Some(open) = rest.find(['{', ';']) else {
            continue;
        };
        if rest.as_bytes()[open] == b';' {
            continue;
        }
        let open = start + open;
        let mut depth = 0;
        let mut close = None;
        for (offset, c) in text[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + offset);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(close) = close {
            bodies.push((name, open, close));
        }
    }

    bodies
}

/// What stands between one commit and its audit, refused.
#[derive(Debug, PartialEq, Eq)]
struct Finding {
    function: String,
    line: usize,
    what: &'static str,
}

/// Every `?` and `return Err` between a `.commit().await?` and the next audit
/// call in its function, or the function's end when none comes.
fn findings(source: &str) -> Vec<Finding> {
    let code = code_only(source);
    let text: String = code.iter().collect();
    let bodies = function_bodies(&code);
    let line_of = |offset: usize| text[..offset].matches('\n').count() + 1;

    let mut found = Vec::new();
    let mut search = 0;
    while let Some(at) = text[search..].find(".commit()") {
        let commit = search + at;
        search = commit + ".commit()".len();

        // `.await` and the `?`, across blanks and line breaks.
        let after: String = text[search..]
            .chars()
            .filter(|c| !c.is_whitespace())
            .take(".await?".len())
            .collect();
        if after != ".await?" {
            continue;
        }
        let question = search + text[search..].find('?').expect("the commit's own `?`");
        let from = question + 1;

        // The innermost function holding the commit.
        let Some((function, _, close)) = bodies
            .iter()
            .filter(|(_, open, close)| *open < commit && commit < *close)
            .min_by_key(|(_, open, close)| close - open)
        else {
            continue;
        };

        let window = &text[from..*close];
        let audit = ["record_or_warn", "audit::record(", ".record("]
            .iter()
            .filter_map(|call| window.find(call))
            .min()
            .unwrap_or(window.len());
        let between = &window[..audit];

        for (offset, _) in between.match_indices('?') {
            found.push(Finding {
                function: function.clone(),
                line: line_of(from + offset),
                what: "`?`",
            });
        }
        for (offset, _) in between.match_indices("return Err") {
            found.push(Finding {
                function: function.clone(),
                line: line_of(from + offset),
                what: "`return Err`",
            });
        }
    }

    found
}

#[test]
fn no_question_mark_stands_between_a_commit_and_its_audit() {
    let mut files = Vec::new();
    rust_files(&modules_root(), &mut files);
    files.sort();

    let mut commits = 0;
    let mut refused = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).expect("the file reads");
        let code: String = code_only(&source).into_iter().collect();
        commits += code.matches(".commit()").count();
        for finding in findings(&source) {
            refused.push(format!(
                "{}:{} in `{}`: {} between the commit and the audit call",
                file.strip_prefix(env!("CARGO_MANIFEST_DIR"))
                    .unwrap_or(file)
                    .display(),
                finding.line,
                finding.function,
                finding.what,
            ));
        }
    }

    // A reader that found no commit would pass everything.
    assert!(
        commits >= 50,
        "only {commits} commits under src/modules: the reader is not reading"
    );
    assert!(
        refused.is_empty(),
        "a fallible step between a commit and its audit loses the audit row when it fails \
         (Coding Standard §2.8, #1061):\n{}",
        refused.join("\n")
    );
}

#[test]
fn the_reader_finds_a_question_mark_and_nothing_else() {
    let refused = |source: &str| {
        findings(source)
            .into_iter()
            .map(|finding| (finding.line, finding.what))
            .collect::<Vec<_>>()
    };

    // On the commit's own line, and on a later one.
    assert_eq!(
        refused(
            "fn a() {\n    tx.commit().await?; revoke(&pool).await?;\n    \
             audit::record_or_warn(&pool, e).await;\n}\n"
        ),
        vec![(2, "`?`")]
    );
    assert_eq!(
        refused(
            "fn a() {\n    tx.commit()\n        .await?;\n    if bad {\n        \
             return Err(e);\n    }\n    after.record(&pool, ip).await;\n}\n"
        ),
        vec![(5, "`return Err`")]
    );
    // To the end of the function when no audit follows.
    assert_eq!(
        refused("fn a() {\n    tx.commit().await?;\n    load(&pool).await\n}\nfn b() { x()? }\n"),
        vec![]
    );
    assert_eq!(
        refused("fn a() {\n    tx.commit().await?;\n    Ok(load(&pool).await?)\n}\n"),
        vec![(3, "`?`")]
    );
    // Prose, strings and characters hold no `?`; after the audit is not between.
    assert_eq!(
        refused(
            "fn a() {\n    tx.commit().await?; // why?\n    /* or? */ let s = \"a?b\";\n    \
             let r = r#\"x?\"#; let c = '?';\n    audit::record(&pool, e).await;\n    \
             next()?;\n}\n"
        ),
        vec![]
    );
    // A lifetime is not a character literal.
    assert_eq!(
        refused("fn a<'e>(x: &'e str) {\n    tx.commit().await?;\n    y()?;\n}\n"),
        vec![(3, "`?`")]
    );
}
