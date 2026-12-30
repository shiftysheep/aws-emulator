Issue-Source: trace-sweep-divergence
Issue-Trace: iot-delete-command-execution-id-and-target-length-edges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-delete-command-execution-id-and-target-length-edges iot-topic-rule-destination-http-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|DeleteCommandExecution|2xx->4xx|$
Issue-Key: iot|DeleteCommandExecution|2xx->4xx|status
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|$.message
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|status
Issue-Key: iot|GetTopicRuleDestination|2xx->2xx|$.topicRuleDestination.statusReason
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 985309eede359e5ed3ff3a2b1e79abe95677c76e

# iot: 3 net-new wire divergences — DeleteCommandExecution refuses every request with 403 AccessDeniedException instead of deleting or validating, and GetTopicRuleDestination serves an emulator-authored statusReason

> _Note: this issue was identified against the code base at commit `985309eede359e5ed3ff3a2b1e79abe95677c76e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCommandExecution

## Description
Three net-new causes replayed from the wire corpus, all on the iot service. Each must be closed before this issue is done.

Cause 1 of 3: DeleteCommandExecution answers 403 AccessDeniedException for a well-formed, authorized delete instead of 200 (fixture iot-delete-command-execution-id-and-target-length-edges, step task#1).
AWS: Smithy: DeleteCommandExecution DELETE /command-executions/{executionId}, http code 200, output DeleteCommandExecutionResponse with no members (an empty JSON body {}); input executionId is an @httpLabel targeting CommandExecutionId (@length 1..64, @pattern ^[a-zA-Z0-9_-]+$) and targetArn is a required @httpQuery('targetArn') (@length 0..2048). The ONLY modeled errors are ConflictException (409), InternalServerException (500), ThrottlingException (400) and ValidationException (400) — AccessDeniedException is not a member of this operation's error set at all, and there is no not-found error, so a targetArn/executionId pair the account does not hold is not refused by this operation. The recorded response is 200 with body {}.
Emulator: every call answers HTTP 403 with the body {"__type": "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/", "Message": "targetArn not found in account"}. Three things diverge: the status (403 vs 200), the error class (an unmodeled AccessDeniedException used to report what is really a resource-resolution outcome), and the envelope itself — iot is a REST-JSON service, so the Coral-style {"__type": "<Error>:http://internal.amazon.com/coral/com.amazon.coral.service/", "Message": ...} shape is not how this service serializes errors. The message 'targetArn not found in account' is wholly emulator-authored: it is not AWS text for any modeled error of this operation. The specific execution id and target ARN in the recording are request-derived values, not part of the requirement.
Why: the operation is unusable. A client deleting a command execution gets an authorization failure for a request IAM allowed, which sends the user hunting a policy problem that does not exist; retry/err-handling code branching on the modeled error set (Conflict/Throttling/Validation) never sees AccessDeniedException and falls through to a hard failure, and the Coral envelope means SDKs cannot even map the error to a modeled shape.
Fix: the DeleteCommandExecution handler in the iot service — its target/execution resolution must not reject a delete as AccessDenied (the success path must settle 200 with an empty body), and its error path must serialize REST-JSON errors from this operation's modeled error set rather than a Coral __type/Message envelope.
Traces: iot-delete-command-execution-id-and-target-length-edges#task#1.

Cause 2 of 3: an over-long executionId is not validated — the same 403 AccessDeniedException preempts the ValidationException (fixture iot-delete-command-execution-id-and-target-length-edges, step task#2).
AWS: executionId targets CommandExecutionId with @length min 1 max 64 (Smithy, as above); a value longer than 64 is refused with 400 ValidationException (Smithy: ValidationException, errorKind client, httpError 400, member message) carrying the x-amzn-errortype header for that shape. The recorded message is AWS's standard constraint text: fixed text "1 validation error detected: Value '" + <the rejected value, from the request> + "' at '" + <the member name, 'executionId'> + "' failed to satisfy constraint: Member must have length less than or equal to 64". Only the quoted value and the member name are request-derived; the rest of the sentence, including the limit 64 taken from the model, is fixed.
Emulator: the request is answered 403 with x-amzn-errortype 'AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/' and message 'targetArn not found in account' — input validation never runs, because the target-resolution refusal of cause 1 happens first. Expected status 400, actual 403; expected the constraint message above, actual the emulator-authored 'targetArn not found in account'.
Why: a client cannot distinguish a malformed request from an authorization problem. Validation must precede resource resolution, so an SDK or a user fixing a too-long id gets no indication which field is wrong, and nothing tells them the 64-character bound exists.
Fix: the DeleteCommandExecution input validation in the iot service — the @length/@pattern constraints on the executionId label (and the @length bound on targetArn) must be enforced before any target lookup, and must emit 400 ValidationException with AWS's '1 validation error detected: ...' wording and the matching x-amzn-errortype header.
Traces: iot-delete-command-execution-id-and-target-length-edges#task#2.

Cause 3 of 3: GetTopicRuleDestination reports an emulator-authored statusReason for an unconfirmed HTTP destination (fixture iot-topic-rule-destination-http-lifecycle, step task#2).
AWS: Smithy: GetTopicRuleDestination GET /destinations/{arn+}, output topicRuleDestination: TopicRuleDestination, whose statusReason is a String documented as 'Additional details or reason why the topic rule destination is in the current status' and whose status enum documents IN_PROGRESS as 'created but has not been confirmed'. The model does not fix the text, so: recorded behavior only — the recording's statusReason for a freshly created, unconfirmed HTTP destination is of a different shape from what the emulator serves, which is why the fixture's shape assertion on $.topicRuleDestination.statusReason fails rather than passing as an unasserted value. The status (IN_PROGRESS) and the rest of the destination matched; only statusReason diverged.
Emulator: it serves the free-form sentence 'Awaiting confirmation. Confirmation message sent on <ISO-8601 timestamp with milliseconds>; no response received from the endpoint.' Hypothesis: the handler synthesizes this prose from the destination's creation time rather than reproducing the service's own statusReason for an unconfirmed destination. The timestamp itself is a per-run clock value and is NOT the requirement; the requirement is the shape/wording of the sentence the service reports for the IN_PROGRESS status.
Why: statusReason is the field a client reads to explain why a destination is still IN_PROGRESS; prose the service never emits breaks operators and tooling that surface or match on it, and asserting it against recorded AWS output fails. It also advertises that a confirmation message was sent when, per open issue 20261029T175031Z-iot-cfn-deployed-aws-iot-topicrule-is-not.md (cause 3), the emulator never delivers a DestinationConfirmation to the confirmationUrl at all — that open issue describes the missing callback but does not carry this fixture step's replay key, so this divergence is filed with it named.
Fix: the GetTopicRuleDestination response projection in the iot service (the topic-rule-destination state and its serializer in the iot crate) must report the service's statusReason for each status instead of composing an emulator-authored sentence around the record's timestamp.
Traces: iot-topic-rule-destination-http-lifecycle#task#2.

## Evidence
Cause 1 — fixture iot-delete-command-execution-id-and-target-length-edges, step task#1, operation DeleteCommandExecution:
  expected: HTTP 200, body {}
  actual:   HTTP 403, body {"__type": "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/", "Message": "targetArn not found in account"}
  replay detail: status: expected 200, got 403 | $: value_mismatch (expected {}, got the AccessDeniedException body above)

Cause 2 — fixture iot-delete-command-execution-id-and-target-length-edges, step task#2, operation DeleteCommandExecution (executionId longer than 64 characters):
  expected: HTTP 400, $.message == "1 validation error detected: Value '<rejected executionId>' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64" (fixed text apart from the quoted value and the member name), with a ValidationException x-amzn-errortype header
  actual:   HTTP 403, $.message == 'targetArn not found in account', x-amzn-errortype == 'AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/'
  replay detail: status: expected 400, got 403; $.message value_mismatch; $headers.x-amzn-errortype shape_mismatch

Cause 3 — fixture iot-topic-rule-destination-http-lifecycle, step task#2, operation GetTopicRuleDestination:
  expected: HTTP 200 with $.topicRuleDestination.statusReason of the recorded shape for an unconfirmed (IN_PROGRESS) HTTP destination
  actual:   HTTP 200 with $.topicRuleDestination.statusReason == 'Awaiting confirmation. Confirmation message sent on <ISO-8601 ts>; no response received from the endpoint.' — value_mismatch against the recorded shape (the embedded timestamp is a per-run value and not itself the divergence)

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it, and replay the simparity-wire-aws-v1 corpus (fixtures iot-delete-command-execution-id-and-target-length-edges and iot-topic-rule-destination-http-lifecycle).
2. Cause 1: create a command and start a command execution against a thing target, then call iot DELETE /command-executions/{executionId}?targetArn=<thing arn> with a valid executionId (1..64 chars, ^[a-zA-Z0-9_-]+$) -> expect 200 with body {}; observe 403 AccessDeniedException 'targetArn not found in account' in a Coral __type/Message envelope.
3. Cause 2: repeat the same DELETE with an executionId longer than 64 characters -> expect 400 ValidationException "1 validation error detected: Value '<value>' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64"; observe the same 403 AccessDeniedException, i.e. validation never runs.
4. Cause 3: call iot CreateTopicRuleDestination with an httpUrlConfiguration.confirmationUrl, then GET /destinations/{arn} -> inspect topicRuleDestination.statusReason while status is IN_PROGRESS; observe the emulator-authored sentence 'Awaiting confirmation. Confirmation message sent on <ts>; no response received from the endpoint.' instead of the service's statusReason for that status.
