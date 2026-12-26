// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of the four
//! `AWS::ElasticBeanstalk::*` resource types, kept because `automod` declares one module per
//! `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring an application, an application version, a configuration
//! template and an environment reaching `CREATE_COMPLETE`, each resource read back through
//! Elastic Beanstalk's own API, the refusal of a template naming an unpublished platform, and
//! the stack's removal taking all four away.
//!
//! Who holds those rules now, each over a wider table than this smoke test carried:
//! [`crate::elastic_beanstalk_source_bundle_deploy_settles`] deploys the application, an
//! application version built from a source bundle in object storage and the environment that
//! runs it through CloudFormation and reads all three back;
//! [`crate::cloudformation_elastic_beanstalk_environment_readiness`] pins that the stack
//! reports the environment created only once Elastic Beanstalk reports it `Ready`, and that
//! what the completed stack publishes for it is what that service itself reports;
//! [`crate::cloudformation_elastic_beanstalk_configuration_template`] pins the saved
//! configuration a stack creates and the settings it carries;
//! [`crate::cloudformation_elastic_beanstalk_removal_stabilisation`] pins the removal; and the
//! Elastic Beanstalk crate's own target pins each resource's own behaviour in process.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A smoke test of resource
//! types whose rules siblings already pin over wider tables is where that reach is bought most
//! cheaply, which is why a dozen of this family's `cloudformation_provisions_*` siblings are
//! husks too. It asserts nothing, on purpose.
