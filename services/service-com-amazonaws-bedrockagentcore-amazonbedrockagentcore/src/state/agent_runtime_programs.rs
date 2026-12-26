// SPDX-License-Identifier: CC0-1.0

//! The PROGRAMS the container of a deployed agent runtime provides, beside the shell's own
//! utilities, to a command performed in it.
//!
//! A command line names two kinds of command: the shell's own utilities, which the shared
//! session performs (`service_common::posix_shell_session`), and the programs the environment
//! it runs in has installed — which ones those are is the environment's fact, not the shell's.
//! The environment a command of an agent runtime runs in is the CONTAINER that runtime's
//! version is served out of, and for a version deployed from a `codeConfiguration` artifact
//! that container is the managed runtime its `runtime` member names: "the runtime environment
//! for executing the agent code" (`smithy_query(query="shape", shape="CodeConfiguration")`,
//! member `runtime`). A managed language runtime IS an installation of that language, so the
//! INTERPRETER it is named for is a program the container provides — it is the program the
//! deployed code itself is run by — and a command line naming it is one the runtime really
//! performs.
//!
//! # Why the interpreter is reached rather than written here
//!
//! The one `python3` CLI this workspace has is the Systems Manager crate's
//! ([`::service_com_amazonaws_ssm_amazonssm::state::guest_python`]), which installs it into the
//! session a managed node's command runs in: it reads the invocation off the command's own
//! words (the program on `-c`, a file of the session's tree, the module `-m` names, a program
//! on standard input), hands the program the variables the session holds and what the command
//! reads on standard input, and reports the two streams and the status it ended on. A command
//! of an agent runtime needs exactly that program, so this module reaches that one — as the
//! Amazon EMR step plane does for a cluster node's command line
//! (`service-com-amazonaws-emr-elasticmapreduce`'s `state::node_interpreter`) — rather than
//! standing a second interpreter CLI up here.
//!
//! Everything that CONTAINS and BOUNDS a run therefore lives where it already does: the one
//! contained Python engine this workspace embeds, which this crate already runs a deployed
//! agent ([`super::run_agent`]) and a submitted code-interpreter program
//! ([`super::run_python`]) in — its native modules an allow-list with no socket, subprocess,
//! memory-map, native-library or thread module in it, every way of opening a host file taken
//! away before a line of a program is read, and the deadline, step, memory, recursion and
//! output ceilings enforced in host code no program can reach. Nothing here starts a process,
//! opens a host file or reaches a socket, and the only filesystem such a program sees is the
//! session's own tree ([`super::RuntimeSessionRecord::session_files`]), which it reads and
//! writes through the shell's one file seam.
//!
//! # What ONE command's programs may spend
//!
//! The allowance those programs share is taken per COMMAND
//! ([`::service_com_amazonaws_ssm_amazonssm::state::guest_python::ProgramAllowance::for_one_request`]):
//! one invocation's command line is one piece of work asked of the runtime, so how many
//! programs it may run and how much of this host's own time they may take between them follows
//! from that allowance rather than from how many times the line invokes the interpreter.

use ::service_com_amazonaws_ssm_amazonssm::state::guest_python::{
    interpreter_programs, ProgramAllowance,
};
use ::service_common::posix_shell_session::EnvironmentPrograms;

/// The programs the container serving a runtime deployed to run on `runtime` provides, and
/// `None` for a managed runtime this emulator holds no engine for — whose container therefore
/// provides no interpreter here, so a command naming one is a command that did not run
/// ([`super::RuntimeCommandRun::unresolved_program`]) rather than one answered out of an engine
/// nothing ran.
///
/// Which releases those are is read off the one list of them this crate keeps
/// ([`super::runs_python`]), the same list an INVOCATION of such a runtime is delivered under:
/// a command and an invocation of one runtime run in the one container, so the language the
/// deployment names is the language both of them find there.
///
/// The interpreter is given NO AWS SDK seam: a command of an agent runtime is handed no
/// credential of the runtime's execution role here, so a program that calls AWS reports the
/// call as one that was not made. Nor any network filesystem — a runtime session of this
/// emulator mounts none, so every path its programs name is a path of the session's own
/// filesystem — and no catalog of further programs for a CHILD of one of them to start, because
/// the container installs none beside the interpreter.
#[must_use]
pub fn runtime_container_programs(runtime: &str) -> Option<Box<dyn EnvironmentPrograms>> {
    if !super::runs_python(runtime) {
        return None;
    }
    Some(interpreter_programs(
        &ProgramAllowance::for_one_request(),
        None,
        None,
        &::std::sync::Arc::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the container of a runtime deployed on a managed language runtime provides that
    /// language's interpreter, under each name it is installed under, and a managed runtime
    /// this emulator holds no engine for provides none.
    ///
    /// The rows span what the rule generalises over: which release of the language the
    /// deployment names (every one the enum carries), the other managed runtime the enum
    /// carries, and a value that names no managed runtime at all.
    #[test]
    fn a_managed_runtimes_container_provides_its_own_interpreter() {
        // (case, the `AgentManagedRuntimeType` the deployment names, whether its container
        // provides a Python interpreter). The values are the enum's own (source:
        // `smithy_query(query="shape", shape="AgentManagedRuntimeType")`), read here off the
        // one list of the ones this emulator runs ([`super::super::PYTHON_RUNTIMES`]).
        let rows: [(&str, &str, bool); 8] = [
            ("the oldest Python release the enum names", "PYTHON_3_10", true),
            ("a Python release in the middle of it", "PYTHON_3_11", true),
            ("the release a deployment usually names", "PYTHON_3_12", true),
            ("another Python release", "PYTHON_3_13", true),
            ("the newest Python release the enum names", "PYTHON_3_14", true),
            ("the Node release the enum names", "NODE_22", false),
            ("a managed runtime no release names", "PYTHON_4_0", false),
            ("no runtime at all", "", false),
        ];
        for (case, runtime, provides) in rows {
            let programs = runtime_container_programs(runtime);
            assert_eq!(
                programs.is_some(),
                provides,
                "case {case:?}: expected a container providing an interpreter={provides}, got \
                 {programs:?}"
            );
            let Some(programs) = programs else {
                continue;
            };
            // The names the interpreter is invoked under, including the absolute path a
            // deployment's own command line names it by.
            for name in ["python3", "python", "/usr/bin/python3"] {
                assert!(
                    programs.provides(name),
                    "case {case:?}: expected the container to provide {name:?}, got {programs:?}"
                );
            }
            assert!(
                !programs.provides("definitely-not-an-interpreter"),
                "case {case:?}: expected the container to provide nothing for a program it does \
                 not have, got {programs:?}"
            );
        }
    }
}
