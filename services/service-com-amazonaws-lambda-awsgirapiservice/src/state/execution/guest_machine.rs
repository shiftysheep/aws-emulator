// SPDX-License-Identifier: CC0-1.0

//! What a CHILD PROCESS of a managed runtime's sandbox reports about the MACHINE that sandbox
//! runs on: the operating system it runs, the name the execution environment answers to and the
//! INSTRUCTION SET the function's `Architectures` names.
//!
//! # Why a sandbox needs this
//!
//! "The instruction set architecture that the function supports" (`FunctionConfiguration$
//! Architectures`, whose values are `x86_64` and `arm64`) is the one property a program inside
//! the execution environment cannot afford to guess: a handler that shells out to pick a
//! toolchain, a packaged tool that resolves a payload by it, and an installer that refuses one
//! built for another instruction set all ask the same way — `uname -m`, and the `arch` that is
//! "equivalent to `uname -m`" (`arch(1)`). The environment of a managed runtime is an ordinary
//! POSIX sandbox with those utilities installed, so a child naming one gets the line that
//! utility writes rather than the command search ending with nothing.
//!
//! The same values the RUN ITSELF reads through its own operating-system module
//! ([`super::host_posix`]'s `uname`, which `platform` is built on), so a handler and a child it
//! starts cannot disagree about the environment they are both in: what each field carries is
//! derived here from the same two readings — the architecture the function is configured for and
//! the environment's own name — and never from the machine THIS process happens to be on.
//!
//! # No host, no process
//!
//! The programs below are performed by the one bounded, in-process shell session this workspace
//! runs caller-supplied programs with ([`::service_common::posix_shell_session`], which
//! [`super::guest_child_process`] drives): nothing here starts a host process, opens a host path
//! or reads this host's own machine, kernel or host name. An invocation asking for a field this
//! environment holds no value for — the kernel release of a sandbox that runs no kernel of its
//! own — answers as a command that could not be run rather than a value nothing stands behind,
//! which is the same answer the field gives a run that reads it off the runtime's own module.

use ::service_common::posix_shell_session::{
    command_base_name, EnvironmentPrograms, ProgramFiles, ProgramOutcome,
};
use ::service_common::posix_shell_system_identity::{self, SystemField};

/// The status a utility that wrote the line it was asked for answers with.
const SUCCESS: i32 = 0;

/// What a CHILD PROCESS of one execution environment reports the MACHINE it runs on to be: the
/// two readings the utilities below answer from.
///
/// Empty for an environment no invocation has been bound to yet, whose children then read an
/// environment with no name on no instruction set — which is what an environment that is nobody's
/// function is. Held by each runtime's own session, written by the HOST per invocation, so a
/// handler and a child it starts cannot be told two different things about the environment they
/// are both in.
#[derive(Debug, Default, Clone)]
pub(super) struct MachineFacts {
    /// The instruction set the function being served is configured for, as `Architectures`
    /// names it.
    architecture: String,
    /// The name of the host it runs on, as the runtime that started the program stated it — the
    /// same reading the run's own operating-system module reports as the node name
    /// ([`super::host_posix::run_host_name`]), so a handler and a child it starts cannot name
    /// two different hosts.
    node_name: String,
}

impl MachineFacts {
    /// What the environment of an invocation configured for `architecture` and running with
    /// `environment` IS.
    #[must_use]
    pub(super) fn of(
        architecture: &str,
        environment: &::std::collections::BTreeMap<String, String>,
    ) -> Self {
        Self {
            architecture: architecture.to_string(),
            node_name: super::host_posix::run_host_name(environment),
        }
    }

    /// The programs a managed runtime's sandbox reports that machine with.
    ///
    /// Every execution environment has them: a function is always configured for an instruction
    /// set, so there is no sandbox here whose child cannot say what it is on.
    #[must_use]
    pub(super) fn programs(&self) -> Box<dyn EnvironmentPrograms> {
        Box::new(MachinePrograms {
            facts: self.clone(),
        })
    }
}

/// The system-identity programs of one execution environment.
///
/// Holds the two readings those programs answer from and nothing else — no engine, no store
/// guard and no host handle is reachable from a program.
#[derive(Debug)]
struct MachinePrograms {
    /// What the environment these programs report IS.
    facts: MachineFacts,
}

impl EnvironmentPrograms for MachinePrograms {
    /// `uname` writes the fields its options select and `arch` writes the instruction set alone.
    ///
    /// A program named by a path is the same program, as a shell resolving a name on `PATH`
    /// finds. An invocation carrying an option or an operand these programs are not given
    /// answers `None` — a form this environment performs nothing of — rather than a value that
    /// would not be the answer to what was asked.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = files;
        let written = match command_base_name(name) {
            posix_shell_system_identity::SYSTEM_NAME_PROGRAM => {
                posix_shell_system_identity::written_fields(arguments, &|field| self.field(field))?
            }
            posix_shell_system_identity::ARCHITECTURE_PROGRAM => {
                if !arguments.is_empty() {
                    return None;
                }
                self.field(SystemField::Machine)?
            }
            _ => return None,
        };
        Some(ProgramOutcome {
            status: SUCCESS,
            output: vec![written],
        })
    }

    /// The two programs this sandbox HAS, answered without performing anything: starting a child
    /// process is a command SEARCH before it is a run, so a name the environment provides is
    /// resolved before any of it is performed.
    fn provides(&self, name: &str) -> bool {
        matches!(
            command_base_name(name),
            posix_shell_system_identity::SYSTEM_NAME_PROGRAM
                | posix_shell_system_identity::ARCHITECTURE_PROGRAM
        )
    }
}

impl MachinePrograms {
    /// What this execution environment reports in ONE field of what `uname` writes, and `None`
    /// for a field it holds no value for.
    ///
    /// The operating system a managed runtime runs on, the environment's own name, and the
    /// machine name the Linux kernel gives the instruction set the function is configured for —
    /// the same three readings the run's own operating-system module answers
    /// ([`super::host_posix::install_environment_identity`]). The processor type and the hardware
    /// platform are that same instruction set, which is what a Linux userland reports for them.
    /// The kernel RELEASE and VERSION are the two fields no value is known for: the sandbox names
    /// no kernel of its own, and naming this process's would report the HOST rather than the
    /// function's environment.
    fn field(&self, field: SystemField) -> Option<String> {
        match field {
            SystemField::KernelName => Some(super::host_posix::ENVIRONMENT_SYSTEM.to_string()),
            SystemField::NodeName => Some(self.facts.node_name.clone()),
            SystemField::Machine | SystemField::Processor | SystemField::Platform => {
                Some(super::host_posix::machine_of(&self.facts.architecture).to_string())
            }
            SystemField::OperatingSystem => {
                Some(super::host_posix::ENVIRONMENT_OPERATING_SYSTEM.to_string())
            }
            SystemField::KernelRelease | SystemField::KernelVersion => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree that holds nothing: the programs here reach no file, so what they answer cannot
    /// depend on one.
    struct NoFiles;

    impl ProgramFiles for NoFiles {
        fn read(&self, _path: &str) -> Option<String> {
            None
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }

    /// `arguments` as the owned words an invocation carries.
    fn words(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|word| (*word).to_string()).collect()
    }

    /// The programs of an environment on `architecture` whose log stream is `node_name`.
    fn programs_of(architecture: &str, node_name: &str) -> Box<dyn EnvironmentPrograms> {
        let environment = ::std::collections::BTreeMap::from([(
            super::super::LOG_STREAM_VARIABLE.to_string(),
            node_name.to_string(),
        )]);
        MachineFacts::of(architecture, &environment).programs()
    }

    /// One row: the case, the configured architecture, the program, its options and what the
    /// program writes — `None` for an invocation this environment performs nothing of.
    type MachineCase<'a> = (&'a str, &'a str, &'a str, &'a [&'a str], Option<&'a str>);

    /// RULE: a child of a managed runtime's sandbox reads the instruction set the FUNCTION is
    /// configured for, under the name the Linux kernel gives it — one row per value the model's
    /// `Architecture` enum carries (`smithy_query(query="shape", shape="Architecture")`) and per
    /// way a program asks for it.
    #[test]
    fn a_child_reads_the_instruction_set_the_function_is_configured_for() {
        // (case, the configured architecture, the program, its options, what it writes)
        let rows: &[MachineCase<'_>] = &[
            ("the machine of an x86_64 function", "x86_64", "uname", &["-m"], Some("x86_64")),
            ("the machine of an arm64 function", "arm64", "uname", &["-m"], Some("aarch64")),
            // `arch` "is equivalent to uname -m", so it writes that one field and takes no
            // option at all.
            ("arch on x86_64", "x86_64", "arch", &[], Some("x86_64")),
            ("arch on arm64", "arm64", "arch", &[], Some("aarch64")),
            ("arch with an option it is not given", "arm64", "arch", &["-m"], None),
            // The kernel name is what an invocation selecting no field writes, and a managed
            // runtime's environment is Linux whatever machine this process is on.
            ("no option at all", "arm64", "uname", &[], Some("Linux")),
            ("the kernel name", "x86_64", "uname", &["-s"], Some("Linux")),
            ("the operating system", "x86_64", "uname", &["-o"], Some("GNU/Linux")),
            // The processor type and the hardware platform are that same instruction set.
            ("the processor", "arm64", "uname", &["-p"], Some("aarch64")),
            ("the hardware platform", "arm64", "uname", &["-i"], Some("aarch64")),
            // Several fields in one word are written in the utility's own order.
            (
                "the kernel name and the machine together",
                "arm64",
                "uname",
                &["-ms"],
                Some("Linux aarch64"),
            ),
            // A sandbox that runs no kernel of its own reports no kernel release or version, so
            // an invocation selecting one is a command that did not run.
            ("the kernel release", "x86_64", "uname", &["-r"], None),
            ("the kernel version", "x86_64", "uname", &["-v"], None),
            ("every field, one of which has no value", "x86_64", "uname", &["-a"], None),
            // And a program this catalog has nothing of at all.
            ("another program entirely", "x86_64", "hostname", &[], None),
        ];
        for (case, architecture, program, options, expected) in rows {
            let programs = programs_of(architecture, "env-name");
            let outcome = programs.run(program, &words(options), &mut NoFiles);
            let written = outcome.as_ref().map(|outcome| outcome.output.join(" "));
            assert_eq!(
                written.as_deref(),
                *expected,
                "case {case:?}: expected {program} {options:?} to write {expected:?}, got \
                 {written:?}"
            );
        }
    }

    /// RULE: the two utilities are programs the sandbox HAS, under their bare name and under a
    /// path, and a name it has no program for is not one of them.
    #[test]
    fn the_sandbox_provides_the_two_utilities_under_every_name_they_resolve_by() {
        let programs = programs_of("arm64", "env-name");
        for (case, name, expected) in [
            ("the bare name of the system utility", "uname", true),
            ("the bare name of the architecture utility", "arch", true),
            ("the system utility at its installed path", "/usr/bin/uname", true),
            ("the architecture utility at its installed path", "/bin/arch", true),
            ("a program this catalog has none of", "hostname", false),
            ("a program of another catalog", "aws", false),
        ] {
            let provided = programs.provides(name);
            assert_eq!(
                provided, expected,
                "case {case:?}: expected provides({name:?}) to be {expected}, got {provided}"
            );
        }
    }

    /// RULE: the NODE NAME a child reads is the execution environment's own name, which is the
    /// same reading the run's own operating-system module answers.
    #[test]
    fn a_child_reads_the_name_the_execution_environment_answers_to() {
        for (case, node_name) in [
            ("an environment with a name", "2026/12/17/[$LATEST]abc123"),
            ("an environment with none", ""),
        ] {
            let programs = programs_of("x86_64", node_name);
            let outcome = programs.run("uname", &words(&["-n"]), &mut NoFiles);
            let written = outcome.as_ref().map(|outcome| outcome.output.join(" "));
            assert_eq!(
                written.as_deref(),
                Some(node_name),
                "case {case:?}: expected uname -n to write {node_name:?}, got {written:?}"
            );
        }
    }
}
