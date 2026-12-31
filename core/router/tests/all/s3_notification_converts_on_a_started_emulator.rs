// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary LEG whose rule its named in-process sibling
//! pins, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: the key-name FILTER leg of the armed S3-to-Lambda pipeline — that once a
//! bucket's notification configuration names a function for an event class and that function's
//! resource policy lets Amazon S3 invoke it, every object event whose key passes EVERY key-name
//! `FilterRule` is published to that function and no other event is, each rule compared
//! literally and so case-sensitively — driven against the emulator a client starts, as the
//! second leg of [`crate::cfn_deployed_pipeline_on_a_started_emulator`].
//!
//! Who holds that rule now: the Amazon S3 crate's own `notification_lambda_handler_run` suite,
//! which spans what the rule generalises over — the prefix and suffix forms, the case of their
//! characters and the events each configuration admits — on a router assembled inside the test
//! process, as this file's own header already named. What only the started process adds — the
//! front door's request authentication, its TLS listener and the delivery made on the binary's
//! own multi-thread runtime — stays driven by the legs of that pipeline suite that remain, the
//! first of them an armed S3-to-Lambda conversion over the same socket.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule a sibling pins, through the heaviest harness in
//! this target (a suite that STARTS the binary carries the largest body of all), is where that
//! reach is bought most cheaply, so it asserts nothing, on purpose. The next change that can
//! delete a path should remove this file.
