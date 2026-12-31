// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary LEG whose rule its named in-process sibling
//! pins, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: an Auto Scaling group's own Amazon SNS notification configurations reaching the
//! queue subscribed to the topic they name — the configuration itself as
//! `autoscaling:TEST_NOTIFICATION` the moment it is stored, and every instance the group
//! launches or terminates as `autoscaling:EC2_INSTANCE_LAUNCH` /
//! `autoscaling:EC2_INSTANCE_TERMINATE`, onto that topic and onto no other — driven against the
//! emulator a client starts, as the third leg of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`].
//!
//! Who holds that rule now: [`crate::asg_notification_configurations_reach_only_their_topics`],
//! which pins it over a router assembled inside the test process, as this file's own header
//! already named. The EVENT-BUS half this leg used to run after its own rows —
//! [`crate::asg_lifecycle_events_on_a_started_emulator`] — is unchanged and is now called by the
//! pipeline suite directly, so the started-binary axis of a group's lifecycle steps is driven
//! exactly as it was.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule a sibling pins, through the heaviest harness in
//! this target (a suite that STARTS the binary carries the largest body of all), is where that
//! reach is bought most cheaply, so it asserts nothing, on purpose. The next change that can
//! delete a path should remove this file.
