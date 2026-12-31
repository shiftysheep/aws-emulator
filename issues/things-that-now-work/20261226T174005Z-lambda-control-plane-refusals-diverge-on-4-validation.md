Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.create-function-dead-letter-target-arn-over-length-rejected lambda.create-function-role-arn-past-1600-characters-rejected lambda.create-function-tracing-mode-outside-enum-rejected lambda.publish-layer-version-unknown-compatible-runtime-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.create-function-dead-letter-target-arn-over-length-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lambda.create-function-role-arn-past-1600-characters-rejected|run#18|AssertionError|assert (code, msg) == (
Issue-Key: lambda.create-function-tracing-mode-outside-enum-rejected|run#11|AssertionError|assert got == want, f"TracingConfig mode 'Passthrough' answered {got!r}, expected {want!r}"
Issue-Key: lambda.publish-layer-version-unknown-compatible-runtime-rejected|run#13|AssertionError|assert (code, head, sep) == ("ValidationException", expected_head, "enum value set: ["), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: ac5daff216e8df6105dc355bdbd1e1252deca9f7

# Lambda control-plane refusals diverge on 4 validation causes: an empty DeadLetterConfig.TargetArn is accepted, and the Role-ARN / TracingConfig.Mode / CompatibleRuntimes refusals carry the wrong error class or message

> _Note: this issue was identified against the code base at commit `ac5daff216e8df6105dc355bdbd1e1252deca9f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Four independent net-new root causes in the Lambda control plane's request validation. Each is a distinct defect and each must be closed before this issue is submitted.

Cause 1 of 4: CreateFunction accepts an empty DeadLetterConfig.TargetArn and creates the function.
AWS: Smithy (com.amazonaws.lambda) — CreateFunction.DeadLetterConfig is DeadLetterConfig, whose member TargetArn targets ResourceArn with @length {min:0,max:10000} and pattern ^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$. The empty string satisfies both the length floor and the empty alternative of that pattern, so the model does NOT reject it; AWS refuses it in the operation's own validation with HTTP 400, error code InvalidParameterValueException and the message "Invalid dead letter queue ARN: ARNs must start with 'arn:': " — fixed text "Invalid dead letter queue ARN: ARNs must start with 'arn:': " followed by the offending TargetArn value taken from the request (empty here, so the message ends at the colon-space). A TargetArn one character past the model bound (10001 characters) is instead refused with ValidationException and "1 validation error detected: Value '<targetArn>' at 'deadLetterConfig.targetArn' failed to satisfy constraint: Member must have length less than or equal to 10000", where <targetArn> is the value from the request and 10000 is the modelled @length max. Either refusal must create nothing: a following GetFunction answers ResourceNotFoundException with "Function not found: arn:aws:lambda:<region>:<account>:function:<functionName>".
Emulator: the request is accepted. CreateFunction answered HTTP 201 with a full function configuration whose DeadLetterConfig reads {"TargetArn": ""} and State Pending / StateReasonCode Creating — no refusal at all, so the over-length branch of the same validation is never reached either.
Why: a client that sends a blank or malformed dead-letter target gets a function that AWS would never have created, and it silently has no dead-letter queue. Failed asynchronous invocations are then dropped with no record, and the caller has no error to react to — the exact class of misconfiguration the refusal exists to surface.
Fix: the CreateFunction handler's DeadLetterConfig validation — the TargetArn must be ARN-checked (and length-checked against the modelled 10000 bound) before any function state is written, so the refused create leaves nothing readable.
Traces: lambda.create-function-dead-letter-target-arn-over-length-rejected.

Cause 2 of 4: CreateFunction refuses an over-1600-character Role ARN with the wrong error class and message.
AWS: Smithy — CreateFunction.Role targets RoleArn with @length {min:0,max:10000} and pattern ^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$. 1600 is NOT a modelled bound; it is the ARN parser's ceiling, so AWS refuses a 1601-character Role with HTTP 400, error code InvalidParameterValueException and the message "Could not construct arn object from role arn. Error : ARNs must be at most 1600: <roleArn>" — fixed text "Could not construct arn object from role arn. Error : ARNs must be at most 1600: " plus the Role value from the request. Only past the modelled bound (10001 characters) does AWS switch to ValidationException with "1 validation error detected: Value '<roleArn>' at 'role' failed to satisfy constraint: Member must have length less than or equal to 10000". A Role exactly at 1600 characters parses, so it is refused only for assumability, with InvalidParameterValueException and "The role defined for the function cannot be assumed by Lambda.".
Emulator: a 1601-character Role ARN draws ValidationException with "1 validation error detected: Value '<roleArn>' at 'role' failed to satisfy constraint: Member must have length less than or equal to 1600" — the wrong error code, and a message that states 1600 as the member's length constraint when the model states 10000.
Why: 1600 and 10000 are different gates with different codes. A client distinguishing a malformed ARN (InvalidParameterValueException, retry with a corrected ARN) from a schema violation (ValidationException) is routed to the wrong branch, and a client reading the stated limit out of the message is told the wrong number for the member.
Fix: the CreateFunction handler's Role validation — apply the modelled @length 10000 as the ValidationException gate and perform the 1600-character ARN-parse check separately, raising InvalidParameterValueException with the parser's wording.
Traces: lambda.create-function-role-arn-past-1600-characters-rejected.

Cause 3 of 4: the off-enum TracingConfig.Mode refusal names the wrong enum value set.
AWS: Smithy — TracingConfig.Mode targets the TracingMode enum with values [Active, PassThrough]. A case-wrong value such as "Passthrough" is refused with HTTP 400, error code ValidationException and the message "1 validation error detected: Value '<mode>' at 'tracingConfig.mode' failed to satisfy constraint: Member must satisfy enum value set: [event]" — fixed text with <mode> taken from the request. Recorded behavior only for the bracketed set: AWS names it as [event] here, not as the two modes the API actually accepts; the recording confirms that literal.
Emulator: same status and code, but the message ends "...failed to satisfy constraint: Member must satisfy enum value set: [Active, PassThrough]" — it renders the model's own value list instead of AWS's literal.
Why: the status and code match, so the divergence is purely in message text that fixture-based and golden-response clients compare exactly; any consumer that asserts on, parses or logs the refusal text sees a message AWS never emits.
Fix: the CreateFunction handler's TracingConfig validation / its ValidationException message serializer — emit the enum-set text AWS emits for this member rather than deriving it from the model's value list.
Traces: lambda.create-function-tracing-mode-outside-enum-rejected.

Cause 4 of 4: the off-enum PublishLayerVersion CompatibleRuntimes refusal wraps the enum set in a nested constraint list.
AWS: Smithy — PublishLayerVersion.CompatibleRuntimes is CompatibleRuntimes, a list of the Runtime enum. A runtime outside that enum is refused with HTTP 400, error code ValidationException and a single flat message: "1 validation error detected: Value '[<runtime>]' at 'compatibleRuntimes' failed to satisfy constraint: Member must satisfy enum value set: [<comma-separated Runtime enum values>]" — the head before "enum value set: [" is fixed text with <runtime> taken from the request, and the bracketed listing is the Runtime enum's values. Nothing in the model or the recording produces a second nested constraint clause or a null clause.
Emulator: the message is "1 validation error detected: Value '[nodejs23.x]' at 'compatibleRuntimes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [nodejs, ... , custom], Member must not be null]" — it inserts an extra "Member must satisfy constraint: [" wrapper around the enum listing and appends ", Member must not be null]".
Why: the fixed head a client parses to find the offending value and the bracketed valid-value list is broken by the extra nesting, so a client that splits the message on "enum value set: [" ... "]" to recover the accepted runtimes reads a mangled list, and an exact-text comparison fails outright.
Fix: the list-member constraint-violation rendering used by PublishLayerVersion's validation — a list whose member violates only an enum constraint must emit the single flat "Member must satisfy enum value set: [...]" clause, with no nested constraint list and no not-null clause.
Traces: lambda.publish-layer-version-unknown-compatible-runtime-rejected.

## Evidence
Cause 1 — lambda.create-function-dead-letter-target-arn-over-length-rejected
Expected: CreateFunction(DeadLetterConfig={"TargetArn": ""}) refused with ("InvalidParameterValueException", "Invalid dead letter queue ARN: ARNs must start with 'arn:': ") and nothing created.
Actual: AssertionError: expected a refusal, but the call succeeded: HTTPStatusCode 201, body includes 'DeadLetterConfig': {'TargetArn': ''}, 'State': 'Pending', 'StateReasonCode': 'Creating'.

Cause 2 — lambda.create-function-role-arn-past-1600-characters-rejected
Expected: ("InvalidParameterValueException", "Could not construct arn object from role arn. Error : ARNs must be at most 1600: <roleArn>").
Actual: AssertionError: a 1601-character role ARN drew 'ValidationException': "1 validation error detected: Value 'arn:aws:iam::111122223333:role/rrr...' ... constraint: Member must have length less than or equal to 1600".

Cause 3 — lambda.create-function-tracing-mode-outside-enum-rejected
Expected: ('ValidationException', "1 validation error detected: Value 'Passthrough' at 'tracingConfig.mode' failed to satisfy constraint: Member must satisfy enum value set: [event]").
Actual: ('ValidationException', "1 validation error detected: Value 'Passthrough' at 'tracingConfig.mode' failed to satisfy constraint: Member must satisfy enum value set: [Active, PassThrough]").

Cause 4 — lambda.publish-layer-version-unknown-compatible-runtime-rejected
Expected head: "1 validation error detected: Value '[nodejs23.x]' at 'compatibleRuntimes' failed to satisfy constraint: Member must satisfy " immediately followed by "enum value set: [".
Actual: ('ValidationException', "1 validation error detected: Value '[nodejs23.x]' at 'compatibleRuntimes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [nodejs, nodejs4.3, ... , custom], Member must not be null]").

## Steps to Reproduce
Cause 1: CreateRole with the lambda.amazonaws.com trust policy. Call CreateFunction(FunctionName=<new>, Runtime=python3.13, Role=<roleArn>, Handler=main.handler, Code={ZipFile:<zip>}, DeadLetterConfig={"TargetArn": ""}). Observe HTTP 201 and a created function instead of InvalidParameterValueException. Repeat with a TargetArn of 10001 characters and observe the ValidationException/10000 message is likewise not produced; GetFunction on the name must answer ResourceNotFoundException.

Cause 2: Call CreateFunction with Role set to a syntactically valid IAM role ARN padded to exactly 1601 characters. Observe ValidationException naming a 1600 length constraint instead of InvalidParameterValueException "Could not construct arn object from role arn. Error : ARNs must be at most 1600: <roleArn>". Repeat at exactly 1600 characters (expect InvalidParameterValueException "The role defined for the function cannot be assumed by Lambda.") and at 10001 characters (expect ValidationException naming 10000).

Cause 3: Call CreateFunction with TracingConfig={"Mode": "Passthrough"} (case-wrong). Observe the ValidationException message names [Active, PassThrough] instead of [event].

Cause 4: PublishLayerVersion(LayerName=<new>, Content={ZipFile:<zip>}, CompatibleRuntimes=["nodejs22.x"]) to mint version 1, then PublishLayerVersion on the same layer with CompatibleRuntimes=["nodejs23.x"]. Observe the ValidationException message wraps the enum listing in "Member must satisfy constraint: [... , Member must not be null]" instead of the flat "Member must satisfy enum value set: [...]" form; ListLayerVersions must still report only [1].
