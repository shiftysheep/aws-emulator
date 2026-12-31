Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-publish-version-numbering
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-publish-version-numbering lambda-publish-version-paths-after-code-and-configuration-changes lambda-configuration-members-bounds-and-revision-preconditions lambda-delete-function-qualifier-refusals
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|PublishVersion|2xx->2xx|$.Description
Issue-Key: lambda|PublishVersion|2xx->2xx|$.FunctionArn
Issue-Key: lambda|PublishVersion|2xx->2xx|$.Version
Issue-Key: lambda|GetFunctionConfiguration|4xx->2xx|$.Message
Issue-Key: lambda|GetFunctionConfiguration|4xx->2xx|$.Type
Issue-Key: lambda|GetFunctionConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetFunctionConfiguration|4xx->2xx|status
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Description
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Timeout
Issue-Key: lambda|ListVersionsByFunction|2xx->2xx|$.Versions[*]
Issue-Key: lambda|ListVersionsByFunction|2xx->2xx|$.Versions[*].Description
Issue-Key: lambda|ListVersionsByFunction|2xx->2xx|$.Versions[*].Timeout
Issue-Key: lambda|PublishVersion|2xx->2xx|$.Role
Issue-Key: lambda|DeleteFunction|2xx->4xx|$
Issue-Related: 20261218T104925Z-lambda-createfunction-the-timeout-ceiling-is-900-instead.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: published versions are numbered and snapshotted wrongly across the publish path

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishVersion

## Description
8 causes. AWS only mints a new version when $LATEST's code/configuration has actually changed since the last publish, and each version freezes the configuration as it stood at publish time. The emulator mints a version per call and snapshots the wrong configuration, so every version number and every per-version read after the first publish is off.

Cause 1 of 8: PublishVersion mints a second version for an unchanged $LATEST.
AWS: Smithy: PublishVersion output FunctionConfiguration {Version @pattern ^(\$LATEST|[0-9]+)$, FunctionArn, Description, ...}, errors include InvalidParameterValueException @400, PreconditionFailedException @412. Recorded behavior: publishing when nothing changed returns the EXISTING version - Version '1', FunctionArn '...:function:<name>:1', and the Description of that version (empty string here, because the description accompanying the second call applies to $LATEST, not to the returned version).
Emulator: returns Version '2' with '...:<name>:2' and the new Description.
Why: version numbers diverge from AWS from the first duplicate publish onward; aliases, ARNs and any client that records the returned version then address versions that do not exist on AWS (or hold different code).
Fix: the PublishVersion handler - compare the candidate against the latest published version before minting a new one.
Traces: lambda-publish-version-numbering#task#7 (cluster of 2: also lambda-publish-version-paths-after-code-and-configuration-changes#task#11).

Cause 2 of 8: GetFunctionConfiguration answers 200 for a version that was never published.
AWS: 404 ResourceNotFoundException with `Type` = 'User' and `Message` = 'Function not found: <function ARN>:<version>' - fixed text 'Function not found: ' plus the qualified ARN built from the request.
Emulator: 200 with a configuration body.
Why: the caller is told a version exists that does not; a deploy that checks a version before pointing an alias at it passes wrongly.
Fix: the GetFunctionConfiguration handler's qualifier resolution (a consequence of cause 1 minting the extra version).
Traces: lambda-publish-version-numbering#task#8 (cluster of 3: also task#13, task#19).

Cause 3 of 8: subsequent publishes are each one number ahead.
AWS: Version '2' with FunctionArn '...:<name>:2'.
Emulator: Version '3' with '...:<name>:3'.
Why: as cause 1 - the off-by-one propagates to every later publish.
Fix: as cause 1.
Traces: lambda-publish-version-numbering#task#11 (cluster of 3: also task#14, task#17).

Cause 4 of 8: a published version's Description is the one from the wrong publish.
AWS: reading the version's configuration returns the Description frozen at publish time ('after change').
Emulator: returns 'only a description' - the description of a different publish call.
Why: each version is supposed to be an immutable snapshot; a client reading a version sees configuration that belongs to another one.
Fix: the PublishVersion handler's configuration snapshot (per-version state).
Traces: lambda-publish-version-numbering#task#12.

Cause 5 of 8: a published version's Description and Timeout are both from the wrong publish.
AWS: Description 'changed' and Timeout 5 for that version.
Emulator: 'after change' and 3.
Why: as cause 4, and Timeout is behaviourally significant - the version runs with a different limit than AWS reports.
Fix: as cause 4.
Traces: lambda-publish-version-numbering#task#18.

Cause 6 of 8: ListVersionsByFunction lists a version AWS does not have, with shifted snapshots.
AWS: the listing carries the published versions, each with its own frozen Description/Timeout; there is no element at index 4.
Emulator: `Versions[2].Description` and `Versions[3].Description`/`Versions[3].Timeout` are shifted by one publish, and an extra `Versions[4]` (version '4') is present.
Why: the enumeration a client uses to reconcile deployed versions does not match AWS - it both lists a phantom version and attributes configuration to the wrong ones.
Fix: as causes 1 and 4.
Traces: lambda-publish-version-numbering#task#20.

Cause 7 of 8: PublishVersion snapshots a Role that was never accepted.
AWS: the published version carries the role ARN the function actually has.
Emulator: carries the role ARN of a refused update ('...:role/sim2real/<name>-absent-role').
Why: the frozen version records configuration AWS rejected, so the version cannot be reasoned about from the API.
Fix: as cause 4, and the refused-update commit noted in the UpdateFunctionCode state issue.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#24.

Cause 8 of 8: DeleteFunction with a version qualifier is refused not-found.
AWS: HTTP 204 with an empty body.
Emulator: 404 with {'__type': 'ResourceNotFoundException', 'Message': 'Function not found: <function ARN>:<version>', 'Type': 'User'}.
Why: the delete does not happen, so teardown leaves the version behind and a caller retrying the delete loops on a 404.
Fix: the DeleteFunction handler's qualifier resolution.
Traces: lambda-delete-function-qualifier-refusals#task#10 (cluster of 3: also task#11, task#18).

## Evidence
Cause 1: expected `$.Version` '1' / `$.FunctionArn` '...:<name>:1' / `$.Description` ''; actual '2' / '...:<name>:2' / 'only a description'.
Cause 2: expected 404 / `Type` 'User' / 'Function not found: arn:aws:lambda:us-west-2:000000000000:function:<name>:2'; actual 200 with a configuration body.
Cause 3: expected `$.Version` '2'; actual '3'.
Cause 4: expected `$.Description` 'after change'; actual 'only a description'.
Cause 5: expected `$.Description` 'changed' and `$.Timeout` 5; actual 'after change' and 3.
Cause 6: expected no `$.Versions[4]`; actual a version '4' entry, with Versions[2]/Versions[3] descriptions and Timeout shifted.
Cause 7: expected `$.Role` the function's accepted role ARN; actual the refused '...-absent-role' ARN.
Cause 8: expected 204 with an empty body; actual 404 ResourceNotFoundException 'Function not found: ...:999'.

## Steps to Reproduce
Replay lambda-publish-version-numbering steps task#7, task#8, task#11, task#12, task#18 and task#20; lambda-configuration-members-bounds-and-revision-preconditions step task#24; lambda-delete-function-qualifier-refusals step task#10.
