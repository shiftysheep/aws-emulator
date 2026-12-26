Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found
Issue-Shape-Id: com.amazonaws.launchwizard#LaunchWizard
Issue-Key: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found|run#9|AssertionError|assert malformed_code == "BadRequestException", (
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: e169566162958e238ccf4b2e1c5e5974a08d8355

# ListTagsForResource refuses an unparseable resourceArn with ValidationException where AWS answers BadRequestException "Invalid input resource arn"

> _Note: this issue was identified against the code base at commit `e169566162958e238ccf4b2e1c5e5974a08d8355`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
REOPENS 20261214T205337Z-launch-wizard-listtagsforresource-error-response.md: its fix left the call refused. That resolved issue re-pointed the tagging operations' refusal arms at the operations' MODELLED errors; the not-found arm has since been corrected (the first assertion of this check now passes, so the sibling TagResource/UntagResource checks pass too), but the ARN-PARSE arm is still answered with the modelled ValidationException, so this call is still refused with an error code AWS does not use here. This is the same arm the still-open issue 20261216T020116Z-launch-wizard-tagging-operations-answer-resourcenotfoundexception-validationexception-where.md describes as its "Cause 2 of 2"; it is named here because that issue's replay keys are pinned to the not-found assertion (run#5) that now passes, so it does not carry this surviving failure's key.

Cause 1 of 1: a resourceArn whose deployment id is not UUID-shaped is refused under the wrong error class.
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json) binds ListTagsForResource (GET /tags/{resourceArn}) to errors [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400] and declares NO BadRequestException shape at all, so the model does not describe this case and the recording is the only authority. An ARN the shared tagging layer cannot parse as a resource of this service is refused at the framework level, BEFORE and DIFFERENTLY from resource lookup: HTTP 400 with error code BadRequestException and message "Invalid input resource arn". That message is wholly FIXED text — it carries no variable part, no ARN, no deployment id, no limit — so it is reproduced verbatim and nothing from the request or the store is spliced into it. The contrast the check asserts is exactly this: a parseable-but-absent deployment ARN answers the resource-lookup refusal (404 NotFoundException "Resource was not found", now correct), while an ARN that fails parsing answers 400 BadRequestException "Invalid input resource arn".
  Emulator: HTTP 400 with error code ValidationException carrying state::INVALID_RESOURCE_ARN_MESSAGE. The message text matches; the error code does not. Replay: the check fails at `assert malformed_code == "BadRequestException"` with AssertionError: expected BadRequestException for a non-UUID-shaped deployment id, got 'ValidationException'.
  Why: an SDK client dispatches on the error code / x-amzn-errortype. Against the emulator the refusal deserializes into the modelled ValidationException variant, so a `catch ValidationException` branch runs and a malformed-ARN programming error is handled as a tag-map constraint failure; against AWS the code is unmodelled, the SDK surfaces a generic unknown service error, and that branch never runs. Code written and tested against the emulator takes a different path in production, and a client that distinguishes a malformed ARN from a bad tag map loses a distinction AWS keeps (ValidationException stays correct for tag-map / tag-key constraint failures).
  Fix: the ARN-parse arm of ListTagsForResource's handler — and the identical arms in TagResource and UntagResource, which share the same helper — must raise the tagging layer's unmodelled BadRequestException at 400 with that fixed message, instead of the modelled ValidationException. One shared tagging ARN-parse refusal path, parallel to the already-corrected shared not-found path.
  Traces: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found. Code: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/list_tags_for_resource.rs:146-157 (the comment there states the modelled ValidationException is the intended channel), src/state.rs around INVALID_RESOURCE_ARN_MESSAGE / tagging_invalid_resource_arn, and the matching arms in src/ops/tag_resource.rs and src/ops/untag_resource.rs.

## Evidence
Behavioral replay, service launch-wizard, 18/19 passed; the single failure is:

[mismatch] launch-wizard.list-tags-for-resource-nonexistent-arn-not-found
  check_launch_wizard_list_tags_for_resource_nonexistent_arn_not_found.py:41
  assert malformed_code == "BadRequestException"
  AssertionError: expected BadRequestException for a non-UUID-shaped deployment id, got 'ValidationException'
  (call: lw.list_tags_for_resource(resourceArn="arn:aws:launchwizard:<region>:<account>:deployment/<non-UUID token>"))
  Assertion not yet reached in the same check: malformed_message == "Invalid input resource arn" (the emulator's message already matches, so only the code diverges).
  Earlier assertions in the same check now PASS: a UUID-shaped but nonexistent deployment ARN answers code NotFoundException with message "Resource was not found".

Expected vs actual for the malformed-ARN arm:
  expected: HTTP 400, error code BadRequestException, message "Invalid input resource arn" (entirely fixed text).
  actual:   HTTP 400, error code ValidationException, message "Invalid input resource arn".

Model evidence (smithy_query query="operation", operation="ListTagsForResource"): errors = [InternalServerException (server, 500), ResourceNotFoundException (client, 404), ValidationException (client, 400)]; http = GET /tags/{resourceArn}, success 200. BadRequestException is not a shape in this model, so the recorded code is unmodelled and only the recording establishes it.

Code evidence (current checkout): src/ops/list_tags_for_resource.rs:151-157 raises ListTagsForResourceErrorModeled::ValidationException(INVALID_RESOURCE_ARN_MESSAGE) when crate::state::deployment_id_in_arn returns None, with the comment at :146-150 asserting the modelled ValidationException is the right channel; :168-175 already raises crate::state::tagging_resource_not_found() for the absent-deployment arm, which is why that arm now matches AWS.

Health control: ListWorkloads(maxResults=1) in the same check still succeeds, so the API channel itself is fine — only the ARN-parse refusal classification diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay launch-wizard.list-tags-for-resource-nonexistent-arn-not-found.
2. By hand against the launchwizard endpoint, with ACCOUNT from sts:GetCallerIdentity:
   a. GET /tags/arn:aws:launchwizard:<region>:<account>:deployment/<freshly generated uuid4>  -> ListTagsForResource
      observed and expected agree: 404, code NotFoundException, message "Resource was not found".
   b. GET /tags/arn:aws:launchwizard:<region>:<account>:deployment/sim2real0000000nosuch (deployment id not UUID-shaped)
      observed: 400, code ValidationException, message "Invalid input resource arn"
      expected: 400, code BadRequestException, same fixed message.
   c. POST /tags/<same malformed ARN> with a valid tag map, and DELETE /tags/<same malformed ARN>?tagKeys=... -> TagResource / UntagResource share the same parse arm and the same divergence.
3. ListWorkloads(maxResults=1) continues to succeed throughout, confirming the divergence is confined to the ARN-parse refusal classification.
