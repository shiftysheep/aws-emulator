// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, through a CloudFormation stack update, of a
//! rule the owning crate pins over a wider table.
//!
//! What it held: a stack that declares an `AWS::Route53::HealthCheck` beside the API Gateway
//! endpoint it monitors, repointed at another path of that endpoint by a stack update, with
//! every `HealthCheckObservations[].StatusReport.Status` then describing a probe of the path
//! the check's CURRENT configuration names.
//!
//! Where each half of that is still read:
//!
//! * that `HealthCheckConfig$ResourcePath` is a PROBE TARGET re-requested every
//!   `RequestInterval` — so a write that changes it moves what every checker reports, across
//!   `GetHealthCheckStatus`, `GetHealthCheckLastFailureReason` and the `AWS/Route53` series —
//!   is pinned over a wider table of paths, statuses and endpoints by the owning crate's own
//!   `service-…-route53-…/tests/all/health_check_repointed_endpoint`, with the probe plane's
//!   own tables (`state::endpoint_probe`) behind it;
//! * that CloudFormation really provisions an `AWS::Route53::HealthCheck` against the live
//!   service — the create, the id it publishes, the update a changed declaration applies and
//!   the delete — is pinned by the CloudFormation crate's own
//!   `cloudformation_provisions_route53_health_checks` suite, which links that service and
//!   Route 53 without this binary paying for either;
//! * that a checker's probe REACHES an endpoint this emulator serves and reports the answer it
//!   was served is pinned end to end by
//!   [`crate::route53_health_check_iam_function_url`] and
//!   [`crate::route53_checker_address_gated_endpoint`].
//!
//! What this file held beside them was those rules driven together over one more deployment
//! path.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
