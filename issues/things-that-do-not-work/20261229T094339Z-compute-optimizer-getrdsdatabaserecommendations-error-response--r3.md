Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: c6d42d23ec1d6ec6c86ff70fa9f906e87e3542ee

# Four identifier-list readers echo the caller's ARN in the malformed-ARN refusal their four siblings answer with a constant sentence

_Filed: 2026-12-29T09:43:39Z_
_Operation: GetRDSDatabaseRecommendations | Class: error-response_

> _Note: this issue was identified against the code base at commit `c6d42d23ec1d6ec6c86ff70fa9f906e87e3542ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service has eight readers that take a list of resource ARNs. Four of them refuse an entry that is not an ARN of the kind the member documents with the surface's own CONSTANT sentence, which names neither the input member nor the value the request carried — and two of those four say in their own doc that this is the rule ("it states the member that is wrong, not the value the request carried"). The other four — GetRDSDatabaseRecommendations, GetLicenseRecommendations, GetIdleRecommendations and GetECSServiceRecommendations — build the refusal from a parameter template that interpolates the caller's value into the error body ("The value supplied for parameter resourceArns is not valid: {value} is not an Amazon Resource Name (ARN)."). That prefix is exactly the text this crate's own refusal-wording suite declares the service must never answer. So one and the same class of bad input — an entry of an ARN list that is not an ARN this reader accepts — is answered with an input-free constant at four readers and with a value-echoing template at the other four, and a client cannot know which to expect.

This is NOT the already-open projected-metrics finding (20261228T185359Z, GetRDSDatabaseRecommendationProjectedMetrics): that one covers the three single-ARN projected-metrics readers (`instanceArn`/`resourceArn`/`serviceArn`). The four handlers named here are the identifier-LIST readers (`resourceArns`/`serviceArns`), a different set of code paths, and none of them is covered by that issue.

## Evidence

The rule the crate states, and asserts absent on every row it drives — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/client_refusal_wording.rs:36-39:
```
/// The generic wording this service must never answer: a refusal built from a member name and
/// the value the request carried. Asserted absent on every row below, so a refusal that falls
/// back to a parameter template fails whatever its remaining text says.
const GENERIC_PARAMETER_PREFIX: &str = "The value supplied for parameter";
```
and tests/all/client_refusal_wording.rs:67-70:
```
    assert!(
        !message.contains(GENERIC_PARAMETER_PREFIX),
        "case {case:?}: the refusal must not be built from a parameter template, got {message:?}"
    );
```
(the identical constant and comment are at tests/all/instance_arn_refusal_wording.rs:34-37).

The four siblings that follow it:
- src/ops/get_ebs_volume_recommendations.rs:374-377 — "/// What this operation answers when a `volumeArns` entry is not an Amazon EBS volume\n/// ARN: a constant refusal naming the parameter's subject, as the real service words it\n/// — it states the member that is wrong, not the value the request carried.\nconst INVALID_VOLUME_ARN_MESSAGE: &str = \"Invalid volume ARN.\";"
- src/ops/get_lambda_function_recommendations.rs:387-391 — "/// What this operation answers when a `functionArns` entry is not a Lambda function ARN: a\n/// constant refusal naming the parameter's subject, as the real service words it — it states\n/// the member that is wrong, not the value the request carried, the same way\n/// `GetEBSVolumeRecommendations` refuses a value that is not a volume ARN.\nconst INVALID_FUNCTION_ARN_MESSAGE: &str = \"Invalid Lambda function ARN.\";"
- src/ops/get_ec2_instance_recommendations.rs:459-461 — "/// Every ARN has to be an Amazon EC2 instance ARN … so anything else is\n/// refused with [`crate::state::INVALID_INSTANCE_ARN_MESSAGE`]" (the constant "Invalid instance arn.", pinned byte for byte at tests/all/instance_arn_refusal_wording.rs:41).
- src/ops/get_auto_scaling_group_recommendations.rs:255-259 — "let Some(parsed) = parsed else {\n    return Err(invalid_parameter(\n        \"Invalid Auto Scaling group ARN.\".to_string(),\n    ));\n};"

The four that break it:
- src/ops/get_rds_database_recommendations.rs:246-252 — "for value in &resource_arns {\n    let Some(parsed) = crate::state::parse_arn(value) else {\n        return Err(invalid_parameter(format!(\n            \"The value supplied for parameter resourceArns is not valid: {value} is not \\\n             an Amazon Resource Name (ARN).\"\n        )));\n    };"
- src/ops/get_license_recommendations.rs:236-242 — the byte-identical block for the same member.
- src/ops/get_idle_recommendations.rs:370-376 — the byte-identical block for the same member.
- src/ops/get_ecs_service_recommendations.rs:288-295 — "for arn in input.service_arns.iter().flatten() {\n    let Some(reference) = crate::state::parse_ecs_service_arn(arn) else {\n        return Err(invalid(format!(\n            \"The value supplied for parameter serviceArns is not valid: {arn} is not the \\\n             Amazon Resource Name (ARN) of an Amazon ECS service, which has the form \\\n             arn:aws:ecs:region:aws_account_id:service/cluster-name/service-name.\"\n        )));\n    };"

The crate's own census of this refusal class — tests/all/requested_identifier_lists.rs:61-66: "/// The sentence this surface refuses an entry that is not an ARN of its kind with, as its\n/// operation words it (`get_ec2_instance_recommendations.rs`'s\n/// `crate::state::INVALID_INSTANCE_ARN_MESSAGE`, `get_ebs_volume_recommendations.rs`'s\n/// `INVALID_VOLUME_ARN_MESSAGE` and `get_lambda_function_recommendations.rs`'s\n/// `INVALID_FUNCTION_ARN_MESSAGE`)" — the table at :72-97 carries only those three readers, so no test pins the four value-echoing sentences; a grep of tests/ for "Invalid volume ARN|Invalid Lambda function ARN|Invalid Auto Scaling group ARN|is not an Amazon Resource Name" returns rows only for the constant-sentence side (tests/all/ebs_volume_recommendations.rs:699, tests/all/requested_identifier_lists.rs:87,95).

Reachability: the members are plain string lists with no modelled constraint (OPERATIONS.md:158 `resourceArns` (list<string>), :120 `serviceArns` (list<string>), :145 `resourceArns` (list<string>), :170 `resourceArns` (list<string>)), so the handler branch is what answers a malformed entry.

## Steps to Reproduce

1. Opt the account in: POST / with X-Amz-Target: ComputeOptimizerService.UpdateEnrollmentStatus and body {"status":"Active","includeMemberAccounts":false}.
2. POST / with X-Amz-Target: ComputeOptimizerService.GetEBSVolumeRecommendations and body {"volumeArns":["not-an-arn"]} — observe 400 InvalidParameterValueException with the constant sentence "Invalid volume ARN.", which names no member and echoes no value.
3. POST / with X-Amz-Target: ComputeOptimizerService.GetRDSDatabaseRecommendations and body {"resourceArns":["not-an-arn"]} — observe 400 with "The value supplied for parameter resourceArns is not valid: not-an-arn is not an Amazon Resource Name (ARN).", which names the member and echoes the caller's value.
4. Repeat step 3 against GetLicenseRecommendations and GetIdleRecommendations with the same body, and against GetECSServiceRecommendations with {"serviceArns":["not-an-arn"]} — all four answer the value-echoing parameter template.
5. Compare with tests/all/client_refusal_wording.rs:36-39 and :67-70, which declare that template the wording "this service must never answer" and assert its absence on every class the suite drives.
