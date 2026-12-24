// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its named
//! in-process siblings pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a CloudFormation-provisioned metered REST api on the built binary — the
//! stack's own calls signed, the keyed invokes of the deployed stage carrying no credential —
//! showing that a usage plan's `quota` is a budget of requests per metering period counted per
//! `(usage plan, API key)` pair, that `GetUsage` indexes the key once the stage has counted a
//! request of it, and that a request past the budget is refused with the quota's own gateway
//! response (HTTP 429, "Limit Exceeded").
//!
//! Who holds that rule now: the suites this file's own header named as spanning what the
//! metering generalises over — `crate::cloudformation_usage_plan_quota_metering` in process,
//! and the API Gateway crate's own `usage_plan_report_index` and `usage_plan_usage_report`.
//!
//! What is knowingly given up: the same sequence crossing real sockets with request-signature
//! verification on, at both addresses one deployed stage is served at. The emulator is still
//! built, booted and served on every submit by the merge gate's own boot-and-serve check, and
//! the started-binary api suites that remain beside this file still serve a published invoke
//! address over that front door.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule a sibling already pins over a wider table is where that reach is
//! bought most cheaply, and a suite that STARTS the binary carries the largest body of all —
//! exactly as the siblings of this family named in
//! `apigateway_started_stack_authorizer_gates_a_later_added_method` already did. It asserts
//! nothing, on purpose; the next change that can delete a path should remove this file.
