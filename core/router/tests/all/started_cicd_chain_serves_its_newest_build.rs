// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its
//! in-process siblings pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: the container CI/CD chain — CodeBuild builds and pushes an image, Amazon ECR
//! resolves the tag to a manifest digest, Amazon ECS places the task behind an Application Load
//! Balancer, the published address answers that task's bytes, and a rollout onto a later build's
//! digest settles — driven against the built binary over TLS with signed calls.
//!
//! Who holds that chain now: [`crate::cicd_chain_rollout_settles_on_its_built_image`] and
//! [`crate::cicd_chain_documented_push_workflow`], which pin it step for step over a router
//! assembled inside this test process.
//!
//! What is knowingly given up: the registry's and the load balancer's published addresses DIALLED
//! over real sockets of the started process. The emulator is still built, booted and served on
//! every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a chain
//! its siblings already pin, through the heaviest harness in this target (a suite that STARTS the
//! binary carries the largest body of all), is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change that can delete a path should remove it.
