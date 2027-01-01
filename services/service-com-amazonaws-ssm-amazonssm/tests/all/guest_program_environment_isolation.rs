// SPDX-License-Identifier: CC0-1.0

//! WHAT ONE PROGRAM OF A GUEST LEAVES FOR THE NEXT, driven end to end through Run Command with
//! Systems Manager, Amazon EC2 and IAM on one engine.
//!
//! THE RULE under test: every `python3` program of a guest runs in an EXECUTION ENVIRONMENT of
//! its own, and what carries from one program to the next is the MACHINE's own storage and
//! nothing of the interpreter that ran. So a file a program wrote on the machine is there for
//! the next program of that machine — and for the next invocation, because the file is the
//! machine's — while a name a program put on a built-in module, a module it registered and a
//! module global it set are gone, and a file it wrote is on ITS machine alone.
//!
//! This is what the environments those programs are served in are held to whether each is built
//! on the path of its own program or ADOPTED from one this emulator already had standing
//! (`…lambda…::state::execution::warm_pool::serve_program`): an environment that has run a
//! program is torn down with it, and an environment adopted for one has run no guest code at
//! all, so neither route can carry a program's own state into another's.
//!
//! The rows span what the rule generalises over: which kind of state a program tried to leave
//! behind (a built-in module's attribute, a registered module, the interpreter's own module
//! globals, a file), whether the two programs ran in ONE invocation or in two, and whether the
//! second program ran on the SAME machine or another one.

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// What a probe prints when it found nothing of an earlier program.
const NOTHING: &str = "none";

/// The file one program writes on the machine, which IS the machine's and carries.
const CARRIED_PATH: &str = "/tmp/guest-isolation-carried";

/// Launch an instance that becomes a managed node, reusing `profile`, and answer its id.
async fn node(emulator: &Emulator, case: &str, profile: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let instance = emulator.launch(case, &image, Some(profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Send one script to `instance` and answer what the invocation wrote to standard output.
async fn ran(emulator: &Emulator, case: &str, instance: &str, commands: &[&str]) -> String {
    let command_id = send(emulator, case, instance, commands).await;
    finish_due(emulator, &command_id);
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        answered["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the invocation must succeed, got {answered}"
    );
    answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// One kind of state a program may try to leave behind: the program that WRITES it and the
/// probe that reads it back.
struct Leak {
    case: &'static str,
    /// The program that writes it, as the one command of a script.
    writes: &'static str,
    /// The program that reads it, which prints what it found or [`NOTHING`].
    reads: &'static str,
}

/// The rows: each kind of state an interpreter holds that a program could leave in it.
const LEAKS: &[Leak] = &[
    Leak {
        case: "a name put on a built-in module",
        writes: "python3 -c 'import builtins; builtins.leaked_by_an_earlier_program = \"yes\"; \
                 print(\"written\")'",
        reads: "python3 -c 'import builtins; \
                print(getattr(builtins, \"leaked_by_an_earlier_program\", \"none\"))'",
    },
    Leak {
        case: "a module registered in the import table",
        writes: "python3 -c 'import json, sys; sys.modules[\"leaked_module\"] = json; \
                 print(\"written\")'",
        reads: "python3 -c 'import sys; \
                print(\"yes\" if \"leaked_module\" in sys.modules else \"none\")'",
    },
    Leak {
        case: "a global of the program's own module",
        writes: "python3 -c 'globals()[\"leaked_global\"] = \"yes\"; print(\"written\")'",
        reads: "python3 -c 'print(globals().get(\"leaked_global\", \"none\"))'",
    },
];

/// RULE: nothing an interpreter held for one program is there for the next, whether the next
/// program runs in the same invocation or in another.
#[tokio::test]
async fn no_program_of_a_guest_inherits_the_interpreter_an_earlier_one_ran_in() {
    let emulator = Emulator::new();
    let profile = emulator
        .profile(
            "the isolation suite",
            "guest-isolation-role",
            &Grant::Attached(SSM_CORE_POLICY_ARN),
        )
        .await;
    let instance = node(&emulator, "the isolation suite", &profile).await;
    for leak in LEAKS {
        // Two programs of ONE script, so the second runs straight after the first with nothing
        // of the machine changed in between.
        let case = format!("{} within one invocation", leak.case);
        let written = ran(&emulator, &case, &instance, &[leak.writes, leak.reads]).await;
        let last = written.lines().next_back().unwrap_or_default();
        assert_eq!(
            last, NOTHING,
            "case {case:?}: expected the probe to find {NOTHING:?}, got {written:?}"
        );
        // ... and two programs of TWO invocations, which is how a client reads a machine: one
        // command after another.
        let case = format!("{} across two invocations", leak.case);
        let first = ran(&emulator, &case, &instance, &[leak.writes]).await;
        assert_eq!(
            first, "written",
            "case {case:?}: the first program must have written its state, got {first:?}"
        );
        let found = ran(&emulator, &case, &instance, &[leak.reads]).await;
        assert_eq!(
            found, NOTHING,
            "case {case:?}: expected the probe to find {NOTHING:?}, got {found:?}"
        );
    }
}

/// RULE, the other half: what a program writes on the MACHINE's storage is the machine's, so the
/// next program of that machine reads it — and a program of ANOTHER machine does not.
#[tokio::test]
async fn what_a_program_wrote_on_its_machine_is_there_for_that_machine_alone() {
    let emulator = Emulator::new();
    let profile = emulator
        .profile(
            "the storage suite",
            "guest-storage-role",
            &Grant::Attached(SSM_CORE_POLICY_ARN),
        )
        .await;
    let first = node(&emulator, "the first machine", &profile).await;
    let second = node(&emulator, "the second machine", &profile).await;
    let write = format!(
        "python3 -c 'open(\"{CARRIED_PATH}\", \"w\").write(\"carried\"); print(\"written\")'"
    );
    let read = format!(
        "python3 -c 'import os; \
         print(open(\"{CARRIED_PATH}\").read() if os.path.exists(\"{CARRIED_PATH}\") else \
         \"none\")'"
    );
    let written = ran(&emulator, "the write", &first, &[&write]).await;
    assert_eq!(
        written, "written",
        "case the write: the program must have written the file, got {written:?}"
    );
    let found = ran(&emulator, "the same machine", &first, &[&read]).await;
    assert_eq!(
        found, "carried",
        "case the same machine: a later program of that machine reads the file it wrote, got \
         {found:?}"
    );
    let elsewhere = ran(&emulator, "another machine", &second, &[&read]).await;
    assert_eq!(
        elsewhere, NOTHING,
        "case another machine: a program of another machine must find {NOTHING:?}, got \
         {elsewhere:?}"
    );
}
