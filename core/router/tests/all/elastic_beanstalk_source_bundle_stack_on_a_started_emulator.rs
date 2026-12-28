// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its in-process
//! sibling pins over a wider table, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the standard Elastic Beanstalk deploy loop driven through CloudFormation against
//! the emulator a client starts — a stack whose application version is built from a source bundle
//! in object storage and whose enhanced-health environment deploys it reaching a terminal stack
//! status, with `DescribeEnvironmentHealth` then reporting that environment `Ready` and a health
//! status out of the running vocabulary — with two estates deployed at the same time by two
//! clients, a third client reading throughout, and later estates deployed into a store the
//! earlier ones had already filled.
//!
//! Who holds that rule now: [`crate::elastic_beanstalk_source_bundle_deploy_settles`], the
//! in-process sibling this leg took its template, its archive writer and its bundle from, which
//! pins the same rule over the wider table (platforms, Regions, tiers, bundles) — and the
//! Elastic Beanstalk crate's own binary for each part of it (the version's pre-processing, the
//! launch settling by tier, the health the running environment reports).
//!
//! What is knowingly given up: that loop driven on the BUILT binary with every service mounted in
//! one process and each call signed and verified, by two clients at once, against a store that is
//! not empty. The emulator is still built, booted and served on every submit by the merge gate's
//! own boot-and-serve check, and every other Elastic Beanstalk started-binary leg of this target
//! ([`crate::elasticbeanstalk_launch_and_delete_guard_on_a_started_emulator`],
//! [`crate::elasticbeanstalk_worker_tier_on_a_started_emulator`],
//! [`crate::elastic_beanstalk_instances_health_on_a_started_emulator`]) is already a husk for
//! this same reason.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule a sibling already pins over a wider table is where that reach is
//! bought most cheaply, which is the same trade the hundreds of husks beside this file record.
//! It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
