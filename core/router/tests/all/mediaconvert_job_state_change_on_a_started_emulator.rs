// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its in-process
//! twin pins, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held: a MediaConvert job's state changes reaching an EventBridge rule's Amazon SQS
//! target with no MediaConvert call made after the submit — each move announced once, and a job
//! its `PAUSED` queue held announcing nothing — driven against the built binary over TLS with
//! signed calls, as the fifth leg of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`].
//!
//! Who holds that rule now: [`crate::mediaconvert_job_state_change_reaches_its_queue_target`],
//! which pins it row for row — the two moves of a job that runs, read off the queue, the silence
//! of a job held by a paused queue read against a witness, and each move announced no further —
//! on a router assembled inside the test process. The clock that moves a job, the publication
//! MediaConvert makes through the emulator's own callback and EventBridge's authorized delivery
//! are the same code in both configurations; what only the started process adds — its own front
//! door, its request authentication and its TLS listener — is driven by the four legs of that
//! suite that remain, so nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule a sibling pins, through the heaviest harness in this
//! target (a suite that STARTS the binary carries the largest body of all), is where that reach is
//! bought most cheaply, so it asserts nothing, on purpose. The next change that can delete a path
//! should remove this file.
