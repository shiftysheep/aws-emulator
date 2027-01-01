// SPDX-License-Identifier: CC0-1.0

//! The build environment's SHELL: what ONE command line of a buildspec does.
//!
//! # The rule this module implements
//!
//! A build's phase commands are command LINES, which CodeBuild hands to the shell of the
//! build environment; what the build reports for a phase is the status that shell answered
//! with — zero for a command that ran to success, non-zero otherwise — so the outcome of a
//! build follows from running its own commands and from nothing else.
//!
//! # What runs them
//!
//! [`::service_common::posix_shell_session`], the workspace's ONE bounded, session-local
//! POSIX/bash session: the grammar is `brush-parser`'s, the catalog of utilities it performs
//! is session-local, every other command and every command FORM and expansion it does not
//! perform fails closed with the status a shell answers for a command it cannot run, and all
//! of its bounds — the command budget, the line size, the nesting count, the expansion sizes
//! and the variable store — are stated there. That module also states why the project's
//! EXECUTING half, `brush-core`, is not a dependency of this workspace.
//!
//! A build's session is that session with the statuses POSIX gives those conditions, the
//! shared bounds, and what its commands WROTE kept for the build's log: the bytes a command
//! writes are what a build's log group carries ([`super::build_run`] delivers them), so this
//! session keeps them, bounded by [`MAX_LOG_LINES`] and [`MAX_LOG_LINE_BYTES`]. The agent's
//! own line naming each command it RUNS is kept in front of that command's lines
//! ([`RUNNING_COMMAND`]), because a build's log is the account of the run — which command
//! produced which output, and which command the build ended on. What a
//! performed command contributes to the build is its exit status, the lines it wrote, the
//! variables it sets (a buildspec's `env/exported-variables` are read back off this session)
//! and the files it writes into the session's own working tree, which the commands after it
//! read, and which is what [`BuildShell`] exposes.
//!
//! That working tree is the build environment's own storage — the source directory a build
//! runs in — so the session is given the file utilities over it
//! ([`::service_common::posix_shell_session::ShellSession::with_file_utilities`]): the
//! service SEEDS it with the files the build is to find there (a source archive it
//! downloaded, a path it restored from the cache) and takes back out what the commands
//! produced, which is what the build's artifacts and its cache are selected from.
//!
//! WHICH of that storage the build's commands may write follows from the compute type the
//! build runs on ([`BuildEnvironment`]): a Lambda-compute build environment is read-only
//! apart from the directory for temporary files, so a command of it that writes elsewhere
//! fails the way a write to a read-only file system fails.
//!
//! The commands the build ENVIRONMENT provides beyond the shell's own utilities are the
//! programs of the runtimes this build installed ([`super::runtime_versions`]) and the TOOLS
//! the managed image carries ([`super::build_tools`]) — together [`super::BuildPrograms`],
//! which the session asks for a command its catalog does not name.
//!
//! What the environment already HOLDS when the first command runs is the IMAGE's own
//! filesystem ([`super::build_image`]), seeded into the same tree: the build runs inside
//! that image, so its files are there to be read. They are the environment's rather than
//! the build's output, so [`BuildShell::files`] leaves them out of what the run takes back
//! out of the tree.

use std::collections::BTreeMap;

/// How many lines of what its commands wrote ONE build keeps for its log.
///
/// CHOSEN, not an AWS limit: the lines are kept in this process until the build's log is
/// delivered, so how many one build may keep is bounded here. Past it a line is not kept.
pub const MAX_LOG_LINES: usize = 2_048;

/// How many bytes one kept line carries; a longer line is truncated rather than dropped, so
/// what the command wrote is still in the log. CHOSEN for the same reason as
/// [`MAX_LOG_LINES`].
pub const MAX_LOG_LINE_BYTES: usize = 16 * 1024;

/// What the build agent writes into the log before it RUNS one command line, in front of the
/// command as the buildspec wrote it: a build's log is the agent's own account of the build,
/// and this is the line that says which command the output after it came from. It is a line
/// the agent wrote ITSELF, so it is framed the way the agent's other lines are
/// ([`super::build_log_lines`]) — which is what tells it apart from the output of the command
/// it names.
const RUNNING_COMMAND: &str = "Running command ";

/// WHERE a build's input source is unpacked and its commands run: the primary source
/// directory of the build environment, which CodeBuild publishes to the build's commands as
/// `CODEBUILD_SRC_DIR` ("the directory path that CodeBuild uses for the build … for example,
/// `/tmp/src123456789/src`").
///
/// The path itself is THIS EMULATOR's: CodeBuild's own carries a per-build number, and nothing
/// a build observes follows from which number it is. What follows from this is only that the
/// directory is ABSOLUTE and that it is the one the build's commands are in: a path a command
/// names without a directory is a path of this directory, `pwd` writes it, and `cd` moves
/// between its subdirectories ([`::service_common::posix_shell_session::ShellSession::rooted_at`]).
///
/// A build on LAMBDA compute runs under the directory for temporary files instead, for the
/// reason [`BuildEnvironment`] states.
pub(super) const SOURCE_DIRECTORY: &str = "/codebuild/output/src/src";

/// The ONE directory of a Lambda-compute build environment its commands may write
/// ([`BuildEnvironment`]), which is the directory a POSIX system keeps temporary files in.
pub(super) const TEMPORARY_DIRECTORY: &str = "/tmp";

/// [`SOURCE_DIRECTORY`] for a build on LAMBDA compute: the same directory under the one
/// directory such a build may write, since a build whose source directory it could not write
/// could not build at all.
pub(super) const LAMBDA_SOURCE_DIRECTORY: &str = "/tmp/codebuild/output/src/src";

/// How the model spells the compute types that run a build on LAMBDA compute
/// (`smithy_query(query="shape",shape="ComputeType")`: `BUILD_LAMBDA_1GB`, `BUILD_LAMBDA_2GB`,
/// `BUILD_LAMBDA_4GB`, `BUILD_LAMBDA_8GB`, `BUILD_LAMBDA_10GB`) — keyed to the prefix they
/// share, so a size the type gains later is that same compute.
const LAMBDA_COMPUTE_PREFIX: &str = "BUILD_LAMBDA_";

/// The build environment's own STORAGE, as the shell that runs the build's commands sees it:
/// the directory those commands are in, and the directories of it they may WRITE.
///
/// A build on LAMBDA compute runs in a container whose file system is read-only apart from the
/// directory for temporary files, so a command of it that writes anywhere else fails the way a
/// write to a read-only file system fails — and its source directory is under that one
/// writable directory, because a build that could not write its own source directory could
/// install nothing and produce nothing. Every other compute type runs in a container whose
/// storage its commands write throughout, which is a build environment that declares no
/// writable directory at all.
#[derive(Debug, Clone, Copy)]
pub(super) struct BuildEnvironment {
    /// The directory the build's commands are in, which is where its source was unpacked.
    pub(super) source_directory: &'static str,
    /// The directories of that storage a command may write; EMPTY for an environment whose
    /// storage is writable throughout.
    pub(super) writable_only_under: &'static [&'static str],
}

impl BuildEnvironment {
    /// The environment a build whose compute type is `compute_type` runs in.
    pub(super) fn of(compute_type: &str) -> Self {
        if compute_type.trim().starts_with(LAMBDA_COMPUTE_PREFIX) {
            return Self {
                source_directory: LAMBDA_SOURCE_DIRECTORY,
                writable_only_under: &[TEMPORARY_DIRECTORY],
            };
        }
        Self {
            source_directory: SOURCE_DIRECTORY,
            writable_only_under: &[],
        }
    }
}

/// How many seconds of `sleep` ONE build's commands may state they took, in total.///
/// A build runs no longer than the longest execution timeout it may be given:
/// `Build$timeoutInMinutes` is "How long, in minutes, from 5 to 2160 (36 hours), for
/// CodeBuild to wait before timing out this build if it does not get marked as completed",
/// so a build is already over at 2160 minutes and no phase of it occupies the time past
/// that. The session states no time beyond this
/// ([`::service_common::posix_shell_session::Bounds::sleep_seconds`]).
pub const MAX_SLEEP_SECONDS: u64 = 2_160 * 60;

/// The session one build's commands run in: the shared session, configured as a build's,
/// with the programs the runtimes this build installed provide.
#[derive(Debug)]
pub(super) struct BuildShell {
    session: ::service_common::posix_shell_session::ShellSession,
    /// The variables the build's session STARTS with, kept so that a phase whose commands
    /// each run in a shell of their own can be given them again
    /// ([`BuildShell::restart_session`]).
    variables: BTreeMap<String, String>,
    /// The paths the build's IMAGE presents in the environment's filesystem, which the
    /// build itself did not produce.
    image_paths: Vec<String>,
    /// The build's LOG as it has been written since the run last took it: the agent's line
    /// for each command this shell ran, each followed by what that command wrote
    /// ([`BuildShell::take_written`]).
    log: Vec<String>,
    /// How many lines this shell has kept over the whole build, which is what
    /// [`MAX_LOG_LINES`] bounds: the run TAKES the lines of each phase as that phase ends, so
    /// what [`BuildShell::log`] holds is only the phase in hand.
    kept: usize,
    /// How many of the session's output and error lines are in [`BuildShell::log`] already,
    /// so each command contributes the lines IT wrote and no line is kept twice.
    kept_output: usize,
    /// See [`BuildShell::kept_output`].
    kept_errors: usize,
}

impl BuildShell {
    /// A session holding `variables`, with `programs`' programs, `image_files` already in
    /// its tree and the build's whole command budget left.
    ///
    /// `bash` is whether the build's specification selected THAT shell for its commands, which
    /// is what decides the bash-only forms the session performs
    /// (`::service_common::posix_shell_session::ShellSession::as_bash`).
    ///
    /// `environment` is the STORAGE the build's compute type gives it ([`BuildEnvironment`]):
    /// the directory its commands are in, and the directories of that storage they may write.
    pub(super) fn new(
        variables: BTreeMap<String, String>,
        programs: super::BuildPrograms,
        image_files: &[(String, String)],
        bash: bool,
        environment: BuildEnvironment,
    ) -> Self {
        let session = ::service_common::posix_shell_session::ShellSession::with_programs(
            variables.clone(),
            // The shared statuses and bounds, and the lines its commands write kept for
            // the build's log: see this module's header.
            ::service_common::posix_shell_session::SessionConfig {
                output: Some(::service_common::posix_shell_session::OutputLimits {
                    lines: MAX_LOG_LINES,
                    line_bytes: MAX_LOG_LINE_BYTES,
                }),
                // A build REPORTS how long each of its phases took, so the time its
                // commands state they took is time this session may state
                // ([`MAX_SLEEP_SECONDS`]).
                bounds: ::service_common::posix_shell_session::Bounds {
                    sleep_seconds: MAX_SLEEP_SECONDS,
                    ..::service_common::posix_shell_session::Bounds::default()
                },
                ..::service_common::posix_shell_session::SessionConfig::default()
            },
            Box::new(programs),
        )
        // The build environment has a working directory of its own, so the file
        // utilities are commands this session performs over it — and that directory is the
        // build's own SOURCE directory, which its commands are in
        // ([`BuildEnvironment::source_directory`]). A build environment whose storage is
        // read-only apart from some directories lets its commands write only those
        // ([`BuildEnvironment::writable_only_under`]), which is how a Lambda-compute build
        // environment is.
        .with_file_utilities()
        .rooted_at(environment.source_directory)
        .writable_only_under(environment.writable_only_under);
        // The SHELL the build's specification selected: a build that asked for bash has its
        // commands performed by bash, which performs that shell's own forms.
        let session = if bash { session.as_bash() } else { session };
        let mut shell = Self {
            session,
            variables,
            image_paths: Vec::new(),
            log: Vec::new(),
            kept: 0,
            kept_output: 0,
            kept_errors: 0,
        };
        // The DIRECTORY FOR TEMPORARY FILES the build environment presents: every build
        // container has one, and CodeBuild publishes it as the one directory a Lambda-compute
        // environment lets its commands write ([`BuildEnvironment`]), so a command of any
        // build may enter it and write there before anything has been written under it. A
        // session's own tree holds a directory only for as long as a file lies under it, so
        // without this seed `cd /tmp` in a build's first command would be refused as a
        // directory that is not there.
        if !shell.session.put_directory(TEMPORARY_DIRECTORY) {
            ::tracing::debug!(
                directory = TEMPORARY_DIRECTORY,
                "a build's working tree could not hold the environment's temporary directory"
            );
        }
        for (path, contents) in image_files {
            // A file the tree could not hold is one the commands will not find, and it is
            // not claimed to be there either.
            if shell.session.put_file(path, contents) {
                shell.image_paths.push(path.clone());
            } else {
                ::tracing::debug!(
                    %path,
                    "a build's working tree could not hold a file of the image it runs in"
                );
            }
        }
        shell
    }

    /// Seed a file the build is to find in its working tree, answering whether the tree
    /// took it — what an unpacked source archive and a restored cache path arrive through.
    pub(super) fn put_file(&mut self, path: &str, contents: &str) -> bool {
        self.session.put_file(path, contents)
    }

    /// The files this build's working tree holds, in path order: what its commands
    /// produced, which is what its artifacts and its cache are selected from.
    ///
    /// The files the IMAGE presents are not among them: they are the environment the build
    /// ran in rather than output the build produced, so nothing selects an artifact or a
    /// cached path out of them.
    pub(super) fn files(&self) -> Vec<(&str, &str)> {
        self.session
            .tree_files()
            .into_iter()
            .filter(|(path, _)| !self.image_paths.iter().any(|image| image == path))
            .collect()
    }

    /// Forget an `exit` that ended one of this build's command blocks, so the block the
    /// build runs next — a phase's `finally` block — runs as the program it is.
    pub(super) fn clear_exit(&mut self) {
        self.session.clear_exit();
    }

    /// Run the next command in a SHELL OF ITS OWN: the build environment and its working tree
    /// stay as they are, and the session is back to what a fresh instance of the shell starts
    /// with — the variables the build was given, the directory its commands start in, and no
    /// `exit`
    /// (`::service_common::posix_shell_session::ShellSession::restart_program`).
    ///
    /// What a buildspec version 0.1 phase runs its commands in: each of them runs in a
    /// separate instance of the shell, so a variable one exported and a directory it entered
    /// are gone by the next, while the files it wrote are still there to be read.
    pub(super) fn restart_session(&mut self) {
        self.session.restart_program(self.variables.clone());
    }

    /// The value this session holds for `name`, or `None` when it holds none.
    pub(super) fn variable(&self, name: &str) -> Option<&str> {
        self.session.variable(name)
    }

    /// The status `exit` ended this session with, or `None` while nothing has.
    pub(super) fn exit_status(&self) -> Option<i32> {
        self.session.exit_status()
    }

    /// How long this build's commands have stated they took so far, in milliseconds.
    ///
    /// The session performs the commands in process and spends none of the host's clock on
    /// them, so what a command states it took is the time it took
    /// ([`::service_common::posix_shell_session::ShellSession::slept`]) — and a build
    /// REPORTS that time, as the window each of its phases occupied. Saturating: a session
    /// may state no more than [`MAX_SLEEP_SECONDS`], which is far inside this range.
    pub(super) fn slept_millis(&self) -> i64 {
        i64::try_from(self.session.slept().as_millis()).unwrap_or(i64::MAX)
    }

    /// Run one command LINE and answer the status the shell answered for it.
    ///
    /// The build's log gets the agent's own line naming the command first
    /// ([`RUNNING_COMMAND`]), and then the lines that command itself wrote, so the log reads
    /// as the account of the run it is: a client reading it sees which command each line came
    /// from, and sees the command a build ended on even when that command wrote nothing.
    ///
    /// `at_millis` is where the build's clock stands as the command starts, which is the
    /// instant the agent's line for it carries ([`super::build_log_lines::runner_line`]).
    pub(super) fn run(&mut self, line: &str, at_millis: i64) -> i32 {
        self.keep(super::build_log_lines::runner_line(
            at_millis,
            &format!("{RUNNING_COMMAND}{line}"),
        ));
        let status = self.session.run(line);
        self.keep_written();
        status
    }

    /// Keep one line the build's RUNNER wrote about the command that just ran, framed the way
    /// the runner's lines are ([`super::build_log_lines::runner_line`]).
    ///
    /// Kept HERE rather than beside the phase's own lines because it belongs between what that
    /// command wrote and the end of the phase it ran in: it is the runner's account of that
    /// command, not of the phase.
    pub(super) fn keep_runner(&mut self, at_millis: i64, text: &str) {
        self.keep(super::build_log_lines::runner_line(at_millis, text));
    }

    /// Keep one line of the build's log, bounded the way the session bounds what a command
    /// wrote ([`MAX_LOG_LINES`], [`MAX_LOG_LINE_BYTES`]): past the count a line is not kept,
    /// and a longer line is truncated rather than dropped.
    fn keep(&mut self, line: String) {
        if self.kept >= MAX_LOG_LINES {
            return;
        }
        let kept = if line.len() > MAX_LOG_LINE_BYTES {
            line.chars()
                .scan(0usize, |held, character| {
                    *held += character.len_utf8();
                    (*held <= MAX_LOG_LINE_BYTES).then_some(character)
                })
                .collect()
        } else {
            line
        };
        self.kept += 1;
        self.log.push(kept);
    }

    /// Keep the lines the session has written since the last command, which are the ones the
    /// command that just ran wrote: its output first and then its diagnostics, because the
    /// session keeps the two streams apart and a log carries both.
    fn keep_written(&mut self) {
        let written: Vec<String> = self
            .session
            .output()
            .iter()
            .skip(self.kept_output)
            .chain(self.session.errors().iter().skip(self.kept_errors))
            .cloned()
            .collect();
        self.kept_output = self.session.output().len();
        self.kept_errors = self.session.errors().len();
        for line in written {
            self.keep(line);
        }
    }

    /// TAKE what this build's log has carried since the last call: the agent's line for each
    /// command the build ran, each followed by what that command wrote on either of its
    /// streams.
    ///
    /// The session keeps the two streams apart (a diagnostic is not what a redirection takes
    /// or a substitution captures), and a log carries both, so the delivery joins them here.
    ///
    /// Taken rather than read, because the run writes the runner's own phase lines AROUND
    /// these: it takes the lines of each phase as that phase ends, so the log it assembles
    /// reads in the order the build produced it.
    pub(super) fn take_written(&mut self) -> Vec<String> {
        // Anything the session wrote while no command of this build was running is still
        // the build's output, so it is kept too.
        self.keep_written();
        ::std::mem::take(&mut self.log)
    }
}
