Issue-Source: trace-sweep-divergence
Issue-Trace: appflow-cancel-flow-executions-input-bounds
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appflow-cancel-flow-executions-input-bounds appflow-register-connector-description-pattern appflow-register-connector-lambda-arn-pattern
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow|CancelFlowExecutions|4xx->4xx|$.message
Issue-Key: appflow|CancelFlowExecutions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appflow|CancelFlowExecutions|4xx->4xx|status
Issue-Key: appflow|DescribeConnector|4xx->4xx|$.message
Issue-Key: appflow|RegisterConnector|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: 4ed8ea8ad96e4c21b0dfa8bedd9c6b06c3290976

# appflow: 4 causes — error status/code/message divergences on CancelFlowExecutions, DescribeConnector and RegisterConnector

> _Note: this issue was identified against the code base at commit `4ed8ea8ad96e4c21b0dfa8bedd9c6b06c3290976`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelFlowExecutions

## Description
Four AppFlow error paths answer with a status, an x-amzn-errortype or a message that is not what AWS emits. The shared fault is the error path itself: input that AWS coerces or reports as a parse fault is instead reported as a ValidationException by the emulator's own deserializer, and where the status/shape are right the emulator writes its own prose instead of AWS's message template. 4 causes.

Cause 1 of 4: CancelFlowExecutions with a non-string flowName is rejected as a ValidationException instead of being coerced and looked up (404).
AWS: Smithy: CancelFlowExecutions (POST /cancel-flow-executions, restJson1) input flowName @required, target FlowName (@length 0..256, @pattern ^[a-zA-Z0-9][\w!@#.-]+$); modeled errors ResourceNotFoundException (httpError 404, "The resource specified in the request ... is not found.") and ValidationException (httpError 400). Recorded behavior only for the handling of a JSON-number flowName: AWS accepts the scalar, coerces it to its string form, and proceeds to the flow lookup, which misses — it answers 404 with x-amzn-errortype naming the not-found shape (ResourceNotFoundException) and the message whose FIXED text is "No Flow Definition with flow name found: " followed by the flow name as the single VARIABLE part, taken verbatim (in string form) from the request's flowName (recorded response: 404, message "No Flow Definition with flow name found: 7" for flowName sent as the JSON number 7). Note AWS does not enforce the @pattern on this path at all — the request lands in the lookup.
Emulator: answers 400 with x-amzn-errortype: ValidationException and the message "expected string, got number" — a deserializer diagnostic, not an AWS error message, and the wrong error class and status entirely.
Why: a client that handles a missing flow (ResourceNotFoundException / 404) as a normal, retriable-after-create outcome sees a 400 ValidationException instead, which SDK retry and error-classification logic treats as a non-retriable malformed request; the flow name is also not recoverable from the message, so "which flow was missing" is lost.
Fix: the appflow CancelFlowExecutions request-deserialization/validation layer — a JSON scalar targeting a string member must be coerced to string rather than refused, so the handler reaches its lookup-miss branch and builds the ResourceNotFoundException message.
Traces: appflow-cancel-flow-executions-input-bounds#task#11.

Cause 2 of 4: CancelFlowExecutions with a body that cannot be parsed into the input shape reports a ValidationException with a deserializer diagnostic instead of AWS's parse-failure error.
AWS: Smithy: CancelFlowExecutions input executionIds targets ExecutionIds, a list (@length 0..100). Recorded behavior only: when the body cannot be parsed into the modeled input shape (here executionIds supplied as a JSON string where a list is modeled), AWS answers 400 with the fixed message "Request can't be parsed" — the message has NO variable parts, it names neither the member nor the offending value — and an x-amzn-errortype that is NOT ValidationException (the recorded errortype shape differs from ValidationException; Hypothesis: the serialization-fault code AWS uses for an unparseable body, e.g. SerializationException).
Emulator: same 400, but x-amzn-errortype: ValidationException and message "expected array start, got string", i.e. its internal parser's text.
Why: a client distinguishing "malformed request body" from "semantically invalid parameters" (different remediation: fix serialization vs fix values) is told the wrong one, and anything matching AWS's fixed "Request can't be parsed" text does not recognise the error.
Fix: the appflow restJson1 request-deserialization error mapping for CancelFlowExecutions — a body-parse failure must surface AWS's parse-failure error code with the fixed message "Request can't be parsed", not be funnelled into ValidationException with the parser's own wording.
Traces: appflow-cancel-flow-executions-input-bounds#task#12.

Cause 3 of 4: DescribeConnector not-found message uses emulator prose instead of AWS's sentence.
AWS: Smithy: DescribeConnector (POST /describe-connector) input connectorType @required, connectorLabel (@length 0..256, @pattern ^[a-zA-Z0-9][\w!@#.-]+$); modeled errors ResourceNotFoundException (httpError 404), ValidationException (400), InternalServerException (500). Recorded behavior only for the text: a connectorLabel no registered custom connector matches is answered 404 / ResourceNotFoundException with the message whose FIXED text is "Connector with label " + " not found." and whose single VARIABLE part is the connectorLabel taken verbatim from the request (recorded: "Connector with label <connectorLabel> not found.", trailing period included).
Emulator: correct 404 and correct error shape, but the message "No connector registered under the label <connectorLabel> exists in this account" — different fixed text, different word order, no trailing period.
Why: the status and code being right makes this silent — a client or test that matches AWS's not-found sentence, or parses the label out of its documented position, does not recognise a legitimately absent connector and reports an unclassified failure.
Fix: the appflow DescribeConnector handler's lookup-miss branch, where the ResourceNotFoundException message is built.
Traces: appflow-register-connector-description-pattern#task#3.

Cause 4 of 4: RegisterConnector @pattern-constraint ValidationException renders the regex anchored and without the trailing remainder clause.
AWS: Smithy: RegisterConnector.connectorProvisioningConfig.lambda.lambdaArn (shape LambdaConnectorProvisioningConfig.lambdaArn) is @required, targets ARN with @length 0..512 and @pattern "^arn:aws:.*:.*:[0-9]+:"; modeled error ValidationException (httpError 400, "The request has invalid or missing parameters."). A value failing the pattern is rejected with the standard constraint-violation message, whose FIXED text is "<n> validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" and whose VARIABLE parts are the error count, the rejected value from the request, the member path, and the pattern. The pattern is rendered in AWS's normalized full-match form: the leading ^ is stripped and, because the modeled pattern is an unanchored prefix, a trailing ".*" is appended — i.e. "arn:aws:.*:.*:[0-9]+:.*" for this member (recorded response: 400, message "1 validation error detected: Value '<lambdaArn>' at 'connectorProvisioningConfig.lambda.lambdaArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:.*:.*:[0-9]+:.*").
Emulator: same 400, same member path and same template, but it interpolates the raw modeled pattern verbatim: "... Member must satisfy regular expression pattern: ^arn:aws:.*:.*:[0-9]+:" — anchor present, remainder clause absent.
Why: a client that asserts on the documented constraint message, or that lifts the pattern out of the message to re-validate input client-side, gets a regex string AWS never sends (and one whose semantics differ: anchored-prefix vs full match), so message equality and pattern round-trips fail even though the request was correctly rejected.
Why this is not already covered: the open issue 20261029T192701Z-appflow-error-message-text-diverges-from-aws-wording.md reports the same anchor defect for CreateConnectorProfile.connectorProfileName and prescribes only stripping ^ and $; this path additionally shows the missing trailing ".*" for an unanchored prefix pattern, and the replay reports this cluster as unowned. The open issue 20261216T192440Z-appflow-registerconnector-stub.md covers RegisterConnector being an unimplemented scaffold, not its constraint-message wording.
Fix: the shared constraint-violation message formatter that renders an @pattern trait into the "Member must satisfy regular expression pattern" clause (used by the appflow RegisterConnector input-validation layer) — it must emit the pattern normalized to AWS's full-match form rather than the raw modeled trait.
Traces: appflow-register-connector-lambda-arn-pattern#task#1 (cluster also covers task#2).

## Evidence
Cause 1 (appflow-cancel-flow-executions-input-bounds#task#11, CancelFlowExecutions): expected status 404, actual 400; $.message expected "No Flow Definition with flow name found: <flowName>", actual "expected string, got number"; $headers.x-amzn-errortype expected the not-found error shape, actual "ValidationException".
Cause 2 (appflow-cancel-flow-executions-input-bounds#task#12, CancelFlowExecutions): status 400 both sides; $.message expected "Request can't be parsed", actual "expected array start, got string"; $headers.x-amzn-errortype shape mismatch, actual "ValidationException".
Cause 3 (appflow-register-connector-description-pattern#task#3, DescribeConnector): status 404 both sides; $.message expected "Connector with label <connectorLabel> not found.", actual "No connector registered under the label <connectorLabel> exists in this account".
Cause 4 (appflow-register-connector-lambda-arn-pattern#task#1 and #task#2, RegisterConnector): status 400 both sides; $.message expected "1 validation error detected: Value '<lambdaArn>' at 'connectorProvisioningConfig.lambda.lambdaArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:.*:.*:[0-9]+:.*", actual "... Member must satisfy regular expression pattern: ^arn:aws:.*:.*:[0-9]+:".
Model basis (services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/smithy-model/com-amazonaws-appflow-sandstoneconfigurationservicelambda.json): CancelFlowExecutions errors ResourceNotFoundException(404)/ValidationException(400), flowName -> FlowName; DescribeConnector errors ResourceNotFoundException(404); RegisterConnector lambdaArn -> ARN @pattern ^arn:aws:.*:.*:[0-9]+: with ValidationException(400).

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: POST /cancel-flow-executions with flowName sent as a JSON number (e.g. 7) and a valid executionIds list. Observe 400 ValidationException "expected string, got number" where AWS coerces the scalar and answers 404 ResourceNotFoundException "No Flow Definition with flow name found: 7". Fixture appflow-cancel-flow-executions-input-bounds, step task#11.
3. Cause 2: POST /cancel-flow-executions with executionIds sent as a JSON string instead of a list. Observe 400 ValidationException "expected array start, got string" where AWS answers 400 with the parse-fault errortype and the fixed message "Request can't be parsed". Fixture appflow-cancel-flow-executions-input-bounds, step task#12.
4. Cause 3: POST /describe-connector with connectorType CUSTOMCONNECTOR and a connectorLabel that is not registered. Observe the 404 message "No connector registered under the label <label> exists in this account" instead of AWS's "Connector with label <label> not found.". Fixture appflow-register-connector-description-pattern, step task#3.
5. Cause 4: POST /register-connector with connectorProvisioningConfig.lambda.lambdaArn set to a plain name rather than an ARN. Observe that the 400 ValidationException quotes the pattern as "^arn:aws:.*:.*:[0-9]+:" where AWS quotes "arn:aws:.*:.*:[0-9]+:.*". Fixture appflow-register-connector-lambda-arn-pattern, steps task#1 and task#2.
