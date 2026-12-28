Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-store-image-tasks-page-size-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-store-image-tasks-page-size-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeStoreImageTasks|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeStoreImageTasks|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 42445dcb962d888ed19f442501cf9a7db95b39d0

# DescribeStoreImageTasks refuses ImageIds+MaxResults with the wrong error code and message

> _Note: this issue was identified against the code base at commit `42445dcb962d888ed19f442501cf9a7db95b39d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStoreImageTasks

## Description
Cause 1 of 1: a DescribeStoreImageTasks request that names both ImageIds and MaxResults is refused with the wrong error code and the wrong message. Fixture ec2-store-image-tasks-page-size-bounds, step task#5.

AWS: the pairing is forbidden — Smithy: DescribeStoreImageTasksRequest$MaxResults documentation, "You cannot specify this parameter and the ImageIds parameter in the same call" (the EC2 model declares no error shapes, so the code is recorded behavior only). The recorded response is HTTP 400 with Code 'InvalidRequest' and Message 'Invalid parameter combination: You can't include both "max-results" and "image-id" in the same call. Remove either "max-results" or "image-id", and try again.' In that message the fixed text is the whole sentence pair — 'Invalid parameter combination: You can't include both "<a>" and "<b>" in the same call. Remove either "<a>" or "<b>", and try again.' — and the only variable parts are the two parameter names, which AWS words with the WIRE query names of the members the request carried ('max-results' and 'image-id' for this operation), the page-size parameter named first and the id selection second. No request id, timestamp or generated value appears in it.

Emulator: the refusal is HTTP 400 (status matches) but carries Code 'InvalidParameterCombination' and Message 'The parameter ImageIds cannot be used with the parameter MaxResults' — a different error code, a different sentence, and the Smithy member names (ImageIds / MaxResults) in the opposite order instead of the wire query parameter names.

Why: a client that branches on the EC2 error code sees 'InvalidParameterCombination' where AWS sends 'InvalidRequest', so code-based retry/branch logic for this refusal never fires, and any client (or test) that surfaces or matches the message text gets wording AWS never produces, including parameter spellings ('ImageIds', 'MaxResults') that do not name the wire parameters the caller actually sent ('image-id', 'max-results').

Fix: the operation's validation — the ImageIds/MaxResults mutual-exclusion check in the DescribeStoreImageTasks handler, which routes through the crate-shared parameters_cannot_be_combined helper. That helper's code/wording is not what AWS returns for this pairing, so this refusal needs the 'InvalidRequest' code and the 'Invalid parameter combination: ...' template built from the request's wire parameter names (page size first, id selection second); if the shared helper is kept for other operations, this call site must not use it.

Traces: ec2-store-image-tasks-page-size-bounds#task#5 (the only affected step in the cluster). No existing open issue claims this replay key (the replay reports owned_by empty and no stub path); the nearest open EC2 issues (20261223T025706Z-ec2-8-net-new-causes-createnetworkinterfacepermission-grants-to.md, 20261225T105916Z-ec2-s3-an-ami-restored-from-its-stored.md) concern CreateStoreImageTask/CreateRestoreImageTask behavior, not this refusal.

## Evidence
Replay divergence (verdict mismatch, divergence_key service=ec2|DescribeStoreImageTasks|status=400->400|keys=$.Response.Errors.Error.Code,$.Response.Errors.Error.Message):
- status: expected 400, got 400 (matches)
- $.Response.Errors.Error.Code: expected 'InvalidRequest', got 'InvalidParameterCombination'
- $.Response.Errors.Error.Message: expected 'Invalid parameter combination: You can't include both "max-results" and "image-id" in the same call. Remove either "max-results" or "image-id", and try again.', got 'The parameter ImageIds cannot be used with the parameter MaxResults'

Emulator source: services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_store_image_tasks.rs lines 193-202 returns crate::state::parameters_cannot_be_combined("ImageIds", "MaxResults").
Model: smithy_query(query="doc", shape="DescribeStoreImageTasksRequest", member="MaxResults") -> "You cannot specify this parameter and the ImageIds parameter in the same call."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture ec2-store-image-tasks-page-size-bounds, step task#5.
2. Equivalently, call EC2 DescribeStoreImageTasks with both ImageIds (one well-formed ami-... id) and MaxResults (any value inside the modeled 1..200 range) in the same request.
3. Observe the 400 response body: Code is 'InvalidParameterCombination' and Message is 'The parameter ImageIds cannot be used with the parameter MaxResults', where AWS returns Code 'InvalidRequest' and Message 'Invalid parameter combination: You can't include both "max-results" and "image-id" in the same call. Remove either "max-results" or "image-id", and try again.'
