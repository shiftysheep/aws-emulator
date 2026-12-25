// SPDX-License-Identifier: CC0-1.0

//! The tests of ONE rule of the shared shell session: a command naming a utility of the
//! environment by its full PATH ([`super::ShellSession::performed_standard_path_program`]) names
//! the same program a search of that name would have found, so `/bin/sh -c PROGRAM` is the
//! nested shell and `/usr/bin/printf` is the utility.
//!
//! Their own file so that each file of this module stays inside this project's own length
//! limit.

use super::{OutputLimits, SessionConfig, ShellSession};
use std::collections::BTreeMap;

/// The directory the sessions below start in, which a path they name without one is resolved
/// against.
const ROOT: &str = "/tmp";

/// A session over a working tree of its own, rooted at [`ROOT`], holding `seeded` already —
/// what the ENVIRONMENT installed there.
fn session(seeded: &[(&str, &str)]) -> ShellSession {
    let mut held = ShellSession::new(
        BTreeMap::new(),
        SessionConfig {
            output: Some(OutputLimits {
                lines: 32,
                line_bytes: 512,
            }),
            ..SessionConfig::default()
        },
    )
    .with_file_utilities()
    .rooted_at(ROOT);
    for (path, contents) in seeded {
        assert!(
            held.put_file(path, contents),
            "the environment installs {path:?} before the program runs"
        );
    }
    held
}

/// The status one program came to, which is the one an `exit` of its own states and otherwise
/// the status of its last command.
fn status(held: &ShellSession, answered: i32) -> i32 {
    held.exit_status().unwrap_or(answered)
}

/// One row of the table below: a command line, and what the program it names answered on each
/// of its two streams and as its status.
struct Answered {
    case: &'static str,
    line: &'static str,
    output: &'static [&'static str],
    errors: &'static [&'static str],
    expected: i32,
}

/// RULE: a command naming a utility by its full path under one of the directories such
/// utilities are installed in is that utility, with the words after it as its arguments.
///
/// The rows span what the rule generalises over: WHICH of those directories the path names,
/// WHICH utility it names (the nested shell, and the utilities that write), and the two streams
/// and the status a program invoked that way answers on.
#[test]
fn a_utility_named_by_its_full_path_is_the_utility_of_that_name() {
    let rows = [
        Answered {
            case: "the shell, given a program of its own",
            line: "/bin/sh -c 'printf out; printf err >&2; exit 7'",
            output: &["out"],
            errors: &["err"],
            expected: 7,
        },
        Answered {
            case: "the shell under another of those directories",
            line: "/usr/local/bin/sh -c 'echo nested'",
            output: &["nested"],
            errors: &[],
            expected: 0,
        },
        Answered {
            case: "the shell, given a program that sequences two commands",
            line: "/bin/sh -c 'echo first; echo second'",
            output: &["first", "second"],
            errors: &[],
            expected: 0,
        },
        Answered {
            case: "a utility that writes a word",
            line: "/bin/echo hello",
            output: &["hello"],
            errors: &[],
            expected: 0,
        },
        Answered {
            case: "a utility that writes its format",
            line: "/usr/bin/printf '%s-%s' left right",
            output: &["left-right"],
            errors: &[],
            expected: 0,
        },
        Answered {
            case: "a utility answering a question about the tree",
            line: "/usr/bin/test -e /tmp/absent",
            output: &[],
            errors: &[],
            expected: 1,
        },
    ];
    for row in rows {
        let Answered {
            case,
            line,
            output,
            errors,
            expected,
        } = row;
        let mut held = session(&[]);
        let answered = held.run(line);
        assert_eq!(
            status(&held, answered),
            expected,
            "case {case:?}: expected the status {expected}, got {answered} with {:?} / {:?}",
            held.output(),
            held.errors()
        );
        assert_eq!(
            held.output(),
            output,
            "case {case:?}: expected standard output {output:?}, got {:?}",
            held.output()
        );
        assert_eq!(
            held.errors(),
            errors,
            "case {case:?}: expected standard error {errors:?}, got {:?}",
            held.errors()
        );
    }
}

/// One row of the table below: what the environment installed before the program ran, the
/// command line, and what it answered.
struct Installed {
    case: &'static str,
    seeded: &'static [(&'static str, &'static str)],
    line: &'static str,
    output: &'static [&'static str],
    expected: i32,
}

/// RULE: only those directories are read that way — a path under any other one, and a name
/// nothing provides a program for, is a command whose own command search ended with nothing,
/// reported as the path it was written with; and a file the TREE holds at such a path is the
/// program that runs, ahead of the utility of that name.
#[test]
fn a_path_outside_those_directories_resolves_as_the_tree_has_it() {
    let rows = [
        Installed {
            case: "a path under a directory of the caller's own",
            seeded: &[],
            line: "/opt/missing/sh -c 'echo never'",
            output: &[],
            expected: 127,
        },
        Installed {
            case: "a name nothing provides, under one of those directories",
            seeded: &[],
            line: "/bin/definitely-not-a-utility",
            output: &[],
            expected: 127,
        },
        Installed {
            case: "a program the environment really installed there",
            seeded: &[("/usr/local/bin/tool", "#!/bin/sh\necho from-the-tree\n")],
            line: "/usr/local/bin/tool",
            output: &["from-the-tree"],
            expected: 0,
        },
        Installed {
            case: "a program the environment installed under a path of its own",
            seeded: &[("/opt/bin/tool", "#!/bin/sh\necho from-the-layer\n")],
            line: "/opt/bin/tool",
            output: &["from-the-layer"],
            expected: 0,
        },
    ];
    for row in rows {
        let Installed {
            case,
            seeded,
            line,
            output,
            expected,
        } = row;
        let mut held = session(seeded);
        let answered = held.run(line);
        assert_eq!(
            status(&held, answered),
            expected,
            "case {case:?}: expected the status {expected}, got {answered} with {:?} / {:?}",
            held.output(),
            held.errors()
        );
        assert_eq!(
            held.output(),
            output,
            "case {case:?}: expected standard output {output:?}, got {:?}",
            held.output()
        );
        if expected == 127 {
            let program = line.split_whitespace().next().unwrap_or_default();
            assert!(
                held.errors()
                    .iter()
                    .any(|said| said.contains(program) && said.contains("not found")),
                "case {case:?}: expected the diagnostic to name {program:?}, got {:?}",
                held.errors()
            );
        }
    }
}

/// RULE: what the program the session was given OPENS with and nothing resolved is reported
/// apart from every other command that did not resolve — the first is a request this environment
/// could not run, a later one and one inside a program the first RAN are commands of a program
/// that did run and reported its own command search.
#[test]
fn the_programs_own_unresolved_command_is_reported_apart_from_a_nested_ones() {
    // (case, the command line, the name reported as the program's own unresolved command)
    let rows: [(&str, &str, Option<&str>); 6] = [
        ("a command nothing resolved", "/opt/missing/run", Some("/opt/missing/run")),
        (
            "a command of the environment's own catalog",
            "echo hello",
            None,
        ),
        (
            "a nested program whose own command nothing resolved",
            "/bin/sh -c 'definitely-not-a-utility'",
            None,
        ),
        (
            "a nested program that ran what it named",
            "/bin/sh -c 'echo nested'",
            None,
        ),
        (
            "a command nothing resolved after one that ran",
            "echo hello; /opt/missing/run",
            None,
        ),
        (
            "a command nothing resolved before one that ran",
            "/opt/missing/run; echo hello",
            Some("/opt/missing/run"),
        ),
    ];
    for (case, line, expected) in rows {
        let mut held = session(&[]);
        let _ = held.run(line);
        assert_eq!(
            held.unresolved_program(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?} ({:?})",
            held.unresolved_program(),
            held.errors()
        );
    }
}
