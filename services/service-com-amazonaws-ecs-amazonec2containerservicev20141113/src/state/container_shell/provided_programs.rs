// SPDX-License-Identifier: CC0-1.0

//! The programs a container's session performs out of the catalogs this workspace SHARES, and
//! the two clients its environment provides: the text filters and the `awk` language
//! ([`::service_common::posix_shell_text_filters`],
//! [`::service_common::posix_shell_awk`]), the AWS CLI its task role's calls are made with
//! ([`super::super::container_aws_cli`]) and the HTTP client a request to a server of its own
//! task is made with ([`super::super::container_http_client`]).
//!
//! Each reads ONE input — the file its invocation names or the standard input this session
//! resolved for it — and writes what that catalog computed; nothing of an invocation is
//! interpreted here, so a form the catalog does not perform is a command this container could
//! not run ([`super::ContainerShell::declined`]).

use super::*;

impl ContainerShell {
    /// Perform one of the TEXT FILTERS over its one input: the file it names, or standard
    /// input.
    ///
    /// What it writes is what [`::service_common::posix_shell_text_filters`] computed over
    /// those bytes — a count, a selection, a digest — and nothing of the invocation is
    /// interpreted here. An option or operand form that module does not perform is a command
    /// this container could not run, a file this filesystem will not read is reported the way
    /// the file commands report one, and a filter with no input at all could not run either:
    /// there is no terminal behind standard input here.
    ///
    /// The one option read HERE is `tail`'s FOLLOW ([`follow_free_arguments`]): what it asks for
    /// is not a computation over text but a program that does not END, which only a session with
    /// a clock can perform.
    pub(super) async fn run_text_filter(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        use ::service_common::posix_shell_text_filters::{Filter, STANDARD_INPUT_LABEL};
        // "tail -f": the lines it has are written, and then the utility goes on waiting.
        let followed = follow_free_arguments(name, arguments);
        let read_as = followed.as_deref().unwrap_or(arguments);
        let Some(filter) = Filter::read(name, read_as) else {
            return self.declined();
        };
        let (label, input) = match filter.file() {
            Some(path) => match self.read_file_operand(name, path, redirections).await {
                Ok(held) => (path.to_string(), held),
                Err(status) => return status,
            },
            None => match self.read_standard_input(name, redirections).await {
                Ok(input) => (STANDARD_INPUT_LABEL.to_string(), input),
                Err(status) => return status,
            },
        };
        let written = match filter.perform(&label, &input) {
            Ok(performed) => performed,
            // An input the utility cannot compute over: what it writes about it goes to
            // standard error, and nothing is written to standard output.
            Err(refusal) => {
                self.write_stderr(&format!("{refusal}\n"), redirections).await;
                return EXIT_FAILURE;
            }
        };
        if !self.write_stdout(&written.written, redirections).await {
            return EXIT_FAILURE;
        }
        // A FOLLOW does not end where the input does: "tail shall not terminate after the last
        // line of the input file has been copied, but shall read and copy further bytes from the
        // input file when they become available" — so what the program does next is nothing, and
        // the container is up until it is stopped or this run's own bound ends it, exactly as a
        // wait with no end of its own leaves it ([`Self::run_sleep`]).
        if followed.is_some() && self.wait_for(None).await {
            // The signal arrived while this command was still outstanding, exactly as it does
            // inside a wait: the shell was waiting on it
            // ([`super::ContainerShell::signalled_in_wait`]).
            self.signalled_in_wait = true;
            // "If sleep receives a signal, it shall exit with a status greater than zero" —
            // the status a signal gives a command, which is what ends this one too.
            return EXIT_SIGNAL_BASE + SIGTERM_NUMBER;
        }
        // The status of a utility that reports a SELECTION is that selection
        // (`posix_shell_text_filters::Selection`): a `grep` of this container's filesystem
        // that selected nothing answers the status an `if` around it branches on.
        if written.selected == Some(false) {
            return EXIT_FAILURE;
        }
        EXIT_SUCCESS
    }

    /// One file of this container's FILESYSTEM, read for a utility that was given its path, or
    /// the status such a utility answers for a path it could not read — reported on standard
    /// error in the wording this session reports an unreadable operand in.
    pub(super) async fn read_file_operand(
        &mut self,
        name: &str,
        path: &str,
        redirections: &Redirections,
    ) -> Result<String, i32> {
        match self.filesystem.read(path) {
            Ok(held) => Ok(held),
            Err(refusal) => {
                self.write_stderr(
                    &format!("{name}: {path}: {}\n", refusal.message()),
                    redirections,
                )
                .await;
                Err(EXIT_FAILURE)
            }
        }
    }

    /// Run an `awk` PROGRAM over the one input its invocation names: the file it was given, or
    /// standard input.
    ///
    /// The utility belongs in this container's catalog for the reason the text filters above it
    /// do: its whole effect is inside this session — one input read, its two streams written, a
    /// status answered — so it is performed in process. What a program MEANS is the language
    /// implementation's ([`::service_common::posix_shell_awk`]), the same one every other
    /// caller-supplied script of this workspace runs an `awk` program through, together with the
    /// containment and the bounds stated there; nothing of the language is read here.
    ///
    /// The program's TEXT and its INPUT are this container's: a `-f` program file and a file
    /// operand are read through the container's own filesystem, and an invocation naming neither
    /// reads what the stage before it in a pipeline wrote.
    ///
    /// An invocation form, or a program, that module performs nothing of is a command this
    /// container could not run ([`Self::declined`]) rather than a status nothing computed — the
    /// image holds the `awk` such a program needs — and a file this filesystem will not read is
    /// the utility's own failure, reported as every other utility of this session reports one.
    pub(super) async fn run_awk(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        use ::service_common::posix_shell_awk::{performed, AwkInvocation, AWK_COMMAND};

        let Some(invocation) = AwkInvocation::read(arguments) else {
            return self.declined();
        };
        // `-f progfile` carries the program in a FILE of this container's filesystem, read
        // exactly as the input operand below is.
        let program = match (invocation.program_file(), invocation.program()) {
            (Some(path), _) => match self.read_file_operand(AWK_COMMAND, path, redirections).await {
                Ok(held) => held,
                Err(status) => return status,
            },
            (None, Some(program)) => program.to_string(),
            (None, None) => return self.declined(),
        };
        let input = match invocation.input_file() {
            Some(path) => match self.read_file_operand(AWK_COMMAND, path, redirections).await {
                Ok(held) => held,
                Err(status) => return status,
            },
            // There is no terminal behind standard input here, so an invocation that is handed
            // nothing at all reads NOTHING AT ALL: the empty input a program whose rules are all
            // `BEGIN` actions reads anyway, rather than a command that did not run.
            None if redirections.input.is_none() => {
                self.standard_input(redirections).unwrap_or_default()
            }
            // A standard input REDIRECTED from a file this filesystem will not read is the
            // utility's own failure, and keeps it.
            None => match self.read_standard_input(AWK_COMMAND, redirections).await {
                Ok(input) => input,
                Err(status) => return status,
            },
        };
        // The interpreter gives one program a DEADLINE of its own and waits on the thread it
        // performs it on, so the run is performed off this executor — the same way a program of
        // the container's own runtime is started ([`Self::run_node_program`]) — and the wait on it
        // is an await point a cancellation or a shutdown can land on while a program runs.
        let run = ::tokio::task::spawn_blocking(move || performed(&invocation, &program, &input))
            .await;
        // A thread this emulator could not finish the run on claims nothing about the container,
        // exactly as a program it holds no engine for does.
        let Ok(Some(run)) = run else {
            return self.declined();
        };
        if !run.errors.is_empty() {
            self.write_stderr(&run.errors, redirections).await;
        }
        if !run.output.is_empty() && !self.write_stdout(&run.output, redirections).await {
            return EXIT_FAILURE;
        }
        run.status
    }

    /// Perform the container's `aws` command: the transfers and the publish of
    /// [`super::container_aws_cli`], against the account's own services as the task role.
    ///
    /// The invocation itself is read by the shared reading of that program, so an invocation
    /// it performs nothing of — another command group, another command, an option, an operand
    /// form — is a command this container could not run ([`Self::declined`]) rather than a
    /// transfer, and so is an `aws` command in a session the container's environment provides
    /// no CLI to. What the command WROTE goes through this session's own streams: the
    /// transfer's report on standard output, and the account of one that was not made on
    /// standard error, which is where the CLI writes it.
    ///
    /// Standard input is TAKEN only for the one invocation that reads it — an upload from the
    /// CLI's stream operand — so every other command leaves the stream to whoever reads it.
    pub(super) async fn run_aws_cli(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some(cli) = self.aws.clone() else {
            return self.declined();
        };
        let input = if ::service_common::aws_s3_cli::reads_standard_input(arguments) {
            self.standard_input(redirections)
        } else {
            None
        };
        let performed = cli
            .perform(arguments, input.as_deref(), &mut self.filesystem)
            .await;
        let Some(outcome) = performed else {
            return self.declined();
        };
        if !outcome.errors.is_empty() {
            self.write_stderr(&outcome.errors, redirections).await;
        }
        if !outcome.output.is_empty() && !self.write_stdout(&outcome.output, redirections).await {
            return EXIT_FAILURE;
        }
        outcome.status
    }

    /// Perform one request of the container's HTTP client: the fetch of
    /// [`super::container_http_client`], answered by a server of this container's own task or of
    /// another workload the account's network delivers to it.
    ///
    /// The invocation is read by the shared reading of that client, so one it performs nothing
    /// of — a host this container has no network to reach, a scheme it makes no request over, an
    /// option form that reading does not read — is a command this container could not run
    /// ([`Self::declined`]), and so is such a request in a session whose task this emulator
    /// holds no address for. The response's own PROTOCOL HEADERS go first, for an invocation
    /// that asked for them (`-i`, and `-D`, which names the file they are saved in instead).
    /// What was FETCHED goes through this session's own streams, or to the
    /// file the invocation asked it to be saved at — and a save that did not happen is the
    /// status that client reports for one. What the invocation asked the client to WRITE once
    /// the transfer is over goes to this session's own output whatever became of the document,
    /// which is what makes `-o /dev/null -w '%{http_code}'` report the status alone.
    pub(super) async fn run_http_client(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let Some(client) = self.http.clone() else {
            return self.declined();
        };
        let Some(fetched) = client.fetch(name, arguments) else {
            return self.declined();
        };
        let mut status = fetched.status;
        // The response's own PROTOCOL HEADERS, for an invocation that asked for them: before the
        // document on the client's own output (`-i`, `-I`), in the file `-D` named, or — for the
        // downloader asked to report the server's response (`-S`) — among its own diagnostics
        // ([`super::container_http_client`]).
        if let Some(headers) = fetched.headers {
            match &fetched.headers_to {
                container_http_client::HeadersTo::File(path) => {
                    if self.filesystem.write(path, &headers, false).is_err() {
                        return ::service_common::instance_metadata_service::WRITE_ERROR;
                    }
                }
                container_http_client::HeadersTo::Output => {
                    if !self.write_stdout(&headers, redirections).await {
                        return EXIT_FAILURE;
                    }
                }
                container_http_client::HeadersTo::Diagnostics => {
                    if !self.write_stderr(&headers, redirections).await {
                        return EXIT_FAILURE;
                    }
                }
                container_http_client::HeadersTo::Nowhere => {}
            }
        }
        if let Some(document) = fetched.document {
            match fetched.save_to {
                Some(path) => {
                    if self.filesystem.write(&path, &document, false).is_err() {
                        return ::service_common::instance_metadata_service::WRITE_ERROR;
                    }
                }
                None => {
                    if !self.write_stdout(&document, redirections).await {
                        return EXIT_FAILURE;
                    }
                }
            }
        }
        if let Some(written) = fetched.written_out {
            if !self.write_stdout(&written, redirections).await {
                status = EXIT_FAILURE;
            }
        }
        status
    }
}
