// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of the ALB/OpenSearch stale-target diagnosis lifecycle driven end
//! to end over five services, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the estate a diagnosis lifecycle drives — a VPC with private subnets, an Amazon
//! OpenSearch Service domain inside it, an internal Application Load Balancer with two routed `ip`
//! target groups pre-registered with addresses nothing answers on, a twin group nothing routes to,
//! an HTTP listener with a path-pattern rule, and an alarm over the load balancer's own
//! unhealthy-host count — deployed as a stack and then held to every wait that lifecycle makes
//! TERMINATING: the stack's own settle and its outputs, the verdict the stale targets' health
//! checks reach, that verdict surviving a re-registration, the drain their deregistration waits
//! out, and the teardown releasing the domain's own network interfaces.
//!
//! Who holds those legs now, each in the crate or the suite that owns it:
//!
//! * the two WAITS, which is what the reported defect was — the run of checks a verdict takes,
//!   spaced at the cadence the caller asked for held inside the span a client's poll is held at,
//!   and the drain of a group no caller wrote `deregistration_delay.timeout_seconds` on — by
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/\
//!   a_polling_client_reaches_every_target_wait.rs`, over a WIDER table than this suite's single
//!   estate carried: every cadence from the shortest the member admits to the longest, crossed
//!   with the runs its thresholds count, and every drain from none written to the zero the
//!   attribute admits;
//! * the stack's own settle and the OUTPUTS it publishes for this very estate, read back from the
//!   services that own each resource, by [`crate::cloudformation_monitored_alb_search_estate`];
//! * the domain reported settled inside the stack's VPC and the interfaces it holds there, by
//!   [`crate::cloudformation_opensearch_vpc_endpoint_access`] and
//!   [`crate::cloudformation_cognito_authenticated_vpc_domain_estate`]; their release by the
//!   teardown by [`crate::cfn_stack_deletions_settle_with_their_resources`];
//! * a re-registration keeping the verdict its group's checks had reached, by the Elastic Load
//!   Balancing crate's own `registration_restatement_and_drain_spans.rs` and
//!   `scheduler_registration_cancels_a_drain.rs`.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A lifecycle
//! whose every leg is pinned where the services that leg needs are already linked is where that
//! reach is bought back without losing coverage. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one; the next change to touch this directory should delete it.
