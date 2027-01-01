Issue-Source: trace-sweep-divergence
Issue-Trace: glue-udf-create-rejects-invalid-function-input
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-udf-create-rejects-invalid-function-input glue-udf-delete-rejects-invalid-input glue-user-defined-function-catalog-management glue-user-defined-function-update-and-listing-refusals
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateUserDefinedFunction|4xx->2xx|$
Issue-Key: glue|CreateUserDefinedFunction|4xx->2xx|status
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[*]
Issue-Key: glue|GetUserDefinedFunction|4xx->4xx|$.Message
Issue-Key: glue|GetUserDefinedFunctions|4xx->2xx|$.Message
Issue-Key: glue|GetUserDefinedFunctions|4xx->2xx|$.__type
Issue-Key: glue|GetUserDefinedFunctions|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 06ae120da7c98e93090376b267e03e2fc76b0723

# glue user-defined function input validation and not-found message diverge

> _Note: this issue was identified against the code base at commit `06ae120da7c98e93090376b267e03e2fc76b0723`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserDefinedFunction

## Description
The user-defined-function handlers accept input Glue rejects and word the not-found error differently, so refusals the corpus records as 400s are served as 200s. Four clusters, all in glue.

Cause 1 of 4: CreateUserDefinedFunction does not reject a Lake Formation-governed function without an artifact location. AWS: Smithy CreateUserDefinedFunction models InvalidInputException (errorKind client, httpError 400) among its errors, and com.amazonaws.glue#UserDefinedFunction.ArtifactLocation is documented as 'The Amazon S3 location that contains the function's artifacts. This location must be registered with Lake Formation. Glue returns this field only for functions whose GovernanceMode is LAKE_FORMATION.' The recording shows AWS answering HTTP 400 with __type 'InvalidInputException' and Message 'LakeFormation-governed UDF requires artifactLocation' - the whole message is fixed text for this error class, with no variable part. Emulator: HTTP 200 with an empty body ({}), i.e. the function is created. Why: a client that relies on the refusal creates a governed function with no registered artifact location; Lake Formation grants then apply to a function that cannot be executed, and the client never learns its request was invalid. Fix: CreateUserDefinedFunction's input validation (reject FunctionInput with GovernanceMode LAKE_FORMATION and no ArtifactLocation with InvalidInputException / 400). Traces: glue-udf-create-rejects-invalid-function-input#task#4.

Cause 2 of 4: because cause 1's create is accepted, the subsequent listing returns the wrong function. AWS: GetUserDefinedFunctions returns the IAM-governed function that was legitimately created (GovernanceMode 'IAM_ONLY', FunctionType 'RegularFunction', ResourceUris []). Emulator: the listing instead contains the Lake Formation-governed entry it should never have accepted, with GovernanceMode 'LAKE_FORMATION' and no FunctionType. Why: catalog state diverges from AWS for every later read, so the whole flow after the unvalidated create is wrong. Fix: the same validation as cause 1 (state follows once the create is refused); the missing FunctionType is tracked separately. Traces: glue-udf-create-rejects-invalid-function-input#task#7.

Cause 3 of 4: the not-found message for a UDF read is reworded. AWS: GetUserDefinedFunction models EntityNotFoundException (client, httpError 400); the recording shows HTTP 400 with Message 'Cannot find function.' - fixed text with no variable part, so no name is interpolated. Emulator: HTTP 400 with Message 'Function <FunctionName> not found.', interpolating the requested function name. Why: a client matching on the documented message text does not recognise the error, and the emulator additionally leaks the requested name into a message AWS keeps generic. Fix: the GetUserDefinedFunction not-found error construction. Traces: glue-udf-delete-rejects-invalid-input#task#8 (cluster also covers glue-user-defined-function-catalog-management#task#9).

Cause 4 of 4: GetUserDefinedFunctions does not reject a malformed Pattern. AWS: GetUserDefinedFunctions.Pattern is a required NameString and the operation models InvalidInputException (client, httpError 400); the recording shows HTTP 400 with __type 'InvalidInputException' and Message 'Invalid pattern syntax: error parsing regexp: missing argument to repetition operator: `*`' - the fixed part is 'Invalid pattern syntax: error parsing regexp: ' and the remainder is the regexp-compiler's own diagnostic for the supplied pattern, so the trailing text varies with the request's Pattern value. Emulator: HTTP 200 with no __type and no Message, i.e. the malformed pattern is silently treated as matching. Why: a client sending a bad pattern gets a successful but meaningless listing instead of a validation error, and never learns the filter was not applied. Fix: GetUserDefinedFunctions' Pattern validation - compile the pattern and surface the compiler diagnostic as InvalidInputException / 400. Traces: glue-user-defined-function-update-and-listing-refusals#task#8.

## Evidence
Cause 1 (representative, fixture glue-udf-create-rejects-invalid-function-input step task#4): status expected 400, got 200; body expected {'__type': 'InvalidInputException', 'Message': 'LakeFormation-governed UDF requires artifactLocation'}, got {} (empty_body). Cause 2 (same fixture, task#7): $.UserDefinedFunctions[0] expected the IAM_ONLY/RegularFunction entry, got the '-lf' Lake Formation entry with GovernanceMode 'LAKE_FORMATION' and no FunctionType. Cause 3 (glue-udf-delete-rejects-invalid-input task#8): both sides 400, $.Message expected 'Cannot find function.', got 'Function <FunctionName> not found.' Cause 4 (glue-user-defined-function-update-and-listing-refusals task#8): status expected 400, got 200; $.__type missing (expected 'InvalidInputException'); $.Message missing (expected 'Invalid pattern syntax: error parsing regexp: missing argument to repetition operator: `*`'). Smithy: CreateUserDefinedFunction / GetUserDefinedFunction / GetUserDefinedFunctions all declare InvalidInputException and EntityNotFoundException as client errors with httpError 400; GetUserDefinedFunctions.Pattern is required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay glue-udf-create-rejects-invalid-function-input step task#4 (CreateUserDefinedFunction with GovernanceMode LAKE_FORMATION and no ArtifactLocation) - the emulator answers 200 instead of 400 InvalidInputException - then step task#7 to see the resulting listing diverge.
3. Replay glue-udf-delete-rejects-invalid-input step task#8 (GetUserDefinedFunction for a missing function) and compare the 400 Message.
4. Replay glue-user-defined-function-update-and-listing-refusals step task#8 (GetUserDefinedFunctions with Pattern '*') - the emulator answers 200 instead of 400 InvalidInputException.
5. All four steps must pass before this issue is closed.
