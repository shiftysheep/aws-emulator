// SPDX-License-Identifier: CC0-1.0

//! The REDIRECTION written on a COMPOUND command, and the utility that walks the input it
//! opened one LINE at a time.
//!
//! # The rule this module implements
//!
//! A redirection may be written on a compound command as well as on a simple one, and it then
//! belongs to the WHOLE command: "the redirection shall apply to the whole compound command"
//! (POSIX, *Redirection*), so the commands inside it read the input it opened and write to the
//! file it names, each taking what it reads off that ONE stream. That is what makes the
//! documented way of walking a file — `while read …; do …; done < file` — read every line of it
//! once, and it is how a program written against a file the kernel publishes
//! ([`super::super::container_procfs`]) reads it.
//!
//! The utility that walks it is `read`: "the `read` utility shall read a single line from
//! standard input", split into fields "as in the shell" and assigned to the names it was given,
//! "the remaining fields, including the field separators, shall be assigned to the last
//! variable" — and its exit status "shall be … greater than zero … when end-of-file was
//! detected", which is what ends the loop around it. Its one option is `-r` ("do not treat a
//! `<backslash>` character in any special way"); every other invocation is one this session does
//! not perform ([`ContainerShell::declined`]).
//!
//! Nothing here reaches outside the session: the stream is the text of a file the container's own
//! filesystem holds ([`super::super::container_filesystem`]) or the text the command itself
//! carried, and what `read` leaves are variables of this session.
//!
//! # What this shares with the workspace's other session
//!
//! The rule's OUTPUT half is performed the way the shared session of this workspace performs it
//! (`::service_common::posix_shell_session`'s own redirected compound command): the file is
//! opened around the whole command and what the commands inside wrote is COLLECTED and written
//! once, which is also what keeps a pipeline's stage and a command substitution's body — each of
//! which collects what IT is waiting for — reading and writing the right stream. The walk itself
//! is this module's own for the reason [`super`]'s own documentation gives for the whole
//! container session: every step of it is `async`, and the shared session is synchronous by
//! construction for its callers.

use super::*;

/// The utility that reads ONE LINE of standard input into the variables it names.
pub(super) const READ_COMMAND: &str = "read";

/// Its one option: "-r — do not treat a `<backslash>` character in any special way".
const RAW_OPTION: char = 'r';

/// The variable a `read` that names none leaves the line it read in, which is where the shell
/// puts it.
const READ_LINE_VARIABLE: &str = "REPLY";

/// How many CONTINUATIONS one `read` may assemble a line out of. THIS NUMBER IS THE EMULATOR'S,
/// not a limit of the utility: a continuation is a line of an input a caller's own program named,
/// so without a ceiling the work one invocation costs would be a caller's. Far above the handful
/// of lines a continued line is written over, and a line assembled out of more than this is one
/// this session did not read ([`ContainerShell::read_input_line`]).
const MAX_READ_CONTINUATIONS: usize = 64;

/// What a REDIRECTION written on a compound command opened, held for as long as that command
/// runs.
///
/// The commands inside it inherit where their output goes and read what it opened, which is the
/// one thing a redirection on a compound command does
/// ([`ContainerShell::run_redirected_compound`]).
#[derive(Debug, Default)]
pub(super) struct OpenedRedirections {
    /// Where the commands INSIDE the compound command write: the file its own redirection
    /// named, as an ADDITION to it — the file was opened (and a `>` truncated it) when the
    /// compound command began, so each command inside adds what it writes to it, the way
    /// consecutive writes through one open file descriptor do.
    inherited: Redirections,
    /// What is LEFT of the input it opened, and `None` for a compound command that redirected
    /// none. Whoever reads it takes what it reads off the front: a stream is consumed by its
    /// reader, so the command after it reads what the one before it left rather than the same
    /// bytes again.
    input_left: Option<String>,
}

impl ContainerShell {
    /// Run `compound` with the redirections `redirects` written on it: the files they name are
    /// opened around the WHOLE command, and the commands inside it then read and write through
    /// them (see the module docs).
    ///
    /// What those commands WRITE is collected and written to the file as the compound command
    /// finishes, which is how a redirected simple command's output is written
    /// ([`ContainerShell::run_simple_command`]) and what makes everything the commands inside
    /// wrote ONE write of the file. Collecting it is also what keeps the forms NESTED inside the
    /// command right: a pipeline's stage and a command substitution's body each open a collection
    /// of their own, so what they write goes to the stage or the substitution that is waiting for
    /// it rather than past it into the file.
    ///
    /// A redirection this session does not read, or a file its filesystem will not open, is
    /// answered exactly as it is for a simple command: the command did not run.
    pub(super) fn run_redirected_compound<'a>(
        &'a mut self,
        compound: &'a ::brush_parser::ast::CompoundCommand,
        redirects: &'a ::brush_parser::ast::RedirectList,
    ) -> ShellFuture<'a, i32> {
        Box::pin(async move {
            let mut redirections = Redirections::default();
            for redirect in &redirects.0 {
                if !self.apply_redirect(redirect, &mut redirections).await {
                    return self.declined();
                }
            }
            // Opened before anything inside the command runs, which is where a shell opens them:
            // a file the filesystem refuses means the compound command did not run at all.
            if let Err(status) = self.open_redirections(&redirections).await {
                return status;
            }
            // The input is read ONCE — the open above is what reads it — so every command inside
            // the compound command reads one stream between them.
            let input_left = match (&redirections.input_text, &redirections.input) {
                (Some(text), _) => Some(text.clone()),
                (None, Some(path)) => Some(self.filesystem.read(path).unwrap_or_default()),
                (None, None) => None,
            };
            // The refused-write flag is this command's own, exactly as it is for a redirected
            // simple command: one held for a command still running is restored after it.
            let outer_refused = ::std::mem::replace(&mut self.redirect_failed, false);
            let redirected = redirections.out.take();
            if redirected.is_some() {
                self.captures.push(Capture {
                    limit: MAX_REDIRECTED_BYTES,
                    ..Capture::default()
                });
            }
            let inherited = Redirections {
                // Standard output is COLLECTED rather than inherited as a path (see above), so
                // what a command inside the compound command writes reaches the innermost thing
                // waiting for it.
                out: None,
                // Diagnostics are not collected by a pipeline or a substitution, so the file a
                // compound command sends them to is where a command inside it writes them — as
                // an ADDITION to it, because the open above created it.
                error: redirections.error.clone().map(|(path, _)| (path, true)),
                // The input is the STREAM above rather than the path, so a command inside the
                // compound command does not re-read the file from the start.
                input: None,
                input_text: None,
                error_to_out: redirections.error_to_out,
                error_to_out_file: redirections.error_to_out_file,
                out_to_error: redirections.out_to_error,
            };
            self.redirected.push(OpenedRedirections {
                inherited,
                input_left,
            });
            let status = self.run_compound_command(compound).await;
            self.redirected.pop();
            if let Some((path, _)) = redirected {
                let captured = self.captures.pop().unwrap_or_default();
                // The file was opened above, so what the commands inside it wrote is ADDED to
                // what that open left: a `>` truncated the file as it opened it, and a `>>` left
                // what the file held.
                if captured.overflowed {
                    self.redirect_failed = true;
                } else if !captured.text.is_empty() {
                    if let Err(refusal) = self.filesystem.write(&path, &captured.text, true) {
                        self.report_write_refusal(&path, refusal, &Redirections::default())
                            .await;
                        self.redirect_failed = true;
                    }
                }
            }
            if ::std::mem::replace(&mut self.redirect_failed, outer_refused) {
                // A write the filesystem would not take did not happen, so the command did not
                // do what it was asked.
                return EXIT_FAILURE;
            }
            status
        })
    }

    /// The redirections a command written INSIDE a redirected compound command starts with: the
    /// innermost one's, which its own redirections are then applied over — the way a command
    /// inherits the descriptors of the compound command around it and redirects the ones it
    /// names itself.
    pub(super) fn inherited_redirections(&self) -> Redirections {
        self.redirected
            .last()
            .map(|open| open.inherited.clone())
            .unwrap_or_default()
    }

    /// Take WHAT IS LEFT of the stream the innermost redirected compound command opened, which
    /// is what a command of it that reads standard input reads — all of it, as a filter reading
    /// to end of input does.
    pub(super) fn take_inherited_input(&mut self) -> Option<String> {
        self.redirected.last_mut()?.input_left.take()
    }

    /// Take ONE LINE off that stream, leaving the rest for the next reader — and `None` at its
    /// end, or where no compound command around this one opened a stream at all.
    fn take_inherited_line(&mut self) -> Option<String> {
        let open = self.redirected.last_mut()?;
        let (line, rest) = first_line(open.input_left.as_deref()?)?;
        open.input_left = rest;
        Some(line)
    }

    /// Perform `read [-r] [name…]`: read one line of standard input, split it into fields and
    /// leave them on the names the invocation gave.
    ///
    /// WHERE the line comes from is this session's own standard input, in the order every other
    /// command resolves it ([`ContainerShell::standard_input`]): the text written inside the
    /// command or the file it redirected its own input from — materialised ONCE here, so the
    /// lines of it come off in order — then what the stage before it in a pipeline wrote, and
    /// then the stream a redirected compound command around it opened. Every one of the three is
    /// CONSUMED as it is read, which is what a stream is.
    ///
    /// The status is "zero … when the end of input is not reached" and non-zero at its end,
    /// which is what ends a loop reading a file to its end.
    pub(super) async fn run_read(
        &mut self,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let mut raw = false;
        let mut names: Vec<&str> = Vec::new();
        for argument in arguments {
            match argument.strip_prefix('-').filter(|rest| !rest.is_empty()) {
                Some(letters) if names.is_empty() => {
                    if letters.chars().any(|letter| letter != RAW_OPTION) {
                        // Every other option asks for something this session has none of — a
                        // prompt, a timeout, a count of characters, an array — so the command
                        // did not run.
                        return self.declined();
                    }
                    raw = true;
                }
                // An operand after the options is a NAME to assign; a name is never written
                // with a leading `-`, so an option after one is part of this invocation's
                // operands rather than an option.
                _ => names.push(argument.as_str()),
            }
        }
        // The input this command redirected for ITSELF, taken once: a `read` reads one line off
        // it, and a line CONTINUED by the next one reads the line after that rather than the
        // same one again.
        let mut own = match redirections.input_text.is_some() || redirections.input.is_some() {
            true => Some(self.standard_input(redirections).unwrap_or_default()),
            false => None,
        };
        let Some(line) = self.read_input_line(raw, redirections, &mut own).await else {
            // "The exit status shall be … greater than zero … when end-of-file was detected."
            return EXIT_FAILURE;
        };
        let separators = self
            .named_value(::service_common::posix_shell_session::FIELD_SEPARATOR_VARIABLE)
            .unwrap_or_else(|| {
                ::service_common::posix_shell_session::DEFAULT_FIELD_SEPARATORS.to_string()
            });
        if names.is_empty() {
            // A `read` that names no variable leaves the whole line where the shell leaves it.
            if !self.set_variable(READ_LINE_VARIABLE.to_string(), line) {
                return self.declined();
            }
            return EXIT_SUCCESS;
        }
        let fields = read_fields(&line, &separators, names.len());
        for (name, field) in names.iter().zip(fields) {
            if !self.set_variable((*name).to_string(), field) {
                return self.declined();
            }
        }
        EXIT_SUCCESS
    }

    /// The LINE `read` reads, taken off whichever of this session's standard inputs holds one —
    /// and `None` at end of input.
    ///
    /// A line ending in a backslash is CONTINUED by the next one unless the invocation asked for
    /// the raw form: "the backslash shall act as an escape character … a `<newline>` preceded by
    /// a backslash shall be treated as a line continuation". Each continuation is a step of this
    /// run ([`ContainerShell::take_command_budget`]) — so the budget, the deadline and the
    /// handback to the runtime are reachable from it — and a line assembled out of more
    /// continuations than one may carry ([`MAX_READ_CONTINUATIONS`]), or out of more text than
    /// one line holds ([`MAX_LINE_TEXT_BYTES`]), is a line this session did not read: the bound
    /// is the emulator's, so nothing is claimed about the container it ended.
    async fn read_input_line(
        &mut self,
        raw: bool,
        redirections: &Redirections,
        own: &mut Option<String>,
    ) -> Option<String> {
        let mut read = self.one_input_line(redirections, own)?;
        if raw {
            return Some(read);
        }
        let mut assembled = String::new();
        let mut continuations: usize = 0;
        loop {
            match continued_line(&read) {
                Some(continued) => {
                    continuations = continuations.saturating_add(1);
                    if continuations > MAX_READ_CONTINUATIONS
                        || assembled.len().saturating_add(continued.len()) > MAX_LINE_TEXT_BYTES
                    {
                        self.declined();
                        return None;
                    }
                    // Each continuation is a step of the run, so what bounds every other step
                    // bounds this walk too.
                    if !self.take_command_budget().await {
                        return None;
                    }
                    assembled.push_str(&continued);
                    match self.one_input_line(redirections, own) {
                        Some(next) => read = next,
                        // Nothing follows the continuation, so the line ends where it does.
                        None => return Some(assembled),
                    }
                }
                None => {
                    assembled.push_str(&unescaped_line(&read));
                    return Some(assembled);
                }
            }
        }
    }

    /// ONE line of this session's standard input, from the first of its sources that holds one —
    /// each CONSUMED as it is read, so the next call reads the line after it.
    fn one_input_line(
        &mut self,
        redirections: &Redirections,
        own: &mut Option<String>,
    ) -> Option<String> {
        if redirections.input_text.is_some() || redirections.input.is_some() {
            // The input this command redirected for itself, materialised by the caller.
            let (line, rest) = first_line(own.as_deref()?)?;
            *own = rest;
            return Some(line);
        }
        if let Some(piped) = self.piped_input.take() {
            let (line, rest) = first_line(&piped)?;
            self.piped_input = rest;
            return Some(line);
        }
        self.take_inherited_line()
    }
}

/// The FIRST line of `text` and what is left after it, or `None` for text holding no line at
/// all.
///
/// The line is the text up to the first newline, which is not part of it; a last line with no
/// newline after it is still a line, and the remainder is `None` once nothing is left.
fn first_line(text: &str) -> Option<(String, Option<String>)> {
    if text.is_empty() {
        return None;
    }
    match text.split_once('\n') {
        Some((line, rest)) => Some((
            line.to_string(),
            (!rest.is_empty()).then(|| rest.to_string()),
        )),
        None => Some((text.to_string(), None)),
    }
}

/// The fields `line` splits into for `count` variables, over the separators `separators`.
///
/// "The line shall be split into fields as in the shell": a run of separators is one separator
/// and the ones around the line leave no field. The LAST variable is given "the remaining
/// fields, including the field separators", with the separators at its end removed — so
/// `read key value` over `KEY:<tab>a b` leaves `a b` on `value`. A variable the line holds no
/// field for is left empty, which is what a shell leaves it.
fn read_fields(line: &str, separators: &str, count: usize) -> Vec<String> {
    let separator = |character: char| separators.contains(character);
    let mut remaining = line.trim_start_matches(separator);
    let mut fields: Vec<String> = Vec::new();
    while fields.len().saturating_add(1) < count && !remaining.is_empty() {
        match remaining.find(separator) {
            Some(at) => {
                fields.push(remaining[..at].to_string());
                remaining = remaining[at..].trim_start_matches(separator);
            }
            None => {
                fields.push(remaining.to_string());
                remaining = "";
            }
        }
    }
    fields.push(remaining.trim_end_matches(separator).to_string());
    while fields.len() < count {
        fields.push(String::new());
    }
    fields
}

/// `line` without its CONTINUATION, for a line the next one continues: the text before a
/// trailing backslash, with the escapes inside it read — and `None` for a line that ends where
/// it is.
fn continued_line(line: &str) -> Option<String> {
    let without = line.strip_suffix('\\')?;
    // An escaped backslash at the end of the line is a backslash, not a continuation.
    if without.ends_with('\\') {
        return None;
    }
    Some(unescaped_line(without))
}

/// `line` with its escapes read: "the backslash shall act as an escape character", so a
/// backslash takes the special meaning off the character after it and is itself removed.
fn unescaped_line(line: &str) -> String {
    let mut written = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            if let Some(escaped) = characters.next() {
                written.push(escaped);
            }
            continue;
        }
        written.push(character);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::{first_line, read_fields, unescaped_line};

    /// RULE: the line is split into fields on the separators, and the LAST variable is given
    /// what is left of it — the separators inside that remainder included.
    #[test]
    fn a_line_fills_the_names_it_was_read_into() {
        // (case, the line, the separators, how many names, the fields they are given)
        let rows: &[(&str, &str, &str, usize, &[&str])] = &[
            (
                "a status row of the procfs, read into a key and a value",
                "CapEff:\t00000000a80425fb",
                " \t\n",
                2,
                &["CapEff:", "00000000a80425fb"],
            ),
            (
                "a row whose value holds separators of its own",
                "Uid:\t0\t0\t0\t0",
                " \t\n",
                2,
                &["Uid:", "0\t0\t0\t0"],
            ),
            (
                "more names than the line holds fields",
                "one",
                " \t\n",
                3,
                &["one", "", ""],
            ),
            ("one name, which is given the whole line", "a b c", " \t\n", 1, &["a b c"]),
            (
                "leading and trailing separators, which leave no field",
                "  spaced  ",
                " \t\n",
                2,
                &["spaced", ""],
            ),
            (
                "separators the session published itself",
                "alpha:beta:gamma",
                ":",
                2,
                &["alpha", "beta:gamma"],
            ),
            ("an empty line", "", " \t\n", 2, &["", ""]),
        ];
        for (case, line, separators, count, expected) in rows {
            let fields = read_fields(line, separators, *count);
            assert_eq!(
                fields, *expected,
                "case {case:?}: expected {expected:?}, got {fields:?}"
            );
        }
    }

    /// RULE: a stream is consumed by its reader — one line comes off it and the rest is what the
    /// next read sees — and the last line needs no newline after it.
    #[test]
    fn one_line_comes_off_the_stream_at_a_time() {
        let mut stream = Some("first\nsecond\nthird".to_string());
        let mut read: Vec<String> = Vec::new();
        while let Some((line, rest)) = stream.as_deref().and_then(first_line) {
            read.push(line);
            stream = rest;
        }
        assert_eq!(
            read,
            vec!["first".to_string(), "second".to_string(), "third".to_string()],
            "expected every line of the stream once, got {read:?}"
        );
        assert_eq!(first_line(""), None, "a stream holding nothing holds no line");
        assert_eq!(
            first_line("\nsecond"),
            Some((String::new(), Some("second".to_string()))),
            "an empty line is a line"
        );
    }

    /// RULE: without the raw option a backslash escapes the character after it.
    #[test]
    fn a_backslash_escapes_what_follows_it() {
        for (case, written, read) in [
            ("a backslash before a separator", r"a\ b", "a b"),
            ("a doubled backslash", r"a\\b", r"a\b"),
            ("nothing to escape", "plain", "plain"),
        ] {
            let answer = unescaped_line(written);
            assert_eq!(
                answer, read,
                "case {case:?}: expected {read:?}, got {answer:?}"
            );
        }
    }
}
