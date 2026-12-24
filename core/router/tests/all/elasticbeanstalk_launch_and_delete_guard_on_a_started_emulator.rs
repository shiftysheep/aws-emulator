// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the Elastic Beanstalk launch-and-delete lifecycle on the built binary — the
//! launch reading `Ready` one status-transition span later, `DeleteApplication` without
//! `TerminateEnvByForce` refused while the environment is live, and the same call with the flag
//! served.
//!
//! Who holds that rule now:
//! `services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/
//! application_lifecycle_guard.rs`, which builds the same caller network and IAM records on one
//! shared engine and drives the whole sequence with a row per spelling of the force flag, beside
//! that crate's `state_guard_refusals.rs` and `lifecycle.rs`, which pin the refusal's own status,
//! code and wording.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! the owning crate already pins over a wider table is where that reach is bought most cheaply.
//! It asserts nothing, on purpose.
