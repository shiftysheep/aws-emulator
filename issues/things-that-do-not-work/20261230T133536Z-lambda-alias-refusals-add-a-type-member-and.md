Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-alias-latest-with-additional-version-weights-refused
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-alias-latest-with-additional-version-weights-refused lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks lambda-updates-failing-two-checks-at-once
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateAlias|4xx->4xx|$.Type
Issue-Key: lambda|UpdateAlias|4xx->4xx|$.Type
Issue-Key: lambda|UpdateAlias|4xx->4xx|$.message
Issue-Key: lambda|UpdateAlias|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|UpdateAlias|4xx->4xx|status
Issue-Related: 20261230T133536Z-lambda-validationexception-messages-diverge-in-error-ordering-integer.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: alias refusals add a Type member and evaluate their checks in the wrong order

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
5 causes. The alias handlers' refusal bodies do not match AWS: they add a `Type` member AWS omits for the routing-configuration refusals, and when a request breaks more than one alias rule the emulator reports a different (or an entirely unrelated) one because it resolves the target version before applying the routing rules.

Cause 1 of 5: CreateAlias routing-configuration refusal carries an extra `Type` member.
AWS: Smithy: CreateAlias errors include InvalidParameterValueException @400; AliasRoutingConfiguration.AdditionalVersionWeights is the member under test. The recorded 400 body for this refusal has only `message` (no `Type`).
Emulator: adds `Type`: 'User' to the body.
Why: a client that treats the error body shape as fixed (or diffs it) sees a member AWS does not send for this error; the extra member is not harmless because Lambda does send `Type` for other refusals, so its presence/absence is a real discriminator.
Fix: the CreateAlias handler's error serializer for routing-configuration refusals.
Traces: lambda-alias-latest-with-additional-version-weights-refused#task#9 (cluster of 5, also lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks#task#32, lambda-updates-failing-two-checks-at-once#task#44).

Cause 2 of 5: UpdateAlias routing-configuration refusal carries an extra `Type` member.
AWS: same, recorded body has `message` only.
Emulator: adds `Type`: 'User'.
Why: as cause 1.
Fix: the UpdateAlias handler's error serializer.
Traces: lambda-alias-latest-with-additional-version-weights-refused#task#12 (cluster of 3).

Cause 3 of 5: UpdateAlias with more than one AdditionalVersionWeights entry naming an unpublished version.
AWS: the routing-configuration cardinality rule is applied before the versions it names are resolved, so the refusal is 400 InvalidParameterValueException with `message` = 'Number of items in AdditionalVersionWeights cannot be greater than 1' - fixed text, no request-derived part.
Emulator: 404 ResourceNotFoundException, `message` = 'Function not found: <function ARN>:<version>' (x-amzn-errortype: ResourceNotFoundException) - it resolved the weighted version first.
Why: the caller is told the function does not exist when the function does exist; the actual defect (two weights) is never reported, and a 404 drives SDK retry/exists logic down the wrong path.
Fix: the UpdateAlias handler - order the AdditionalVersionWeights cardinality check ahead of version resolution.
Traces: lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks#task#41 (cluster of 2).

Cause 4 of 5: UpdateAlias pointing $LATEST at an alias with more than one version.
AWS: 400 InvalidParameterValueException, `message` = '$LATEST is not supported for an alias pointing to more than 1 version' (fixed text), and the body carries no `Type` member.
Emulator: 404 ResourceNotFoundException 'Function not found: <function ARN>:<version>' plus `Type`: 'User'.
Why: the documented $LATEST restriction is invisible to the caller; it instead sees a not-found for a resource that exists.
Fix: the UpdateAlias handler - apply the $LATEST routing rule before resolving the version, and drop `Type`.
Traces: lambda-updates-failing-two-checks-at-once#task#43.

Cause 5 of 5: CreateAlias breaking both the $LATEST rule and the weight-count rule reports the wrong one.
AWS: when both are broken the recorded refusal is '$LATEST is not supported for an alias pointing to more than 1 version' (and no `Type`), i.e. the $LATEST rule has precedence.
Emulator: reports 'Number of items in AdditionalVersionWeights cannot be greater than 1' and adds `Type`: 'User'.
Why: the caller fixes the weight list, re-submits, and is refused again for the rule it was never told about.
Fix: the CreateAlias handler - rule precedence in the routing-configuration validation.
Traces: lambda-updates-failing-two-checks-at-once#task#45.

## Evidence
Causes 1-2: expected body without `Type`; actual `Type`: 'User' present (status 400 both sides).
Cause 3: expected 400 / 'Number of items in AdditionalVersionWeights cannot be greater than 1'; actual 404 ResourceNotFoundException / 'Function not found: arn:aws:lambda:us-west-2:000000000000:function:<name>:9'.
Cause 4: expected 400 / '$LATEST is not supported for an alias pointing to more than 1 version'; actual 404 ResourceNotFoundException / 'Function not found: ...:9' with `Type`: 'User'.
Cause 5: expected 400 / '$LATEST is not supported for an alias pointing to more than 1 version'; actual 400 / 'Number of items in AdditionalVersionWeights cannot be greater than 1' with `Type`: 'User'.

## Steps to Reproduce
Replay lambda-alias-latest-with-additional-version-weights-refused steps task#9 and task#12; lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks step task#41; lambda-updates-failing-two-checks-at-once steps task#43 and task#45.
