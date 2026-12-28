// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the whole mounted service set, of a rule the
//! OWNING crate pins over a wider table, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! What it held: an Elastic Beanstalk environment whose resolved configuration names an Amazon
//! SNS topic in the `aws:elasticbeanstalk:sns:topics` namespace having every event this service
//! records about it published to THAT topic and to no other — whichever path recorded the event,
//! the lifecycle call itself or the clock completing the work it started — so a queue subscribed
//! to the attached topic received one message per event, carrying the attached `TopicArn` and
//! naming the environment, while a topic the configuration does not name received nothing. In
//! front of it sat the two lifecycle legs that have to settle for a notification to be owed at
//! all: `CreateApplicationVersion(Process=true)` leaving `PROCESSING` for `PROCESSED`,
//! `CreateEnvironment` settling at `Ready`, `DescribeConfigurationSettings` reading the attached
//! topic back, and an `UpdateEnvironment` answering `Updating` and settling back to `Ready`. Its
//! rows differed along the Region, how the subscribed queue's policy scoped the grant, and what
//! the update changed.
//!
//! Who holds those rules now:
//!
//! * the notification itself — which topic an environment's events are published to, by topic
//!   ARN, by endpoint, by endpoint and topic name, and by nothing at all — is read by the owning
//!   crate's own suite, in process and over its own wider table:
//!   `services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/\
//!   environment_event_notifications.rs`;
//! * the lifecycle legs in front of it — a version leaving `PROCESSING` for `PROCESSED`, an
//!   environment settling at `Ready`, an update answering `Updating` and settling back — are read
//!   in the same crate (`tests/all/launched_environment_settles_by_tier.rs`,
//!   `tests/all/update_environment.rs`, `tests/all/application_version_processing.rs`), and what
//!   `DescribeConfigurationSettings` reports for an attached topic is read by
//!   `tests/all/configuration_resolution.rs` and `tests/all/published_option_inventory.rs`;
//! * that a publish one service makes in process is addressed the way a client's own
//!   `sns`-scoped call is addressed, and so reaches the mounted Amazon SNS, is read by the
//!   router suites that drive a notification from another owner into a subscribed queue
//!   (`all/alarm_state_change_reaches_its_queue_on_the_assembled_router.rs`,
//!   `all/connectcases_case_event_reaches_its_rule_queue.rs`).
//!
//! What is knowingly given up: that chain driven over the production service set in one test,
//! with Amazon S3 holding the source bundle the version's pre-processing downloads.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! driving, over the assembled set, of a rule the owning crate pins over a wider table is where
//! that reach is bought most cheaply, which is the same trade the hundreds of husks beside this
//! file record. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
