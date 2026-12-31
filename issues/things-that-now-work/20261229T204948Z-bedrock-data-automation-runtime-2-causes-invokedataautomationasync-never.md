Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-data-automation-runtime.invoke-async-creation-tags-beyond-fifty-rejected bedrock-data-automation-runtime.invoke-async-unknown-project-arn-refused-as-access-denied
Issue-Shape-Id: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Key: bedrock-data-automation-runtime.invoke-async-creation-tags-beyond-fifty-rejected|_refusal#18|AssertionError|raise AssertionError(f"the call succeeded where a refusal was expected: {accepted!r}")
Issue-Key: bedrock-data-automation-runtime.invoke-async-unknown-project-arn-refused-as-access-denied|run#23|AssertionError|assert refused == ("AccessDeniedException", _UNKNOWN_PROJECT_MESSAGE, 400), (
Issue-Finder-Service: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Commit: c4ec7fcaa46f129d363f8b7edf38c6f587d078f2

# bedrock-data-automation-runtime: 2 causes — InvokeDataAutomationAsync never enforces AWS's 50-user-tag limit, and an unknown project ARN is refused as ValidationException instead of AccessDeniedException

> _Note: this issue was identified against the code base at commit `c4ec7fcaa46f129d363f8b7edf38c6f587d078f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeDataAutomationAsync

## Description
Two net-new root causes in the InvokeDataAutomationAsync submission path. Both are refusal-class/refusal-wording defects: the operation admits a submission AWS refuses, and it refuses another submission with the wrong error class and the wrong sentence.

Cause 1 of 2: the 50-user-tag ceiling on a creation `tags` list is not enforced, so a 51-tag submission is accepted and a job is minted.
  AWS: two independent limits apply to `InvokeDataAutomationAsync.tags`. The first is the modelled list bound — Smithy: `TagList` `@length(min: 0, max: 200)` on member `InvokeDataAutomationAsync.tags`; a list longer than that is refused 400 `ValidationException` with the boundary-walk envelope `1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200` (fixed text, with the member path `tags` and the limit `200` taken from the model). The emulator already gets this one right — the 201-tag submission in the check was refused correctly. The second limit is the AWS tagging-service ceiling on the RESULTANT user-tag set, which the Smithy model does not state (recorded behavior only): a submission whose resulting tag set would hold more than 50 user tags is refused 400 `ValidationException` with `Error processing tags: The resultant tag set must not have more than 50 user tags.` — that whole sentence is fixed text, carrying no value from the request or from state; only the HTTP status (400) and the code (`ValidationException`) are the branch points a client reads.
  Emulator: a submission carrying 51 creation tags is ACCEPTED. It answers HTTP 200 with a minted `invocationArn` (`arn:aws:bedrock:<region>:<account>:data-automation-invocation/<uuid>`), persists the invocation and lets the job run. The handler's pre-mint gate chain checks cross-account profile, extraction target, timestamp segment, malformed tag keys and unresolved references, but nothing counts the tags: the only tag-count constant in this crate is `MAX_TAGS = 200`, documented as "the modelled `TagList` bound", and even that is left to the boundary walk. There is no notion of a user-tag ceiling anywhere on the path.
  Why: a client that relies on AWS refusing an over-tagged submission gets a job it never meant to start. Worse, the limit is silently absent rather than partially applied, so the resource is created with a tag set AWS would never let exist — any later read-back, cost-allocation or tag-based authorization built on "at most 50 user tags" is working from state real AWS cannot produce. A retry-on-ValidationException client sees a success and moves on; a client that treats the 51st tag as a programming error never learns of it.
  Fix: the operation's validation, in the pre-mint gate chain of `InvokeDataAutomationAsync::handle` — a user-tag-count gate alongside the existing `malformed_tag_refusal` call, single-homed in `crate::state` next to the other tag rules so `TagResource` (which can push a resource's resultant set past 50 the same way) shares it rather than growing a second copy. It must run BEFORE anything is minted or persisted, like its neighbours, so a refused submission leaves no invocation behind.
  Traces: bedrock-data-automation-runtime.invoke-async-creation-tags-beyond-fifty-rejected.

Cause 2 of 2: a well-formed but unknown `dataAutomationProjectArn` is refused with the wrong error class, the wrong HTTP status source and the wrong message.
  AWS: a submission naming a syntactically valid project ARN in the caller's own account and Region for which no project exists is refused with code `AccessDeniedException` at HTTP 400 and the message `Data automation project does not exist, please verify the ARN and try again.` That sentence is entirely fixed text — it echoes neither the submitted ARN nor any value from state. AWS deliberately answers the ACCESS-DENIED class here rather than a not-found/validation class, so a caller cannot use the refusal to probe which project ids exist in an account. Note the status: the Smithy model gives `AccessDeniedException` `httpError: 403`, but the recorded refusal for this path is 400, so the emulator has to override the status on this refusal rather than take the modelled default.
  Emulator: the same submission answers `ValidationException` with the message `Data Automation Project ARN not found.` at HTTP 400. The class and the sentence both come from `crate::state::unresolved_reference_refusal` and the constant `PROJECT_NOT_FOUND_MESSAGE` ("Data Automation Project ARN not found."), which `InvokeDataAutomationAsync::handle` lifts into `ValidationException` on the explicit reasoning that "the model gives this operation no `ResourceNotFoundException`" — correct that it is not a not-found, but it picks the wrong one of the two classes the model does offer. The wording is also this crate's own invention, documented as "worded as this service words the sibling refusal for the one resource it owns itself", not as AWS's sentence.
  Why: a client branches on the error code. One written against AWS catches `AccessDeniedException` on this path — to surface "you are not permitted to use that project, or it does not exist" and to stop retrying — and will not catch `ValidationException`, so the refusal escapes as an unhandled error or is retried as a malformed-input bug in the caller's own request building. The message divergence compounds it: operators and log-matching rules keyed on AWS's sentence see nothing. The class choice is also a security-relevant contract — AWS collapses "absent" and "not yours" into one access-denied answer, and splitting the absent case back out into a validation error re-exposes exactly the project-existence oracle AWS closed.
  Fix: the operation's handler and the shared refusal it calls — `crate::state::unresolved_reference_refusal` / `PROJECT_NOT_FOUND_MESSAGE` and the branch in `InvokeDataAutomationAsync::handle` that wraps it, which must build the modelled `AccessDeniedException` with AWS's sentence and an explicit 400 status override instead of `ValidationException`. The synchronous `InvokeDataAutomation` is documented as calling the same helper, so the correction belongs in the shared helper rather than in one handler. The blueprint sibling (`BLUEPRINT_NOT_FOUND_MESSAGE`) is NOT covered by this cause: no failing check exercises it, and it is left as-is here.
  Traces: bedrock-data-automation-runtime.invoke-async-unknown-project-arn-refused-as-access-denied.

## Evidence
Cause 1 — check bedrock-data-automation-runtime.invoke-async-creation-tags-beyond-fifty-rejected
  The check submits the same InvokeDataAutomationAsync request three times, with 201, 51 and 50 creation tags of the form {key: "batch-NNN", value: "item-NNN"}.
  201 tags: PASSED — refused ('ValidationException', "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200").
  51 tags, expected: ('ValidationException', 'Error processing tags: The resultant tag set must not have more than 50 user tags.'), HTTP 400.
  51 tags, actual: HTTP 200 and an accepted job —
    AssertionError: the call succeeded where a refusal was expected: {'invocationArn': 'arn:aws:bedrock:us-west-2:000000000000:data-automation-invocation/e0c2b271-...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  (the arn/uuid/account/region/date in that payload are per-run values, not part of the requirement; the requirement is that this submission is refused at all, with that code and that sentence.)

Cause 2 — check bedrock-data-automation-runtime.invoke-async-unknown-project-arn-refused-as-access-denied
  The check creates a real ASYNC project, waits for it to reach COMPLETED, then submits an InvokeDataAutomationAsync naming a project ARN in the SAME account and Region whose resource id was never issued to any project.
  Expected: ('AccessDeniedException', 'Data automation project does not exist, please verify the ARN and try again.', 400)
  Actual:   ('ValidationException', 'Data Automation Project ARN not found.', 400)
    AssertionError: an unknown project ARN answered ('ValidationException', 'Data Automation Project ARN not found.', 400)
  Divergence is in the error CODE (ValidationException vs AccessDeniedException) and the MESSAGE (emulator-authored "Data Automation Project ARN not found." vs AWS's fixed sentence "Data automation project does not exist, please verify the ARN and try again."). Both messages are fully fixed text in their respective services — neither carries a request or state value — so the whole sentence is the requirement. The HTTP status 400 already matches, but only coincidentally: the modelled httpError for AccessDeniedException is 403, so the corrected refusal needs an explicit 400.

Supporting source read (citations only):
  services/service-com-amazonaws-bedrockdataautomationruntime-amazonbedrockkeystoneruntimeservice/src/ops/invoke_data_automation_async.rs:191-283 — the whole pre-mint gate chain; no tag-count gate exists, and lines 264-283 lift the unresolved-reference refusal into ValidationException.
  services/service-com-amazonaws-bedrockdataautomationruntime-amazonbedrockkeystoneruntimeservice/src/state.rs:86-88 — MAX_TAGS = 200, the only tag-count constant in the crate.
  services/service-com-amazonaws-bedrockdataautomationruntime-amazonbedrockkeystoneruntimeservice/src/state.rs:373-378 — PROJECT_NOT_FOUND_MESSAGE, and its comment stating the wording is this service's own.
  Smithy: TagList @length(min:0,max:200); AccessDeniedException errorKind client, httpError 403; ValidationException errorKind client, httpError 400.

## Steps to Reproduce
Cause 1 (50-user-tag limit not enforced):
1. CreateDataAutomationProject (bedrock-data-automation) with projectStage=LIVE and wait until GetDataAutomationProject reports status COMPLETED.
2. Create an S3 bucket in the request Region and PutObject a small PNG at source/checker.png.
3. Call InvokeDataAutomationAsync with inputConfiguration.s3Uri = s3://<bucket>/source/checker.png, outputConfiguration.s3Uri = s3://<bucket>/over-fifty, dataAutomationProfileArn = arn:aws:bedrock:<region>:<account>:data-automation-profile/us.data-automation-v1, dataAutomationConfiguration.dataAutomationProjectArn = the project from step 1, and tags = 51 entries [{key: "batch-000", value: "item-000"} ... {key: "batch-050", value: "item-050"}].
4. Observe HTTP 200 and a minted invocationArn. Expected: HTTP 400, code ValidationException, message "Error processing tags: The resultant tag set must not have more than 50 user tags."
5. Repeat with 201 tags to confirm the modelled list bound IS enforced (it is) and with 50 tags to confirm acceptance at the limit.

Cause 2 (unknown project ARN refused as the wrong class):
1. Create an S3 bucket in the request Region and PutObject a small PNG at source/bands.png.
2. CreateDataAutomationProject with projectType=ASYNC, projectStage=LIVE; wait until its status is COMPLETED. (Only needed to show the accepted path still works.)
3. Build unknown_arn = arn:aws:bedrock:<region>:<account>:data-automation-project/<20 random hex chars> — same account and Region, an id no project was ever given.
4. Call InvokeDataAutomationAsync with inputConfiguration.s3Uri = s3://<bucket>/source/bands.png, outputConfiguration.s3Uri = s3://<bucket>/unknown/, dataAutomationProfileArn = arn:aws:bedrock:<region>:<account>:data-automation-profile/us.data-automation-v1, dataAutomationConfiguration = {dataAutomationProjectArn: unknown_arn, stage: "LIVE"}.
5. Read the ClientError's Error.Code, Error.Message and ResponseMetadata.HTTPStatusCode. Observed: ('ValidationException', 'Data Automation Project ARN not found.', 400). Expected: ('AccessDeniedException', 'Data automation project does not exist, please verify the ARN and try again.', 400).
6. Confirm the same request naming the real project from step 2 is still accepted and still runs to Success.
