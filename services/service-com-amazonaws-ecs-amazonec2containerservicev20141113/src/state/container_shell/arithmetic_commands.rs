// SPDX-License-Identifier: CC0-1.0

//! The ARITHMETIC a container's program performs as a COMMAND rather than inside a word: the
//! `let` built-in.
//!
//! # The rule this module implements
//!
//! A shell evaluates an arithmetic expression in two places. One is inside a word — `$(( … ))`,
//! which this session resolves wherever a word is expanded
//! ([`ContainerShell::expand_arithmetic`]) — and the other is as a command of its own: "`let arg
//! [arg …]` … each arg is an arithmetic expression to be evaluated … if the last arg evaluates
//! to 0, `let` returns 1; 0 is returned otherwise" (the shell a container's `command` names).
//! The command form is how a program written to CHECK a number — a bitmask it read out of its
//! own `/proc` status, a count, a size — states that check, and its STATUS is the truth of the
//! expression.
//!
//! The expression itself is read and evaluated by the ONE reading of shell arithmetic this
//! session has, over this session's own variables, so `let "x = x + 1"` sets the variable
//! `$(( x = x + 1 ))` would and an expression that reading cannot evaluate is a form this
//! container does not perform ([`ContainerOutcome::Abandoned`]), exactly as the word form's is.

use super::*;

/// The status the command answers for an expression that came to ZERO: "if the last arg
/// evaluates to 0, `let` returns 1; 0 is returned otherwise".
const ARITHMETIC_FALSE: i32 = 1;

impl ContainerShell {
    /// Perform `let ARG...`: evaluate each argument as an arithmetic expression, in the order
    /// they were given, and answer the status the LAST one's value states.
    ///
    /// The text is evaluated by the same reading the word form is
    /// ([`Self::expand_arithmetic`]), so one expression means one thing in a program wherever it
    /// is written. An invocation naming no expression at all is one the shell answers an error
    /// for, and one whose expression this session cannot evaluate is a command the container did
    /// not perform, rather than a status invented for it.
    pub(super) async fn run_let(&mut self, arguments: &[String]) -> i32 {
        if arguments.is_empty() {
            return self.declined();
        }
        let mut status = ARITHMETIC_FALSE;
        for argument in arguments {
            let Some(value) = self.expand_arithmetic(argument, MAX_WORD_DEPTH).await else {
                return self.declined();
            };
            status = arithmetic_status(&value);
        }
        status
    }
}

/// The status one evaluated expression states: success for a value that is not zero, and
/// [`ARITHMETIC_FALSE`] for one that is.
fn arithmetic_status(value: &str) -> i32 {
    if value.trim().parse::<i64>().is_ok_and(|value| value != 0) {
        EXIT_SUCCESS
    } else {
        ARITHMETIC_FALSE
    }
}
