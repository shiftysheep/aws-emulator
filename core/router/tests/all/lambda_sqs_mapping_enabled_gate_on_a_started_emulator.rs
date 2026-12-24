// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove `Enabled` as the delivery gate of an Amazon SQS event source mapping — a mapping
//! reporting `Enabled` receiving from its queue and invoking its function, the same mapping
//! moved to `Disabled` taking nothing off the queue, and enabled again delivering exactly the
//! withheld message — against the emulator a customer starts, over its own TLS front door.
//!
//! That gate is stated and spanned by the owning crate's own
//! `event_source_mapping_pause_and_resume_delivery`, over a router assembled in the test
//! process; and that a client's call over the started binary's own socket is answered at all
//! stays driven by [`crate::boot_serve`] and by the started suites whose rule is about that
//! configuration itself. So what this file held was one rule driven a second time through the
//! most expensive harness in this target.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! started-binary suite is the most expensive shape of suite in this directory, so it is
//! where that reach is bought most cheaply, which is exactly the trade the sibling husks of
//! this directory already made. It asserts nothing, on purpose; the next change that can
//! delete a path should remove the file.
