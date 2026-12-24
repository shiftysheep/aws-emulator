// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its named
//! in-process sibling already pins, kept because `automod` declares one module per `.rs` file
//! under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held — every call CodeCommit ACCEPTS that changes an approval rule template (minting
//! it, changing it, and each change to which repositories hold it) publishing exactly one envelope
//! onto the account's DEFAULT EventBridge bus as `source` `aws.codecommit` / `detail-type`
//! `CodeCommit Approval Rule Template Change`, carrying the change in `detail.event`, the template
//! as a later read reports it, the identity whose call made the change and the repositories the
//! change reached, while a refused call publishes nothing — is read row for row by
//! [`crate::codecommit_approval_rule_template_change_reaches_a_rule_queue`], over the same wiring
//! (a rule whose pattern lists two `source` values and narrows the delivery with a content-based
//! `prefix` filter, and a queue whose grant to `events.amazonaws.com` is conditioned on the
//! invoking rule's ARN) and over the same legs, including the refused one whose silence is read
//! off the consumer's own probe. This file imported that suite's own date and document helpers
//! rather than writing a second copy of them, so nothing it asserted is unasserted now.
//!
//! What only the started process adds is the front door's own request authentication, its TLS
//! listener and its multi-thread runtime, which the started-binary suites that remain in this
//! directory still drive, and which the merge gate's own boot-and-serve check exercises on every
//! submit.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule a sibling already pins, through the heaviest harness
//! in this target (a suite that STARTS the binary carries the largest body of all), is where that
//! reach is bought most cheaply, so it asserts nothing, on purpose. The next change that can
//! delete a path should remove this file.
