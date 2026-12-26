// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, through CloudFormation, of the
//! configuration-option catalogue rule its siblings pin, kept because `automod` declares one
//! module per `.rs` file under `tests/all/`.
//!
//! What it held: an `AWS::ElasticBeanstalk::Environment` whose template declares the
//! `OptionSettings` a real deployment carries — the virtual private cloud's network options,
//! the instances' own, the environment's, the health reporting's and an environment property
//! whose name the caller chooses — reaching `CREATE_COMPLETE` rather than `ROLLBACK_COMPLETE`,
//! because Elastic Beanstalk resolves every one of those `(Namespace, OptionName)` pairs
//! against the catalogue the platform version publishes.
//!
//! Who holds that rule now: the Elastic Beanstalk crate's own target, which pins the published
//! catalogue (`tests/all/configuration_options.rs`,
//! `configuration_option_specification_resolution.rs`) and the settings a launch declaring them
//! reads back (`tests/all/created_environment_settings_read_back.rs`), over tables wider than
//! the four declarations this suite carried; and, for the CloudFormation leg,
//! [`crate::elastic_beanstalk_source_bundle_deploy_settles`], whose stack template declares
//! option settings of its own in every row, beside
//! [`crate::cloudformation_elastic_beanstalk_environment_readiness`].
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
