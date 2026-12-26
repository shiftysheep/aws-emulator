// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in this same target, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the standard Elastic Beanstalk deploy loop driven through CloudFormation on
//! the emulator a client starts — a stack whose application version is built from a source
//! bundle in object storage and whose environment deploys it reaching a terminal stack status,
//! and `DescribeEnvironmentHealth` then reporting that environment `Ready` with a health status
//! out of the running vocabulary. It was one LEG of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`], which no longer calls it.
//!
//! Who holds that rule now: [`crate::elastic_beanstalk_source_bundle_deploy_settles`], beside
//! this file, which pins the same two polls over a router assembled inside the test process and
//! over the table the rule generalises over — the platforms, the Regions, the tiers and the
//! ways the deployed version was built — and
//! [`crate::cloudformation_elastic_beanstalk_environment_readiness`], which pins that a stack
//! reports `CREATE_COMPLETE` for such an environment only once Elastic Beanstalk reports it
//! `Ready`.
//!
//! What is knowingly given up: the same loop driven once more over the built binary, where the
//! calls are signed and verified and every service is mounted in the one process. The emulator
//! is still built, booted and served on every submit by the merge gate's own boot-and-serve
//! check, and the five other legs of that suite still drive the started binary.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
