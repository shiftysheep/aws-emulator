// SPDX-License-Identifier: CC0-1.0

//! The tests of ONE rule of the shared shell session: a directory a filesystem refuses for
//! want of ROOM is refused as the `No space left on device` it is, and not as a path that is
//! not there — the room being how many directories the filesystem holds at once
//! ([`crate::posix_shell_volume::VolumeLimits::directories`]) and how deeply they NEST below a
//! path of it ([`crate::posix_shell_volume::ShellVolume::bound_nesting_under`]).
//!
//! Their own file so that each file of this module stays inside this project's own length
//! limit.

use std::collections::BTreeMap;

use super::{OutputLimits, SessionConfig, ShellSession};
use crate::posix_shell_volume::{ShellVolume, VolumeLimits};

/// The path the filesystem whose nesting is bounded below is mounted at, and how many levels
/// of directories it holds below it — a figure of the tests, not of any service.
const MOUNT: &str = "/mnt/ws";
const LEVELS: usize = 4;

/// How many directories the tree below holds at once, beside the nesting bound: low enough for
/// one command to reach, so that the other way a filesystem runs out of room is asserted too.
const DIRECTORIES: usize = 24;

/// A session over a tree that holds [`DIRECTORIES`] directories at once, with [`MOUNT`] a
/// filesystem of its own holding [`LEVELS`] levels below itself.
fn session() -> ShellSession {
    let mut tree = ShellVolume::new(VolumeLimits {
        directories: DIRECTORIES,
        ..VolumeLimits::default()
    });
    tree.make_directories(MOUNT);
    tree.make_directories("/tmp");
    tree.bound_nesting_under(MOUNT, LEVELS);
    ShellSession::in_volume(
        BTreeMap::new(),
        SessionConfig {
            output: Some(OutputLimits {
                lines: 64,
                line_bytes: 4096,
            }),
            ..SessionConfig::default()
        },
        tree,
    )
    .in_directory("/tmp")
    .reporting_both_streams()
}

/// `path` with `levels` directories named `n` nested under it.
fn nested(path: &str, levels: usize) -> String {
    let mut built = path.to_string();
    for _ in 0..levels {
        built.push_str("/n");
    }
    built
}

/// RULE: a filesystem holds directories at most as deeply as the nesting stated for it, and a
/// create below that is refused BY THE FILESYSTEM for want of room — the `ENOSPC` diagnostic —
/// while the levels at and above the bound are made and stay readable, and a path outside that
/// filesystem nests as deeply as the tree itself allows.
///
/// The rows span the bound: one level under it, exactly at it, the first level past it and one
/// far past it, each under the bounded filesystem and under a path outside it.
#[test]
fn a_filesystem_holds_the_nesting_stated_for_it_and_refuses_what_is_below_it() {
    // (case, the path a directory is made at, whether the filesystem has room for it)
    let rows: Vec<(String, String, bool)> = vec![
        (
            "one level under the bound".to_string(),
            nested(MOUNT, LEVELS - 1),
            true,
        ),
        (
            "exactly the levels the filesystem holds".to_string(),
            nested(MOUNT, LEVELS),
            true,
        ),
        (
            "the first level past the bound".to_string(),
            nested(MOUNT, LEVELS + 1),
            false,
        ),
        (
            "far past the bound".to_string(),
            nested(MOUNT, LEVELS + 3),
            false,
        ),
        (
            "the same nesting outside that filesystem".to_string(),
            nested("/tmp", LEVELS + 3),
            true,
        ),
    ];

    for (case, path, room) in rows {
        let mut held = session();
        if !room {
            // The levels the filesystem DOES hold, made first, so what the deeper create is
            // refused for is the nesting below them and not a parent nothing made.
            assert_eq!(
                held.run(&format!("mkdir -p {}", nested(MOUNT, LEVELS))),
                0,
                "case {case:?}: expected the levels at the bound to be made, got {:?}",
                held.errors()
            );
        }
        let status = held.run(&format!("mkdir -p {path}"));
        let errors = held.errors().join("\n");
        assert_eq!(
            status == 0,
            room,
            "case {case:?}: expected the create of {path:?} to succeed = {room}, got status \
             {status} with {errors:?}"
        );
        if room {
            assert_eq!(
                held.run(&format!("test -d {path}")),
                0,
                "case {case:?}: expected {path:?} to be a directory afterwards"
            );
            continue;
        }
        assert_eq!(
            errors,
            format!("mkdir: cannot create directory '{path}': No space left on device"),
            "case {case:?}: expected the out-of-room diagnostic for {path:?}, got {errors:?}"
        );
        assert_eq!(
            held.run(&format!("test -e {path}")),
            1,
            "case {case:?}: expected nothing at {path:?} afterwards"
        );
        // The levels the filesystem does hold are still there: a create it had no room for
        // takes nothing away.
        assert_eq!(
            held.run(&format!("test -d {}", nested(MOUNT, LEVELS))),
            0,
            "case {case:?}: expected the levels at the bound to stay readable"
        );
    }
}

/// RULE: the OTHER way a filesystem runs out of room — holding as many directories as it holds
/// at once — is reported the same way, and is told apart from the two refusals that are not
/// want of room at all: a path whose parent is missing, and a path a FILE already holds.
#[test]
fn the_refusals_of_a_create_are_told_apart_by_their_own_diagnostic() {
    // (case, the command run before, the create, the diagnostic it is refused with)
    let rows: [(&str, &str, &str, &str); 4] = [
        (
            "more directories than the filesystem holds at once",
            "",
            "mkdir -p /tmp/a/b/c/d/e/f/g/h/i/j/k/l/m/n/o/p/q/r/s/t/u/v/w/x/y/z",
            "No space left on device",
        ),
        (
            "a create under a parent nothing made",
            "",
            "mkdir /tmp/absent/below",
            "No such file or directory",
        ),
        (
            "a create under a path a file holds",
            "echo held > /tmp/held",
            "mkdir -p /tmp/held/below",
            "No such file or directory",
        ),
        (
            "a create at a path a file holds",
            "echo held > /tmp/taken",
            "mkdir /tmp/taken",
            "No such file or directory",
        ),
    ];

    for (case, before, command, diagnostic) in rows {
        let mut held = session();
        if !before.is_empty() {
            assert_eq!(
                held.run(before),
                0,
                "case {case:?}: expected {before:?} to be performed"
            );
        }
        let status = held.run(command);
        let errors = held.errors().join("\n");
        assert_ne!(
            status, 0,
            "case {case:?}: expected {command:?} to be refused, got status {status}"
        );
        assert!(
            errors.ends_with(diagnostic),
            "case {case:?}: expected the refusal of {command:?} to end in {diagnostic:?}, got \
             {errors:?}"
        );
    }
}
