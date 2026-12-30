// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the execution-role
//! rule its in-process sibling pins over a wider table, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: ONE deployment of an SQS-sourced pipe with a Lambda target against the
//! emulator a client starts (the built binary, on its own port, with request authentication on,
//! over TLS with SigV4-signed calls), with a second pipe whose execution role withholds the
//! source's `sqs:ReceiveMessage` beside it as its control.
//!
//! The RULE — a running pipe takes each record of its Amazon SQS source and invokes its Lambda
//! target with it exactly when the policies in force on its execution role admit the calls that
//! MOVE the record, while a role that withholds the source's receive leaves the record WAITING
//! on the queue, available to another consumer with nothing in flight, and the function never
//! invoked — stays asserted in process, row for row:
//! [`crate::pipes_sqs_source_lambda_target_delivery`] spans how the pipe came to exist and
//! which of the calls its stages make the role withholds, and
//! [`crate::pipes_withheld_call_is_never_made`] drives the withheld-call half over its own
//! table.
//!
//! What is knowingly given up is the CONFIGURATION, not the rule: the Lambda-target chain and
//! its withheld-receive differential are no longer driven against the started binary, where the
//! only pipe left running is the SQS-to-SQS one of the started leg of
//! [`crate::pipes_filtered_sqs_source_is_drained`]. The emulator is still built, booted and
//! served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate and every router suite, and its compiled code had reached the link reach
//! the x86-64 release links under — which the merge gate measures, and a binary that does not
//! link blocks every release. A second driving of a rule a sibling already pins over a wider
//! table is the coverage that costs that binary the most and buys the least, and a suite that
//! STARTS the binary carries the largest body of all. It is to be removed by any change that
//! can delete a path; the fixer tool set that wrote this can write a file but not remove one.
