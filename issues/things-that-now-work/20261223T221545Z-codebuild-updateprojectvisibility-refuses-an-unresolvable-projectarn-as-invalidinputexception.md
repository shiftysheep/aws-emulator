Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-update-project-visibility-arn-length-floor
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-update-project-visibility-arn-length-floor
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|UpdateProjectVisibility|4xx->4xx|$.message
Issue-Related: 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 1d0ef520b2a270b63b9a152b51c5f2e23e9c86fd

# CodeBuild UpdateProjectVisibility refuses an unresolvable projectArn as InvalidInputException instead of ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `1d0ef520b2a270b63b9a152b51c5f2e23e9c86fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProjectVisibility

## Description
1 cause.

Cause 1 of 1: UpdateProjectVisibility pre-rejects a projectArn on its shape instead of resolving it, so a projectArn that does not name an existing project is misclassified as malformed input.

AWS: Smithy (com-amazonaws-codebuild-codebuild-20161006): UpdateProjectVisibility input member `projectArn` targets NonEmptyString with @length min 1 and is @required; the operation models BOTH InvalidInputException (client, httpError 400) and ResourceNotFoundException (client, httpError 400, doc 'The specified Amazon Web Services resource cannot be found.'). The only modeled constraint on projectArn is the length floor of 1, so any non-empty value clears input validation and the operation must then resolve the project. Recorded behavior for a non-empty projectArn that clears the length floor but names no project: HTTP 400 with `__type` `ResourceNotFoundException` and message `Project does not exist.` — that message is entirely fixed text with no variable parts, and AWS resolves the value as a missing project rather than as a badly-shaped ARN.

Emulator: HTTP 400 with `__type` `InvalidInputException` and message `Invalid project ARN`. The status matches but the error code and the message do not: the emulator applies an unmodeled ARN-format precondition before any lookup, and emits an error class AWS does not use for this input. (Note: the emulator's message for this case has also changed from the form recorded in the related open issue 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md, whose cause 8 describes the earlier `Invalid projectArn: <value> (expected arn:<partition>:codebuild:<region>:<account>:project/<name>)` text; that issue's replay key no longer owns this cluster, so this divergence is filed net-new and that issue is named here rather than relied on.)

Why: the error code is what drives client branching. A caller that treats ResourceNotFoundException as 'the project is gone — create it / stop polling / fall through to a create-or-update path' and InvalidInputException as 'the request itself is malformed — do not retry, surface a bug' takes the wrong branch entirely. SDK waiters and retry policies keyed on the modeled error shape likewise mis-handle the response, and a client that parses the message for the project identifier finds none because the emulator's text carries no variable part at all.

Fix: the UpdateProjectVisibility handler — drop the ARN-shape precondition and resolve `projectArn` against the project store, raising ResourceNotFoundException with the fixed message `Project does not exist.` when no project matches. Input validation on this member should enforce only the modeled NonEmptyString @length min 1, leaving InvalidInputException for values that actually violate the model.

Traces: codebuild-update-project-visibility-arn-length-floor#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 674 steps, 644 passed, 30 mismatched, score 95.5%).

Divergence cluster `service=codebuild|UpdateProjectVisibility|status=400->400|keys=$.__type,$.message`, fixture codebuild-update-project-visibility-arn-length-floor step task#5 (verdict: mismatch, expected_status 400, actual_status 400, owned_by: none):
  $.__type:   expected 'ResourceNotFoundException', got 'InvalidInputException'
  $.message:  expected 'Project does not exist.', got 'Invalid project ARN'

Message anatomy: AWS's `Project does not exist.` is 100% fixed text for this error class — there are no request- or state-derived substitutions. The emulator's `Invalid project ARN` is a different fixed string belonging to a different error class.

Model evidence (smithy_query, services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json):
- UpdateProjectVisibility input: projectArn -> NonEmptyString, @required, @length min 1; projectVisibility -> ProjectVisibilityType (@required); resourceAccessRole -> NonEmptyString, @length min 1.
- UpdateProjectVisibility errors: InvalidInputException (client, httpError 400, defaulted) and ResourceNotFoundException (client, httpError 400, defaulted).
- ResourceNotFoundException doc: 'The specified Amazon Web Services resource cannot be found.' — i.e. the shape AWS selects when the named resource does not resolve.

Related (does not cover this cluster): 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md carries only the `codebuild|UpdateProjectVisibility|4xx->4xx|$.__type` key and the superseded message text, so the replay reports this cluster as unowned.

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200 and the data listener accepts).
2. Replay fixture codebuild-update-project-visibility-arn-length-floor up to step task#5: it calls UpdateProjectVisibility with a non-empty projectArn that clears the modeled @length min 1 floor but resolves to no existing project, together with a valid projectVisibility.
3. Inspect the 400 response body: the emulator returns __type 'InvalidInputException' with message 'Invalid project ARN'.
4. Expected per the recorded AWS response: __type 'ResourceNotFoundException' with the fixed message 'Project does not exist.'.
5. Re-replay codebuild-update-project-visibility-arn-length-floor#task#5 after the fix to confirm both $.__type and $.message match.
