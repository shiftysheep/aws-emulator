// SPDX-License-Identifier: CC0-1.0

//! WHERE one command's three standard streams go, as the session performing it writes them:
//! the file a redirection named, the command substitution being captured, the duplication of
//! one standard stream onto the other, and — with none of those — what the session keeps for
//! its caller.
//!
//! One place, so every command of a session writes its output and its diagnostics the same
//! way, and so the ORDER a command's redirections were written in is read in exactly one spot
//! ([`Redirections::error_to_out_file`]).

use super::*;

impl ShellSession {
    /// Write `text` to the program's standard OUTPUT, as one write of a command: to the
    /// path a redirection names, to the command substitution being captured, or — when
    /// neither — to what the session keeps for its caller.
    ///
    /// `false` is a write that did not happen, which is the failure the command performing
    /// it reports: a redirection the tree refused, or a capture past
    /// [`Bounds::substitution_bytes`].
    pub(super) fn write_stdout(&mut self, text: &str, redirections: &Redirections) -> bool {
        if redirections.out_to_error {
            // `1>&2`: this command's output goes where its diagnostics go.
            return self.write_error_stream(text, redirections);
        }
        self.write_stream(redirections.out.clone(), text)
    }

    /// [`Self::write_stdout`] for a write of BYTES: what a program whose output is the payload it
    /// computed wrote ([`ProgramByteStreams`]) rather than lines of text.
    ///
    /// A standard stream carries BYTES, so a payload written to one lands as the bytes the program
    /// wrote wherever that stream holds bytes: a file of the tree this session works over, and the
    /// capture a pipeline's stage or a redirected command writes into ([`Capture::held`]) — which
    /// is what makes `program > FILE` leave exactly those bytes on the machine and `program |
    /// digest` digest exactly them. What the SESSION keeps for its caller is lines of text, so
    /// what is kept of such a payload is the text those bytes spell.
    pub(super) fn write_stdout_bytes(&mut self, bytes: &[u8], redirections: &Redirections) -> bool {
        if redirections.out_to_error {
            // `1>&2`: this command's output goes where its diagnostics go, which carry text.
            return self.write_stderr(&String::from_utf8_lossy(bytes), redirections);
        }
        self.write_stream_bytes(redirections.out.clone(), bytes)
    }

    /// Write `text` to the program's standard ERROR, which is where a command reports what
    /// it could not do.
    ///
    /// With a redirection of its own it goes to the file or device that names, and NOT to
    /// where standard output is going: standard error is not what a command substitution
    /// captures, and not what a redirection of standard output takes. With none, it reaches
    /// what the session keeps only for a session given a MACHINE's tree, whose console is
    /// where a guest's diagnostics are read; for every other session a diagnostic is not part
    /// of what the program wrote, so nothing keeps it.
    pub(super) fn write_stderr(&mut self, text: &str, redirections: &Redirections) -> bool {
        // Something was said about the command being performed, so the shell does not have to
        // say anything for it itself ([`Self::said_why`]).
        self.said_why = true;
        if redirections.error_to_out {
            // `2>&1`: this command's diagnostics go where its output goes, so they are what
            // a redirection takes, what a substitution captures and what the caller reads as
            // standard output. A duplication written before this command's own redirection of
            // standard output points at the stream BELOW the capture that redirection opened
            // ([`Self::diagnostics_below_capture`]).
            if self.diagnostics_below_capture == Some(self.captures.len()) {
                return match self.captures.len().checked_sub(2) {
                    Some(below) => self.write_capture(below, text),
                    None => {
                        self.keep_output(text);
                        true
                    }
                };
            }
            return self.write_stream(redirections.out.clone(), text);
        }
        self.write_error_stream(text, redirections)
    }

    /// [`Self::write_stderr`]'s write to the ERROR stream itself, with no duplication
    /// applied: the file or device a redirection of standard error names, and otherwise what
    /// the session keeps.
    ///
    /// The file was already opened by the command carrying that redirection
    /// ([`Self::run_simple_command`]), so this ADDS to it: the diagnostics one command writes
    /// are one file's content, in the order it wrote them.
    pub(super) fn write_error_stream(&mut self, text: &str, redirections: &Redirections) -> bool {
        // Something was said about the command being performed ([`Self::said_why`]).
        self.said_why = true;
        if let Some((path, append)) = redirections.error.clone() {
            if !self.write_path(&path, text, append) {
                self.redirect_failed = true;
                return false;
            }
            return true;
        }
        // A COMPOUND command that duplicated standard error onto its own redirected output
        // takes the diagnostics of the commands inside it ([`Self::run_redirected_compound`]),
        // so they reach the file that redirection names beside their output.
        if self.errors_into_capture == Some(self.captures.len()) {
            return self.write_stream(None, text);
        }
        // Kept for the caller that reports the two streams separately ([`Self::errors`]),
        // and ALSO on the console of a session given a machine's tree, which is where a
        // guest's diagnostics are read — unless the caller reports the two as members of its
        // own ([`Self::reporting_both_streams`]), for which they are separate streams.
        self.keep_error(text);
        if (self.volume.is_some() || self.console_stream) && !self.separate_errors {
            self.keep_output(text);
        }
        true
    }

    /// [`Self::write_stdout`]'s and [`Self::write_stderr`]'s one write.
    pub(super) fn write_stream(&mut self, target: Option<(String, bool)>, text: &str) -> bool {
        self.write_stream_bytes(target, text.as_bytes())
    }

    /// [`Self::write_stream`] of the BYTES a stream carries: text is written as the bytes it
    /// spells, and a payload a program computed as the bytes it wrote.
    pub(super) fn write_stream_bytes(
        &mut self,
        target: Option<(String, bool)>,
        bytes: &[u8],
    ) -> bool {
        if let Some((path, append)) = target {
            if !self.write_path_bytes(&path, bytes, append) {
                self.redirect_failed = true;
                return false;
            }
            return true;
        }
        match self.captures.len().checked_sub(1) {
            Some(innermost) => self.write_capture_bytes(innermost, bytes),
            None => {
                // What the SESSION keeps for its caller is read as lines of text — a console,
                // a log, the stream an API reports as a member of its own — so what is kept of
                // a payload is the text those bytes spell.
                self.keep_output(&String::from_utf8_lossy(bytes));
                true
            }
        }
    }

    /// [`Self::write_stream`]'s write into the capture `index` names, which is a write past
    /// that capture's bound when it does not fit in it.
    pub(super) fn write_capture(&mut self, index: usize, text: &str) -> bool {
        self.write_capture_bytes(index, text.as_bytes())
    }

    /// [`Self::write_capture`] of the BYTES the capture holds ([`Capture::held`]).
    pub(super) fn write_capture_bytes(&mut self, index: usize, bytes: &[u8]) -> bool {
        // The ALLOWANCE one run has for everything it holds for its caller
        // ([`ShellSession::holding_at_most`]) is weighed first, over the whole capture stack
        // and the two kept streams together: a caller's line chooses how many captures are
        // live, so a ceiling on one of them bounds nothing by itself.
        let room = self.stream_room();
        let Some(capture) = self.captures.get_mut(index) else {
            self.keep_output(&String::from_utf8_lossy(bytes));
            return true;
        };
        if capture.held.len().saturating_add(bytes.len()) > capture.limit
            || room.is_some_and(|left| bytes.len() > left)
        {
            capture.overflowed = true;
            return false;
        }
        capture.held.extend_from_slice(bytes);
        true
    }

    /// How many more bytes this session may hold for its caller — its captures and the two
    /// streams it keeps, together — and `None` for a caller that stated no allowance.
    ///
    /// ONE figure over every place a run's bytes are held, so no form of a caller's line
    /// multiplies a per-site ceiling: a pipeline stage, a command substitution nested inside
    /// another, and the output and error streams all spend the same allowance.
    pub(super) fn stream_room(&self) -> Option<usize> {
        let allowance = self.stream_allowance?;
        let held = self
            .captures
            .iter()
            .map(|capture| capture.held.len())
            .chain(self.output.iter().map(String::len))
            .chain(self.errors.iter().map(String::len))
            .fold(0usize, |total, bytes| total.saturating_add(bytes));
        Some(allowance.saturating_sub(held))
    }

    /// Keep `text` for the caller, one entry per LINE of it: a console and a log are read
    /// by the line, so a command that wrote several lines is kept as several.
    ///
    /// Nothing is kept for a session whose configuration asks for no output. A line past
    /// [`OutputLimits::line_bytes`] is truncated on a character boundary, and a line past
    /// [`OutputLimits::lines`] is not kept at all — and so is everything past what this
    /// session may hold at all ([`ShellSession::holding_at_most`]).
    pub(super) fn keep_output(&mut self, text: &str) {
        let Some(limits) = self.config.output else {
            return;
        };
        if text.is_empty() {
            // Nothing was written, so there is no line to keep: a command that wrote no
            // bytes at all is not one that wrote an empty line.
            return;
        }
        // What is left of the ALLOWANCE this session holds for its caller, which covers its
        // captures and both streams together ([`Self::stream_room`]). A caller that stated
        // none has room for whatever the line ceilings admit.
        let mut room = self.stream_room();
        if room == Some(0) {
            return;
        }
        // Whether the bytes this write ended with a newline, which the lines below cannot
        // say ([`Self::output_ended_line`]) — recorded only for a write at least one line of
        // which is KEPT, so a write the line ceiling drops entirely says nothing about what
        // the stream holds.
        let ends_line = text.ends_with('\n');
        let mut pieces = text.strip_suffix('\n').unwrap_or(text).split('\n');
        // A write that did NOT end with a line terminator left the stream MID-LINE: a
        // stream is bytes, and the line it holds is finished only by that terminator — so
        // the first piece of this write CONTINUES the line the write before it left open
        // rather than starting another one. That is what a program writing a value with no
        // terminator (`printf '%s' value`) and the command after it leave on ONE line, and
        // what a reader of the stream's bytes then sees.
        if !self.output_ended_line && !self.output.is_empty() {
            if let Some(piece) = pieces.next() {
                if let Some(held) = self.output.last_mut() {
                    let was = held.len();
                    held.push_str(piece);
                    within_line_bytes(held, limits.line_bytes);
                    if let Some(left) = room.as_mut() {
                        let grew = held.len().saturating_sub(was);
                        within_line_bytes(held, was.saturating_add(*left));
                        *left = left.saturating_sub(grew);
                    }
                }
                self.output_ended_line = ends_line;
            }
        }
        for piece in pieces {
            if self.output.len() >= limits.lines || room == Some(0) {
                return;
            }
            let mut line = piece.to_string();
            within_line_bytes(&mut line, limits.line_bytes);
            if let Some(left) = room.as_mut() {
                within_line_bytes(&mut line, *left);
                *left = left.saturating_sub(line.len());
            }
            self.output.push(line);
            self.output_ended_line = ends_line;
        }
    }

    /// [`Self::keep_output`] for standard ERROR, into the lines [`Self::errors`] answers
    /// with and under the same limits.
    pub(super) fn keep_error(&mut self, text: &str) {
        let Some(limits) = self.config.output else {
            return;
        };
        if text.is_empty() {
            return;
        }
        // The same allowance as [`Self::keep_output`], over everything this session holds.
        let mut room = self.stream_room();
        if room == Some(0) {
            return;
        }
        // See [`Self::errors_ended_line`]: recorded only for a write at least one line of
        // which is KEPT.
        let ends_line = text.ends_with('\n');
        let mut pieces = text.strip_suffix('\n').unwrap_or(text).split('\n');
        // The same reading of a write that left the stream mid-line as [`Self::keep_output`]
        // takes of standard output: the piece after it continues that line.
        if !self.errors_ended_line && !self.errors.is_empty() {
            if let Some(piece) = pieces.next() {
                if let Some(held) = self.errors.last_mut() {
                    let was = held.len();
                    held.push_str(piece);
                    within_line_bytes(held, limits.line_bytes);
                    if let Some(left) = room.as_mut() {
                        let grew = held.len().saturating_sub(was);
                        within_line_bytes(held, was.saturating_add(*left));
                        *left = left.saturating_sub(grew);
                    }
                }
                self.errors_ended_line = ends_line;
            }
        }
        for piece in pieces {
            if self.errors.len() >= limits.lines || room == Some(0) {
                return;
            }
            let mut line = piece.to_string();
            within_line_bytes(&mut line, limits.line_bytes);
            if let Some(left) = room.as_mut() {
                within_line_bytes(&mut line, *left);
                *left = left.saturating_sub(line.len());
            }
            self.errors.push(line);
            self.errors_ended_line = ends_line;
        }
    }
}
