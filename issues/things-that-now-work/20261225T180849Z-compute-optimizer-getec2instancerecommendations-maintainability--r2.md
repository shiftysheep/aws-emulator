Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: f8ab0f3544187340c4c274cbc64a19c34c8ba42f

# The requested-identifier-list rule is implemented three times, and the EC2 copy open-codes the crate's `named_identifiers` helper

_Filed: 2026-12-25T18:08:49Z_
_Operation: GetEC2InstanceRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f8ab0f3544187340c4c274cbc64a19c34c8ba42f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three readers of this crate resolve their request's ARN list into the selection the walk is taken over with the SAME four-step rule: (1) an absent/empty list names nothing, (2) a list longer than `MAX_REQUESTED_IDENTIFIERS` is refused with `too_many_identifiers`, (3) each entry is parsed with the surface's ARN parser and refused with the surface's ARN sentence, and one naming another account with `foreign_account`/`CROSS_ACCOUNT_MESSAGE`, (4) surviving entries of THIS region whose ARN names an account are collected into a `BTreeSet`. The rule is written out once per reader in `requested_instance_ids`, `requested_volume_ids` and `requested_functions`, so the three copies can drift — and one already has: step (1) is the crate's own `crate::state::named_identifiers`, whose doc calls it "the one every reader of this service applies to the identifier list it takes". The EBS and Lambda copies call that helper; the EC2 copy open-codes `instance_arns.is_empty()` instead and takes `&[String]` rather than `Option<&[String]>`, so the handler has to pre-flatten the member (`input.instance_arns.clone().unwrap_or_default()`) before calling it. The three answer identically today, so this is purely a maintainability defect: the shared steps belong in one place (or the EC2 copy should at least read its member through the helper the siblings' own docs name as the crate's single rule), leaving every response byte and every existing test unchanged.

## Evidence

The crate states step (1) once, as the rule EVERY reader applies — `services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:260-270`:

    /// The identifiers an identifier list a request carries actually NAMES, or `None` when it
    /// names none and so asks about the account's whole inventory.
    ///
    /// A member the request leaves out and one it sends EMPTY both name no resource, so both are
    /// the same request: a list narrows a reader's answer only once it holds an identifier. The
    /// same rule [`requested_account_id`] resolves an empty `accountIds` by, and the one every
    /// reader of this service applies to the identifier list it takes — so none of them can read
    /// an empty list as "no resource matches" while another reads it as "every resource".
    pub fn named_identifiers(identifiers: Option<&[String]>) -> Option<&[String]> {
        identifiers.filter(|named| !named.is_empty())
    }

Copy A — `src/ops/get_ebs_volume_recommendations.rs:433-436` (doc) and `:445-479` (body) calls it:

    /// A request names none both by leaving `volumeArns` out and by sending it EMPTY, the crate's
    /// one rule for an identifier list ([`crate::state::named_identifiers`]) …
    fn requested_volume_ids(
        volume_arns: Option<&[String]>, account_id: &str, region: &str,
    ) -> Result<Option<::std::collections::BTreeSet<String>>, GetEBSVolumeRecommendationsError> {
        let Some(volume_arns) = crate::state::named_identifiers(volume_arns) else {
            return Ok(None);
        };
        if let Some(reason) = crate::state::too_many_identifiers("volumeArns", volume_arns.len()) { … }
        let mut volume_ids = ::std::collections::BTreeSet::new();
        for arn in volume_arns {
            let Some(volume) = crate::state::parse_volume_arn(arn) else { … };
            if crate::state::arn_names_other_account(volume.account_id, account_id) { return Err(foreign_account()); }
            if volume.region == region && !crate::state::arn_names_no_account(volume.account_id) {
                volume_ids.insert(volume.volume_id.to_string());
            }
        }
        Ok(Some(volume_ids))
    }

Copy B — `src/ops/get_lambda_function_recommendations.rs:437-440` (doc) and `:453-498` (body): same shape, same helper (`let Some(function_arns) = crate::state::named_identifiers(function_arns) else { return Ok(None); };` at `:458`).

Copy C — `src/ops/get_ec2_instance_recommendations.rs:477-516` does NOT use the helper; it open-codes the same branch at `:482-484`:

    fn requested_instance_ids(
        instance_arns: &[String],
        account_id: &str,
        region: &str,
    ) -> Result<Option<::std::collections::BTreeSet<String>>, GetEC2InstanceRecommendationsError> {
        if instance_arns.is_empty() {
            return Ok(None);
        }

and the rest of the body (`:490-515`) repeats steps (2)-(4) verbatim up to the parser and the sentence:

        if let Some(reason) = crate::state::too_many_identifiers("instanceArns", instance_arns.len()) { … }
        let mut instance_ids = ::std::collections::BTreeSet::new();
        for arn in instance_arns {
            let Some(instance) = crate::state::parse_instance_arn(arn) else { … };
            if crate::state::arn_names_other_account(instance.account_id, account_id) { return Err(foreign_account()); }
            if instance.region == region && !crate::state::arn_names_no_account(instance.account_id) {
                instance_ids.insert(instance.instance_id.to_string());
            }
        }
        Ok(Some(instance_ids))

which forces the caller to pre-flatten the member at `src/ops/get_ec2_instance_recommendations.rs:215-216`:

        let requested_arns: Vec<String> = input.instance_arns.clone().unwrap_or_default();
        let requested_instances = requested_instance_ids(&requested_arns, &account_id, &region)?;

Test coverage that must stay unchanged by the consolidation: `tests/all/ec2_instance_recommendations.rs`, `tests/all/ebs_volume_recommendations.rs`, `tests/all/lambda_function_recommendations.rs`, `tests/all/instance_arn_refusal_wording.rs`, `tests/all/cross_account_resource_arns.rs` and `tests/all/shared_paging_rules.rs` (the last pins that a selecting member a request leaves out and the empty value it can send instead name the same set and mint interchangeable tokens, i.e. exactly the branch the EC2 copy open-codes).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs` at lines 260-270 and read the doc of `named_identifiers`: it declares itself "the one every reader of this service applies to the identifier list it takes".
2. Open `src/ops/get_ebs_volume_recommendations.rs:445-479` and `src/ops/get_lambda_function_recommendations.rs:453-498`: both resolve their ARN list with `crate::state::named_identifiers(...)` followed by `too_many_identifiers`, a per-entry parse, the `arn_names_other_account` refusal and the region/`arn_names_no_account` filter into a `BTreeSet`.
3. Open `src/ops/get_ec2_instance_recommendations.rs:477-516` and compare: the same four steps appear again, but step one is open-coded as `if instance_arns.is_empty() { return Ok(None); }` and the signature takes `&[String]`, so the helper the two sibling docs name as the crate's one rule is bypassed.
4. Observe the knock-on at `src/ops/get_ec2_instance_recommendations.rs:215-216`, where the handler must flatten `input.instance_arns` with `.clone().unwrap_or_default()` before calling it, unlike the EBS and Lambda handlers which pass `input.<member>.as_deref()` straight through.
5. Confirm no behavioural difference: `named_identifiers` is `identifiers.filter(|named| !named.is_empty())`, so an absent and an empty list both resolve to `None` in all three copies — consolidating the rule leaves every response and every test in `tests/all/ec2_instance_recommendations.rs`, `tests/all/ebs_volume_recommendations.rs`, `tests/all/lambda_function_recommendations.rs` and `tests/all/shared_paging_rules.rs` unchanged.
