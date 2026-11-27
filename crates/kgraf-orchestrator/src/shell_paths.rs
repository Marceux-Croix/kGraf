//! The paths a shell command visibly writes: a redirection target, `tee`,
//! the destination of `cp` and `mv`, and the file of `sed -i`.
//!
//! The command is read as words with quotes and escapes honored, so a `>`
//! inside quoted text (`echo "x > src/api.rs"`) is text, not a redirection. A
//! command that writes in a way this does not read (a script, a build) is not
//! seen here; the verifier's scope check still catches the file it wrote.

/// One word of a command line: its text with quotes removed, and whether any
/// of its leading characters were quoted or escaped.
struct Word {
    text: String,
    /// How many leading characters of `text` were unquoted, up to the first
    /// quoted one. A word is an operator only when all of it is unquoted.
    unquoted_prefix: usize,
}

impl Word {
    fn fully_unquoted(&self) -> bool {
        self.unquoted_prefix == self.text.chars().count()
    }

    fn is(&self, s: &str) -> bool {
        self.fully_unquoted() && self.text == s
    }

    /// The unquoted part of the word, where operators are read.
    fn unquoted(&self) -> String {
        self.text.chars().take(self.unquoted_prefix).collect()
    }
}

/// Split `command` into words like a POSIX shell does for quoting: single
/// quotes keep everything, double quotes keep everything but `\"`, `\\`,
/// `\$`, and a backslash outside quotes escapes the next character. An
/// unterminated quote runs to the end of the command.
fn words(command: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut prefix: Option<usize> = None;
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    let mut count = 0usize;
    let mut finish = |text: &mut String, prefix: &mut Option<usize>, count: &mut usize| {
        out.push(Word {
            unquoted_prefix: prefix.unwrap_or(*count),
            text: std::mem::take(text),
        });
        *prefix = None;
        *count = 0;
    };
    while let Some(ch) = chars.next() {
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    text.push(ch);
                    count += 1;
                }
            }
            Some(_) => match ch {
                '"' => quote = None,
                '\\' if matches!(chars.peek(), Some('"' | '\\' | '$')) => {
                    if let Some(next) = chars.next() {
                        text.push(next);
                        count += 1;
                    }
                }
                _ => {
                    text.push(ch);
                    count += 1;
                }
            },
            None => match ch {
                c if c.is_whitespace() => {
                    if in_word {
                        finish(&mut text, &mut prefix, &mut count);
                        in_word = false;
                    }
                }
                '\'' | '"' => {
                    in_word = true;
                    prefix.get_or_insert(count);
                    quote = Some(ch);
                }
                '\\' => {
                    in_word = true;
                    prefix.get_or_insert(count);
                    if let Some(next) = chars.next() {
                        text.push(next);
                        count += 1;
                    }
                }
                _ => {
                    in_word = true;
                    text.push(ch);
                    count += 1;
                }
            },
        }
    }
    if in_word {
        finish(&mut text, &mut prefix, &mut count);
    }
    out
}

/// A redirection at the start of `w` (`>`, `>>`, `2>`, `&>`): the rest of the
/// word after the operator, which is the target when it is not empty.
fn redirect_rest(w: &Word) -> Option<String> {
    let head = w.unquoted();
    let rest = head
        .strip_prefix("&>>")
        .or_else(|| head.strip_prefix("&>"))
        .or_else(|| {
            let digits = head.trim_start_matches(|c: char| c.is_ascii_digit());
            (head.len() - digits.len() <= 1).then_some(digits)?;
            digits
                .strip_prefix(">>")
                .or_else(|| digits.strip_prefix('>'))
        })?;
    // The glued target is read from the whole word, not only its unquoted
    // part: `>"src/a b.rs"` writes `src/a b.rs`.
    let consumed = head.chars().count() - rest.chars().count();
    Some(w.text.chars().skip(consumed).collect())
}

fn is_separator(w: &Word) -> bool {
    ["&&", "||", ";", "|", "&"].iter().any(|s| w.is(s))
}

fn clean(t: &str) -> String {
    t.trim_matches(|c: char| matches!(c, ';' | '&' | '|' | '(' | ')'))
        .to_owned()
}

/// The paths `command` visibly writes.
pub(crate) fn written_paths(command: &str) -> Vec<String> {
    let ws = words(command);
    let mut out = Vec::new();
    // Words that are a redirection target, so a program's own arguments do
    // not include them.
    let mut targets: Vec<bool> = vec![false; ws.len()];
    for (i, w) in ws.iter().enumerate() {
        let Some(rest) = redirect_rest(w) else {
            continue;
        };
        let target = if rest.is_empty() {
            targets[(i + 1).min(ws.len() - 1)] = i + 1 < ws.len();
            ws.get(i + 1).map(|t| t.text.clone())
        } else {
            Some(rest)
        };
        // `2>&1` duplicates a descriptor; it names no file.
        if let Some(t) = target
            .filter(|t| !t.starts_with('&'))
            .map(|t| clean(&t))
            .filter(|t| !t.is_empty())
        {
            out.push(t);
        }
    }
    for (i, w) in ws.iter().enumerate() {
        if !["tee", "cp", "mv", "sed"].iter().any(|c| w.is(c)) {
            continue;
        }
        // Only a program being run: first word, after a separator, or after a
        // wrapper. `echo cp a b` runs echo.
        let in_command_position = i == 0
            || is_separator(&ws[i - 1])
            || ["sudo", "xargs", "command", "env", "time", "nice"]
                .iter()
                .any(|p| ws[i - 1].is(p));
        if !in_command_position {
            continue;
        }
        let args: Vec<&Word> = ws[i + 1..]
            .iter()
            .enumerate()
            .take_while(|(_, a)| !is_separator(a))
            .filter(|(k, a)| !targets[i + 1 + k] && redirect_rest(a).is_none())
            .map(|(_, a)| a)
            .collect();
        let paths: Vec<String> = args
            .iter()
            .filter(|a| !(a.unquoted_prefix > 0 && a.text.starts_with('-')))
            .map(|a| clean(&a.text))
            .filter(|a| !a.is_empty())
            .collect();
        let sed_inplace = w.is("sed")
            && args
                .iter()
                .any(|a| a.text.starts_with("-i") || a.text == "--in-place");
        match w.text.as_str() {
            "tee" => out.extend(paths),
            "cp" | "mv" => out.extend(paths.last().cloned()),
            _ if sed_inplace => out.extend(paths.last().cloned()),
            _ => {}
        }
    }
    out
}

/// The command of a shell call as the text a shell would read: a string as
/// given; an argv list of `sh -c script` as its script; any other list quoted
/// word by word.
pub(crate) fn command_text(input: &serde_json::Value) -> String {
    match input.get("command") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(a)) => {
            let argv: Vec<&str> = a.iter().filter_map(|v| v.as_str()).collect();
            let script = argv
                .iter()
                .position(|w| *w == "-c")
                .and_then(|i| argv.get(i + 1));
            match script {
                Some(s) => (*s).to_owned(),
                None => shlex::try_join(argv.iter().copied()).unwrap_or_else(|_| argv.join(" ")),
            }
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirection_is_read_in_every_form() {
        for (command, want) in [
            ("echo hi > src/api.rs", vec!["src/api.rs"]),
            ("echo hi >>src/api.rs", vec!["src/api.rs"]),
            ("echo hi 2> err.log", vec!["err.log"]),
            ("echo hi &> all.log", vec!["all.log"]),
            ("echo hi > \"src/a b.rs\"", vec!["src/a b.rs"]),
            ("printf x | tee src/api.rs", vec!["src/api.rs"]),
            ("cp src/store.rs src/api.rs", vec!["src/api.rs"]),
            ("mv build.tmp src/api.rs", vec!["src/api.rs"]),
            ("sed -i s/a/b/ src/api.rs", vec!["src/api.rs"]),
            ("cp a b > log.txt", vec!["log.txt", "b"]),
        ] {
            let mut got = written_paths(command);
            let mut want: Vec<String> = want.into_iter().map(String::from).collect();
            got.sort();
            want.sort();
            assert_eq!(got, want, "{command}");
        }
    }

    #[test]
    fn text_in_quotes_is_not_a_write() {
        for command in [
            "echo \"x > src/api.rs\"",
            "echo 'x >> src/api.rs'",
            "echo x \\> src/api.rs",
            "echo \"cp a src/api.rs\"",
            "echo cp a src/api.rs",
            "git commit -m \"move a > b\"",
            "cat src/api.rs | wc -l",
            "ls 2>&1",
        ] {
            assert_eq!(written_paths(command), Vec::<String>::new(), "{command}");
        }
    }

    #[test]
    fn a_real_write_after_quoted_text_is_still_seen() {
        assert_eq!(
            written_paths("echo \"a > b\" > src/api.rs"),
            vec!["src/api.rs".to_owned()]
        );
        assert_eq!(
            written_paths("make && cp a src/api.rs"),
            vec!["src/api.rs".to_owned()]
        );
    }

    #[test]
    fn an_argv_list_is_read_as_the_shell_would() {
        let script = serde_json::json!({"command": ["sh", "-c", "echo hi > src/api.rs"]});
        assert_eq!(
            written_paths(&command_text(&script)),
            vec!["src/api.rs".to_owned()]
        );
        let argv = serde_json::json!({"command": ["echo", "x > src/api.rs"]});
        assert!(written_paths(&command_text(&argv)).is_empty());
    }
}
