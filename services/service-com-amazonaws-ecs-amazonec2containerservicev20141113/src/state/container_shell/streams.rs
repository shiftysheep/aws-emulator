// SPDX-License-Identifier: CC0-1.0

//! The STANDARD STREAMS a container's session WRITES on: what its program writes on each of
//! them, and how a write reaches the container's log driver.
//!
//! One concern of [`super`], held here rather than beside the commands that use it: a write is
//! delivered to the container's log driver A LINE AT A TIME — the `awslogs` driver "sends
//! container logs to Amazon CloudWatch Logs" one event per line — so the line being assembled,
//! which stream it belongs to and the ceiling on how long it may grow are one piece of
//! bookkeeping, and every command of the session writes through it.

use super::*;

impl ContainerShell {
    /// Write `text` to the container's output as written on `source`, delivering every
    /// COMPLETE line in it.
    ///
    /// The `awslogs` driver delivers one log event per line, so a write that does not end a
    /// line waits for the write that does — up to [`MAX_PENDING_LINE_BYTES`], past which
    /// what has been written is delivered as the line it is. A write on the other stream
    /// delivers the pending line first ([`Self::pending_source`]).
    pub(super) async fn write_output(&mut self, text: &str, source: ContainerStream) {
        if source != self.pending_source {
            self.flush_pending_line().await;
            self.pending_source = source;
        }
        for character in text.chars() {
            if character == '\n' {
                self.flush_pending_line().await;
                continue;
            }
            self.pending_line.push(character);
            if self.pending_line.len() >= MAX_PENDING_LINE_BYTES {
                self.flush_pending_line().await;
            }
        }
    }

    /// Deliver the line being assembled, if there is one.
    pub(super) async fn flush_pending_line(&mut self) {
        if self.pending_line.is_empty() {
            return;
        }
        let line = ::std::mem::take(&mut self.pending_line);
        self.output.write_line(&line, self.pending_source).await;
    }

    /// Write `text` to the standard OUTPUT of the command being performed: to the file a
    /// redirection names, to the capture an open substitution or pipeline stage is
    /// collecting, or — when neither — to the container's own output.
    ///
    /// `false` is a write that did not happen, which is the failure the command performing it
    /// reports: a write the filesystem refused, or a capture past its bound.
    pub(super) async fn write_stdout(&mut self, text: &str, redirections: &Redirections) -> bool {
        if redirections.out_to_error {
            // `1>&2`: this command's output goes where its diagnostics go.
            return self.write_error_stream(text, redirections).await;
        }
        self.write_stream(redirections.out.clone(), text, redirections)
            .await
    }

    /// Write `text` to the standard ERROR of the command being performed, which is where a
    /// command reports what it could not do.
    ///
    /// With a redirection of its own it goes to the file that names. With none it is
    /// DELIVERED to the container's output: the log driver "sends container logs" — both of
    /// the streams a container writes — so a diagnostic reaches the container's log stream
    /// exactly as its output does. What it is never part of is a command SUBSTITUTION's
    /// value, which captures standard output alone.
    pub(super) async fn write_stderr(&mut self, text: &str, redirections: &Redirections) -> bool {
        if redirections.error_to_out {
            // `2>&1`: this command's diagnostics go where its output goes, so they are what
            // a redirection takes and what a substitution captures. WHERE that is depends on
            // the order the command's redirections were written in: a duplication written
            // after a redirection of standard output points at that file, and one written
            // before it points at the stream standard output pointed at then — what a
            // substitution captures, or the container's own output
            // ([`Redirections::error_to_out_file`]).
            let duplicated = match redirections.error_to_out_file {
                true => redirections.out.clone(),
                false => None,
            };
            return self.write_stream(duplicated, text, redirections).await;
        }
        self.write_error_stream(text, redirections).await
    }

    /// [`Self::write_stderr`]'s write to the ERROR stream itself, with no duplication
    /// applied: the file a redirection of standard error names, and otherwise the container's
    /// own output.
    pub(super) async fn write_error_stream(
        &mut self,
        text: &str,
        redirections: &Redirections,
    ) -> bool {
        if let Some((path, _)) = redirections.error.clone() {
            // The file was opened before the command ran, so each write ADDS to it.
            if self.filesystem.write(&path, text, true).is_err() {
                self.redirect_failed = true;
                return false;
            }
            return true;
        }
        self.write_output(text, ContainerStream::StandardError).await;
        true
    }

    /// [`Self::write_stdout`]'s and [`Self::write_stderr`]'s one write.
    pub(super) async fn write_stream(
        &mut self,
        target: Option<(String, bool)>,
        text: &str,
        redirections: &Redirections,
    ) -> bool {
        if let Some((path, _)) = target {
            if let Err(refusal) = self.filesystem.write(&path, text, true) {
                // The diagnostic cannot go through a duplication onto the very stream whose
                // write just failed, so it is reported on the error stream itself.
                let reported = format!(
                    "{SHELL_NAME}: can't create {path}: {}\n",
                    refusal.message()
                );
                self.write_error_stream(&reported, redirections).await;
                self.redirect_failed = true;
                return false;
            }
            return true;
        }
        if let Some(capture) = self.captures.last_mut() {
            if capture.text.len().saturating_add(text.len()) > capture.limit {
                capture.overflowed = true;
                return false;
            }
            capture.text.push_str(text);
            return true;
        }
        self.write_output(text, ContainerStream::StandardOutput).await;
        true
    }
}
