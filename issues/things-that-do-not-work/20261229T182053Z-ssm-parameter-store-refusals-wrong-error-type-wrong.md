Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused ssm-put-parameter-key-id-on-a-non-secure-type-refused ssm-parameter-value-holding-a-parameter-reference-refused ssm-put-parameter-ec2-image-data-type-on-secure-and-list-types-refused
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|PutParameter|4xx->4xx|$.__type
Issue-Key: ssm|PutParameter|4xx->4xx|$.message
Issue-Key: ssm|PutParameter|4xx->4xx|$.Message
Issue-Key: ssm|GetParameter|4xx->4xx|$.__type
Issue-Key: ssm|GetParameter|4xx->4xx|$.message
Issue-Key: ssm|PutParameter|4xx->2xx|$.__type
Issue-Key: ssm|PutParameter|4xx->2xx|$.message
Issue-Key: ssm|PutParameter|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 01288ea6c92b1ed8c19146cd2e85eb20801de251

# ssm Parameter Store refusals: wrong error type, wrong message text, and an unenforced aws:ec2:image type check

> _Note: this issue was identified against the code base at commit `01288ea6c92b1ed8c19146cd2e85eb20801de251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutParameter

## Description
Parameter Store's request-validation surface diverges on all four things a client can see about a refusal: the error type, the member the message is carried in, the message text, and — for one rule — whether the request is refused at all. 5 net-new causes, all in PutParameter/GetParameter validation.

Cause 1 of 5: PutParameter on a name prefixed 'aws' or 'ssm' answers the wrong error type and a non-AWS message (fixture ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused, step task#1).
  AWS: Smithy: PutParameter.Name targets PSParameterName (length 1..2048); the operation's modeled errors do not include a reserved-prefix error, so this is recorded behavior only. The recording refuses with HTTP 400 and __type 'ValidationException', message exactly: Parameter name: can't be prefixed with "aws" or "ssm" (case-insensitive). That whole sentence is fixed text — AWS names neither the rejected value nor which of the two prefixes matched.
  Emulator: HTTP 400 with __type 'ParameterPatternMismatchException' and message "Name '<name>' is prefixed with 'aws': a parameter name can't be prefixed with aws or ssm (case-insensitive)" — an emulator-authored sentence that echoes the request's Name and names the matched prefix.
  Why: ParameterPatternMismatchException is a modeled Parameter Store error with its own meaning (the value violated the parameter's AllowedPattern), so a client that branches on the error type routes a naming-policy failure into retry/repair logic meant for pattern violations, and a client that matches AWS's message text does not match at all.
  Fix: PutParameter's name validation — the error type it raises and the message template it emits.
  Traces: ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused#task#1 (cluster also covers #task#2 and ssm-put-parameter-key-id-on-a-non-secure-type-refused#task#2 and #task#3).

Cause 2 of 5: PutParameter on a reserved name used as a path prefix answers the wrong error class entirely and omits the message (fixture ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused, step task#3).
  AWS: recorded behavior only. For a name whose first sub-path is reserved (e.g. 'aWs.../leaf'), the recording refuses with HTTP 400 and __type 'AccessDeniedException', carrying the message in the 'Message' member: No access to reserved parameter name: <name>. — fixed text 'No access to reserved parameter name: ' plus the request's Name and a trailing period.
  Emulator: HTTP 400 with __type 'ParameterPatternMismatchException' and no 'Message' member at all.
  Why: AWS classifies this as an authorization refusal, not a validation one. A client distinguishing 'I may not use this name' from 'this name is malformed' — the difference between failing the deploy and renaming the parameter — cannot do so, and a client reading $.Message for operator output gets nothing.
  Fix: PutParameter's reserved-name check — the error class it raises and the error member it serializes the message into.
  Traces: ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused#task#3.

Cause 3 of 5: GetParameter resolves a reserved-prefix name before validating it, so a malformed name reads as a missing one (fixture ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused, step task#9).
  AWS: Smithy: GetParameter.Name targets PSParameterName (required, length 1..2048); modeled errors are InternalServerError, InvalidKeyId, ParameterNotFound, ParameterVersionNotFound — ParameterNotFound is the lookup miss. Recorded behavior: a reserved-prefix name is refused first, with HTTP 400, __type 'ValidationException' and message: Parameter name: can't be prefixed with "ssm" (case-insensitive). If formed as a path, it can consist of sub-paths divided by slash symbol; each sub-path can be formed as a mix of letters, numbers and the following 3 symbols .-_ — all fixed text.
  Emulator: HTTP 400 with __type 'ParameterNotFound' and no 'message' member, i.e. validation runs after (or instead of) the name check, so precedence is inverted.
  Why: a caller is told the parameter does not exist when AWS tells it the name is not usable; a provisioning flow reacts by creating the parameter — which PutParameter then also refuses — instead of fixing the name.
  Fix: GetParameter's handler — hoist name validation ahead of the store lookup, and emit the ValidationException with AWS's text.
  Traces: ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused#task#9.

Cause 4 of 5: PutParameter's nested-parameter refusal uses non-AWS message text (fixture ssm-parameter-value-holding-a-parameter-reference-refused, step task#2).
  AWS: recorded behavior only — a Value containing a {{...}} reference is refused HTTP 400 with the message: Parameter value failed to satisfy constraint: Parameter value can't nest another parameter. Do not use "{{}}" in the value. All of it is fixed text; AWS does not echo the offending value.
  Emulator: HTTP 400 with "Value carries a value wrapped in double brackets: a parameter value can't reference or nest another parameter" — a different, emulator-authored sentence (the error type matches).
  Why: AWS's wording is the 'failed to satisfy constraint' family that clients and operators grep for; the substitute sentence breaks message-matching assertions and operator runbooks.
  Fix: PutParameter's value validation message template.
  Traces: ssm-parameter-value-holding-a-parameter-reference-refused#task#2 (cluster also covers #task#3).

Cause 5 of 5: PutParameter accepts an aws:ec2:image DataType on a SecureString/StringList parameter that AWS refuses (fixture ssm-put-parameter-ec2-image-data-type-on-secure-and-list-types-refused, step task#1).
  AWS: Smithy: PutParameter.DataType targets ParameterDataType (length 0..128) and Type targets the ParameterType enum; the combination rule is recorded behavior only. The recording refuses with HTTP 400, __type 'ValidationException' and message: The aws:ec2:image data type is not supported for the following input type: SecureString — fixed text 'The aws:ec2:image data type is not supported for the following input type: ' plus the request's Type value (SecureString here, StringList in the sibling step).
  Emulator: HTTP 200 with no error body at all — the parameter is created and versioned.
  Why: the refusal is the only thing stopping a caller from storing an AMI-id parameter in a form AWS will never validate or resolve; accepting it means the emulator reports a working configuration that AWS rejects outright, and the divergence only surfaces in production.
  Fix: PutParameter's validation — add the DataType-vs-Type compatibility gate before the parameter is written to state.
  Traces: ssm-put-parameter-ec2-image-data-type-on-secure-and-list-types-refused#task#1 (cluster also covers #task#2 for StringList).

## Evidence
Replay of trace set simparity-wire-aws-v1. All five clusters returned verdict=mismatch with owned_by=[] and stub_path="".

1. ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused#task#1 — PutParameter, expected_status 400, actual_status 400, affected_count 4 (also #task#2, ssm-put-parameter-key-id-on-a-non-secure-type-refused#task#2, #task#3): '$.__type: value_mismatch (expected ValidationException, got ParameterPatternMismatchException)'; '$.message: value_mismatch (expected \'Parameter name: can\'t be prefixed with "aws" or "ssm" (case-insensitive).\', got "Name \'awssim2real-probe-ssm-rsv-42c8d5ac\' is prefixed with \'aws\': a parameter name can\'t be prefixed with aws or ssm (case-insensitive)")'.
2. ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused#task#3 — PutParameter, 400 -> 400: '$.__type: value_mismatch (expected AccessDeniedException, got ParameterPatternMismatchException)'; '$.Message: missing (expected \'No access to reserved parameter name: aWssim2real-probe-ssm-rsv-42c8d5ac/leaf.\', got None)'.
3. ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused#task#9 — GetParameter, 400 -> 400: '$.__type: value_mismatch (expected ValidationException, got ParameterNotFound)'; '$.message: missing (expected \'Parameter name: can\'t be prefixed with "ssm" (case-insensitive). If formed as a path, it can consist of sub-paths divided by slash symbol; each sub-path can be formed as a mix of letters, numbers and the following 3 symbols .-_\', got None)'.
4. ssm-parameter-value-holding-a-parameter-reference-refused#task#2 — PutParameter, 400 -> 400, affected_count 2 (also #task#3): '$.message: value_mismatch (expected \'Parameter value failed to satisfy constraint: Parameter value can\'t nest another parameter. Do not use "{{}}" in the value.\', got "Value carries a value wrapped in double brackets: a parameter value can\'t reference or nest another parameter")'.
5. ssm-put-parameter-ec2-image-data-type-on-secure-and-list-types-refused#task#1 — PutParameter, expected_status 400, actual_status 200, affected_count 2 (also #task#2): 'status: expected 400, got 200'; '$.__type: missing (expected ValidationException, got None)'; '$.message: missing (expected \'The aws:ec2:image data type is not supported for the following input type: SecureString\', got None)'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay ssm-parameter-name-reserved-aws-and-ssm-prefixes-refused step task#1 — PutParameter with a Name beginning 'aws'; inspect $.__type and $.message.
3. Cause 2: replay the same fixture step task#3 — PutParameter with a Name whose first sub-path is reserved (e.g. 'aWs<name>/leaf'); inspect $.__type and $.Message.
4. Cause 3: replay the same fixture step task#9 — GetParameter on a name prefixed 'ssm'; inspect $.__type and $.message and confirm validation precedes the store lookup.
5. Cause 4: replay ssm-parameter-value-holding-a-parameter-reference-refused step task#2 — PutParameter whose Value contains a {{...}} reference; compare $.message.
6. Cause 5: replay ssm-put-parameter-ec2-image-data-type-on-secure-and-list-types-refused step task#1 — PutParameter with Type=SecureString and DataType=aws:ec2:image; the call must be refused 400 ValidationException, not answered 200 (step task#2 does the same with Type=StringList).
