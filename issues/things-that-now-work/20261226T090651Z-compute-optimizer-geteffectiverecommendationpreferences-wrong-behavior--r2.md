Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 631466990f7595ba487bf9a4dcf0b7a2427be07a

# The cross-account refusal is justified by a premise this crate contradicts: "records no organization"

_Filed: 2026-12-26T09:06:51Z_
_Operation: GetEffectiveRecommendationPreferences | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `631466990f7595ba487bf9a4dcf0b7a2427be07a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetEffectiveRecommendationPreferences is the only surface of this crate that justifies its cross-account refusal by claiming the service records no organization. Both its module header and the inline comment above the refusal state that "this emulator answers for one standalone account and records no organization", and derive from that premise that "a resource of any other account is one this service cannot answer about".

That premise is false of this crate. `crate::state` reads the organization AWS Organizations records for the caller and answers for its member accounts: `requested_account_id` admits "the caller's own and the member accounts of the organization AWS Organizations records for it", `UpdateEnrollmentStatus` writes an enrollment for "every member account the organization holds", `GetEnrollmentStatusesForOrganization` reports one row per member account of that recorded organization, and five sibling readers word the very same refusal with the opposite premise ("The accounts this service answers for are the one the emulator presents (`::engine::emulator_account_id`) and the member accounts of the organization it records").

The crate already carries the CORRECT justification for this exact comparison, twice: the EC2 and RDS projected-metrics readers compare the ARN's account field against `::engine::emulator_account_id()` and explain it as "this operation takes no `accountIds`, so the account the request is about is the caller's own" — a reason that holds whether or not an organization is recorded. GetEffectiveRecommendationPreferences instead rests the same rule on a statement about the state model that the state model denies, so a reader of this handler is told the service holds no organization record while four other operations of the same crate are built on one.

## Evidence

Handler (the premise, stated twice), services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_effective_recommendation_preferences.rs:
- :12-14 — "//! A `resourceArn` whose / //! account field names another account is refused, not resolved: this emulator answers for / //! one standalone account and records no organization."
- :238-242 — "// The ARN's ACCOUNT field names the account whose resource this request asks about. / // This emulator presents one standalone account (`::engine::emulator_account_id`) / // and records no organization, so a resource of any other account is one this / // service cannot answer about: refused with the cross-account message the whole / // crate shares" — followed by :249-252 `if crate::state::arn_names_other_account(resource.account_id, ::engine::emulator_account_id())`.

The same crate, contradicting it:
- src/state.rs:1286-1292 (`requested_account_id`, "Shared by every reader that takes `accountIds`") — "So the accounts a request may name are the caller's own and the member accounts of the organization AWS Organizations records for it ([`OrganizationMembership::answers_for_account`]); a well-formed id naming any account outside that set asks about an account this service cannot report on and is refused with [`CROSS_ACCOUNT_MESSAGE`]".
- src/ops/get_license_recommendations.rs:447-452 — "The accounts this service answers for are the one the emulator presents (`::engine::emulator_account_id`) and the member accounts of the organization it records". The identical sentence is in src/ops/get_ecs_service_recommendations.rs:529-533, src/ops/get_ebs_volume_recommendations.rs:400-406, src/ops/get_rds_database_recommendations.rs:500-509 and src/ops/get_auto_scaling_group_recommendations.rs:500-508.
- src/ops/update_enrollment_status.rs:255-269 — "a call that includes them writes this status to every member account the organization holds", `guard.organization_members.enroll_all(membership.member_account_ids(), &written_status, now)`.
- src/state.rs:4676-4691 (`organization_enrollment_statuses`) — "One row per account the organization HOLDS (`membership`, AWS Organizations' own record)".

The correct justification the crate already words for the identical comparison:
- src/ops/get_ec2_recommendation_projected_metrics.rs:236-240 — "Whether the ARN names ANOTHER account is the crate's one rule for the condition ([`crate::state::arn_names_other_account`]): this operation takes no `accountIds`, so the account the request is about is the caller's own".
- src/ops/get_rds_database_recommendation_projected_metrics.rs:231-235 — the same sentence.

Test coverage: tests/all/cross_account_resource_arns.rs and tests/all/cross_account_requests.rs pin the refusal itself; tests/all/organization_enrollment_statuses.rs, tests/all/include_member_accounts.rs and tests/all/harness.rs:1281-1300 (`record_organization`, "which is exactly what makes the account this emulator presents an organization's management account") pin that the crate does record an organization. Re-wording the premise changes no response and leaves every one of those green.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_effective_recommendation_preferences.rs:12-14 and :238-248: the cross-account refusal is justified by "this emulator ... records no organization".
2. Read src/state.rs:1286-1292 beside it: the crate's one rule for which accounts a request may name says the service answers for "the member accounts of the organization AWS Organizations records for it".
3. Read src/ops/get_license_recommendations.rs:447-452 (and the same sentence in the ECS, EBS, RDS and Auto Scaling group readers): the identical refusal is documented with the opposite premise.
4. Read src/ops/update_enrollment_status.rs:265-269 and src/state.rs:4676-4691: the crate writes and reports the enrollment of the member accounts of the organization it reads, so an organization is recorded.
5. Compare with src/ops/get_ec2_recommendation_projected_metrics.rs:236-240, which performs the SAME `arn_names_other_account(..., ::engine::emulator_account_id())` comparison and justifies it by the operation taking no `accountIds` — the reason that actually holds.
