// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the assembled-emulator driving of the CloudFormation deploy
//! loop, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the standard Elastic Beanstalk deploy loop driven through CloudFormation
//! against the emulator as `aws_emulator_router::build_router` assembles it — every service of
//! the workspace mounted on one engine, with request authentication ON and every call signed
//! with this process's published keys. A stack creating an application, an application version
//! built from a source bundle uploaded to the storage location, the identities the environment
//! runs on and a single-instance enhanced-health environment deploying that version reached the
//! TERMINAL stack status `CREATE_COMPLETE`, with `DescribeApplicationVersions` then listing
//! exactly the created version, `DescribeEnvironments` reporting that label on the one live
//! environment, and `DescribeEnvironmentHealth(AttributeNames=["All"])` settling on `Ready`
//! with a running `HealthStatus`.
//!
//! Who holds that rule now: the owning crate's own suites, which drive the SAME loop with
//! CloudFormation, Amazon S3, IAM, Amazon EC2, Amazon EC2 Auto Scaling and Elastic Load
//! Balancing mounted beside Elastic Beanstalk on one engine — the assembled emulator's own
//! arrangement — over wider tables than this file carried:
//! `tests/all/declared_estate_deploy_settles.rs` (who names each resource, how the environment
//! reads the service role, what the archive carries),
//! `tests/all/declared_estate_settles_on_a_client_poll_cadence.rs` (the cadence the client reads
//! on) and `tests/all/unread_stack_progress.rs` (a client that never reads the stack again).
//!
//! What is knowingly given up: the same loop driven with every OTHER service of the workspace
//! mounted beside the six it needs, and with each call's signature verified. The emulator is
//! still built, booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release, and
//! this suite's own driving was what pushed it to that limit. A driving the owning crate's own
//! test binary can carry is where that reach is bought most cheaply, which is the same trade the
//! hundreds of husks beside this file record. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
