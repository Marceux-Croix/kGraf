//! Detecting a verify command that cannot fail on the project's code.
//!
//! The run-wide `--verify` command judges every contract. A command such as
//! `true`, `exit 0`, `echo done` or `cargo test || true` exits 0 whatever the
//! code does, so every contract is "verified" without a check. This module is
//! a pure, conservative reader of the command text: it says "cannot fail"
//! only when the exit status is 0 on every path, and says nothing for any
//! construct it does not understand (subshells, loops, functions, other
//! shells' syntax, `set -e`, `pipefail`). A real test command is never flagged.

/// What one command, or a list of them, exits with, as far as the text shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    /// Exits 0 on every path.
    AlwaysZero,
    /// Anything else, or not known.
    Unknown,
}

/// Whether `command`, run by a POSIX shell, exits 0 whatever the project holds.
pub fn cannot_fail(command: &str) -> bool {
    status_of_script(command, 0) == Status::AlwaysZero
}

/// The run-start sentence for a verify command that cannot fail, or `None`
/// for any other command.
pub fn notice_sentence(command: &str) -> Option<String> {
    cannot_fail(command).then(|| {
        format!(
            "The verify command `{}` cannot fail, so it verifies nothing: every contract that \
             finishes is reported verified. Pass a command that tests the project to check the \
             work.",
            command.trim()
        )
    })
}

/// Wrapper nesting (`sh -c 'sh -c ...'`) is read to this depth, then given up.
const MAX_DEPTH: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Word(String),
    /// `&&`, `||`, `|`, `;` or a newline.
    Op(&'static str),
}

/// Read a quoted span starting after the opening quote at `*i`; leaves `*i`
/// on the closing quote. `None` when unterminated.
fn quoted(chars: &[char], i: &mut usize, quote: char, word: &mut String) -> Option<()> {
    loop {
        match chars.get(*i)? {
            &c if c == quote => return Some(()),
            // Inside double quotes a backslash escapes only these four.
            '\\' if quote == '"' => {
                *i += 1;
                let &n = chars.get(*i)?;
                if !matches!(n, '"' | '\\' | '$' | '`') {
                    word.push('\\');
                }
                word.push(n);
            }
            &c => word.push(c),
        }
        *i += 1;
    }
}

/// Split into words and operators. `None` for syntax this reader does not
/// handle: grouping, a lone `&`, an unterminated quote, a substitution, or a
/// here-document.
fn tokenize(text: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut i = 0;
    fn flush(word: &mut String, in_word: &mut bool, out: &mut Vec<Tok>) {
        if *in_word {
            out.push(Tok::Word(std::mem::take(word)));
            *in_word = false;
        }
    }
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '\'' | '"' => {
                in_word = true;
                i += 1;
                quoted(&chars, &mut i, c, &mut word)?;
            }
            '\\' => {
                in_word = true;
                i += 1;
                match chars.get(i)? {
                    '\n' => {}
                    &n => word.push(n),
                }
            }
            '#' if !in_word => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            ' ' | '\t' | '\r' => flush(&mut word, &mut in_word, &mut out),
            '\n' | ';' => {
                // `;;` belongs to `case`.
                if c == ';' && next == Some(';') {
                    return None;
                }
                flush(&mut word, &mut in_word, &mut out);
                out.push(Tok::Op(";"));
            }
            '|' => {
                flush(&mut word, &mut in_word, &mut out);
                if next == Some('|') {
                    i += 1;
                    out.push(Tok::Op("||"));
                } else {
                    out.push(Tok::Op("|"));
                }
            }
            '&' => {
                // `2>&1` and `&>file` are redirections, kept inside the word.
                if (in_word && word.ends_with('>')) || next == Some('>') {
                    in_word = true;
                    word.push('&');
                } else if next == Some('&') {
                    flush(&mut word, &mut in_word, &mut out);
                    i += 1;
                    out.push(Tok::Op("&&"));
                } else {
                    return None;
                }
            }
            '(' | ')' | '`' => return None,
            // Braces inside a word (`${x}`) are text; a bare one groups.
            '{' | '}' if in_word => word.push(c),
            '{' | '}' => return None,
            '$' if next == Some('(') => return None,
            '<' if next == Some('<') => return None,
            _ => {
                in_word = true;
                word.push(c);
            }
        }
        i += 1;
    }
    flush(&mut word, &mut in_word, &mut out);
    Some(out)
}

fn status_of_script(script: &str, depth: u8) -> Status {
    if depth > MAX_DEPTH {
        return Status::Unknown;
    }
    let Some(tokens) = tokenize(script) else {
        return Status::Unknown;
    };
    // Statements separated by `;` or a newline: the script exits with the last.
    let statements: Vec<&[Tok]> = tokens
        .split(|t| *t == Tok::Op(";"))
        .filter(|s| !s.is_empty())
        .collect();
    let Some((last, earlier)) = statements.split_last() else {
        return Status::Unknown;
    };
    // An earlier statement may end the script itself (`exit 1; true`), turn on
    // fail-fast (`set -e`), or change what follows: read none of that.
    for statement in earlier {
        if first_word(statement).is_some_and(|w| {
            matches!(
                w,
                "exit" | "return" | "set" | "shopt" | "trap" | "exec" | "eval" | "source" | "."
            )
        }) {
            return Status::Unknown;
        }
    }
    status_of_and_or(last, depth)
}

fn first_word(statement: &[Tok]) -> Option<&str> {
    statement.iter().find_map(|t| match t {
        Tok::Word(w) if !is_assignment(w) => Some(w.as_str()),
        _ => None,
    })
}

fn is_assignment(word: &str) -> bool {
    match word.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

/// An and-or list `a && b || c`, evaluated left to right as the shell does.
fn status_of_and_or(statement: &[Tok], depth: u8) -> Status {
    let mut parts = statement.split(|t| matches!(t, Tok::Op("&&") | Tok::Op("||")));
    let ops = statement.iter().filter_map(|t| match t {
        Tok::Op(o) if *o == "&&" || *o == "||" => Some(*o),
        _ => None,
    });
    let Some(first) = parts.next() else {
        return Status::Unknown;
    };
    let mut status = status_of_pipeline(first, depth);
    for (op, part) in ops.zip(parts) {
        let next = status_of_pipeline(part, depth);
        let (a, b) = (status == Status::AlwaysZero, next == Status::AlwaysZero);
        // `A || B` is 0 when A is, or when B is (B runs only if A failed).
        // `A && B` is 0 only when both are: A may fail and skip B.
        let zero = if op == "||" { a || b } else { a && b };
        status = if zero {
            Status::AlwaysZero
        } else {
            Status::Unknown
        };
    }
    status
}

/// A pipeline exits with its last command (no `pipefail`, which this reader
/// refuses to see past).
fn status_of_pipeline(part: &[Tok], depth: u8) -> Status {
    let commands: Vec<&[Tok]> = part.split(|t| *t == Tok::Op("|")).collect();
    if commands.iter().any(|c| c.is_empty()) {
        return Status::Unknown;
    }
    match commands.last() {
        Some(last) => status_of_command(last, depth),
        None => Status::Unknown,
    }
}

/// One simple command.
fn status_of_command(tokens: &[Tok], depth: u8) -> Status {
    let mut words: Vec<&str> = tokens
        .iter()
        .filter_map(|t| match t {
            Tok::Word(w) => Some(w.as_str()),
            Tok::Op(_) => None,
        })
        .collect();
    while words.first().is_some_and(|w| is_assignment(w)) {
        words.remove(0);
    }
    let Some((&name, args)) = words.split_first() else {
        return Status::Unknown;
    };
    // A redirection to a file can fail (no such directory); one to
    // `/dev/null` or a descriptor copy cannot.
    if has_file_redirect(&words) {
        return Status::Unknown;
    }
    match name {
        "true" | ":" | "/bin/true" | "/usr/bin/true" | "echo" | "printf" => Status::AlwaysZero,
        "exit" => match args {
            ["0"] => Status::AlwaysZero,
            _ => Status::Unknown,
        },
        "sh" | "bash" | "dash" | "zsh" | "/bin/sh" | "/bin/bash" => {
            status_of_shell_wrapper(args, depth)
        }
        _ => Status::Unknown,
    }
}

fn has_file_redirect(words: &[&str]) -> bool {
    words.iter().any(|w| {
        let w = w.trim_start_matches(|c: char| c.is_ascii_digit());
        let target = w
            .strip_prefix(">>")
            .or_else(|| w.strip_prefix("&>"))
            .or_else(|| w.strip_prefix('>'))
            .or_else(|| w.strip_prefix('<'));
        match target {
            None => false,
            // `>&2` and `>/dev/null` cannot fail; a bare `>` takes the next
            // word as its file, so it counts as a file.
            Some(t) => !(t.starts_with('&') || t == "/dev/null"),
        }
    })
}

/// `sh -c 'script'`: the script's status, unless a flag makes the shell stop
/// at the first failure or the command is not `-c` at all.
fn status_of_shell_wrapper(args: &[&str], depth: u8) -> Status {
    let mut i = 0;
    let mut saw_c = false;
    while let Some(&arg) = args.get(i) {
        let Some(flags) = arg.strip_prefix('-') else {
            break;
        };
        // `-o name`, `-e` and `-u` change failure handling; `-c` takes the script.
        if flags.is_empty() || flags.starts_with('-') || flags.contains(['e', 'o', 'u']) {
            return Status::Unknown;
        }
        i += 1;
        if flags.contains('c') {
            saw_c = true;
            break;
        }
    }
    match (saw_c, args.get(i)) {
        (true, Some(script)) => status_of_script(script, depth + 1),
        _ => Status::Unknown,
    }
}

#[cfg(test)]
#[path = "vacuous_verify_tests.rs"]
mod tests;
