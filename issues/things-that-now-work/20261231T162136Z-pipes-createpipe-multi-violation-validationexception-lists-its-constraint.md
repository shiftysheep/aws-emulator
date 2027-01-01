Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-create-pipe-msk-client-certificate-secret-arn-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-create-pipe-msk-client-certificate-secret-arn-pattern pipes-create-pipe-msk-consumer-group-id-pattern pipes-create-pipe-role-arn-length-bounds pipes-create-pipe-tag-value-length-bound pipes-create-pipe-top-level-violation-hides-target-parameter-violation pipes-event-bus-target-endpoint-id-length-bounds
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|CreatePipe|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: c2e70f74137ffd917016caf769c040137e5c7b3d

# pipes: CreatePipe multi-violation ValidationException lists its constraint messages in the wrong order

> _Note: this issue was identified against the code base at commit `c2e70f74137ffd917016caf769c040137e5c7b3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One root cause: when a single CreatePipe request violates MORE THAN ONE modeled constraint, the emulator refuses it with the right status and error code but emits the aggregated constraint-engine messages in a different ORDER than AWS, so the message sentence a client reads (and any client that matches on it) differs from the real service.

Cause 1 of 1: CreatePipe's aggregated ValidationException message orders the per-violation sub-messages differently from AWS.
AWS: Smithy com.amazonaws.pipes#CreatePipe models ValidationException (errorKind client, httpError 400, members message + fieldList). When several constraints on one request body fail, the pipes constraint engine returns ONE 400 ValidationException whose `message` is the bracketed, comma-separated list of every violation it found, in the engine's own deterministic evaluation order: the structural/union verdict for a member precedes the scalar range verdict reached further down the body. For the recorded class of request — an MSK source whose Credentials union (com.amazonaws.pipes#MSKAccessCredentials, a 2-member union: SaslScram512Auth and ClientCertificateTlsAuth, both targeting SecretManagerArn with @length min 1 max 1600 and @pattern "^(^arn:aws([a-z]|\\-)*:secretsmanager:...:secret:.+)$") carries a value that satisfies neither alternative, together with a numeric member below its @range minimum (PipeSourceManagedStreamingKafkaParameters.BatchSize targets LimitMax10000, @range min 1 max 10000) — AWS answers HTTP 400 with the message `[instance failed to match exactly one schema (matched 0 out of 2), numeric instance is lower than the required minimum (minimum: 1, found: 0)]`. Fixed text of that template: the enclosing `[` `]`, the `, ` separator, the sentence `instance failed to match exactly one schema (matched N out of M)` and the sentence `numeric instance is lower than the required minimum (minimum: X, found: Y)`; the variable parts are the union's matched/alternative counts and the minimum/found numbers, all taken from the request and the member's modeled constraints. The ORDER of the sentences is part of the template, not a per-run value: the union verdict comes first.
Emulator: returns HTTP 400 (correct) with the two sentences swapped — `[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 2)]`. Status, __type and errortype all match; only $.message diverges, as `value_mismatch`. The same inverted ordering reproduces across six steps in six distinct fixtures (MSK client-certificate secret ARN pattern, MSK consumer-group-id pattern, RoleArn length bounds, tag value length bound, top-level-violation-hides-target-parameter-violation, event-bus target EndpointId length bounds), i.e. it is systematic in how violations are collected, not specific to one member.
Why: a client that logs, asserts on, or parses the ValidationException message sentence — including the common pattern of reading the FIRST listed violation as the primary cause — is told the wrong primary cause, and snapshot/contract tests written against the real service's message fail against the emulator even though the request was refused for the same reasons. The 'top-level violation hides target-parameter violation' fixture shows the ordering is exactly what distinguishes which violation AWS surfaces first.
Fix: CreatePipe's input validation — specifically the step that collects per-member constraint verdicts and joins them into the ValidationException `message`. The verdicts must be accumulated in the model's body-traversal order (structural/union verdict for a member before scalar range verdicts reached later) rather than sorted by violation kind or appended as the checks happen to run, so the joined sentence list matches AWS's.
Traces: pipes-create-pipe-msk-client-certificate-secret-arn-pattern#task#2 (representative); also pipes-create-pipe-msk-consumer-group-id-pattern#task#3, pipes-create-pipe-role-arn-length-bounds#task#3, pipes-create-pipe-tag-value-length-bound#task#8, pipes-create-pipe-top-level-violation-hides-target-parameter-violation#task#1, pipes-event-bus-target-endpoint-id-length-bounds#task#4 — all one cluster, divergence_key service=pipes|CreatePipe|status=400->400|keys=$.message.

Related but NOT covering this: open issue 20261229T133014Z-pipes-createpipe-accepts-inputs-that-violate-modeled-pattern.md covers CreatePipe accepting inputs it should refuse at all (400->200); here the refusal happens and only its message ordering is wrong, and that issue does not carry this fixture step's replay key.

## Evidence
Fixture pipes-create-pipe-msk-client-certificate-secret-arn-pattern, step task#2: expected HTTP 400 with $.message '[instance failed to match exactly one schema (matched 0 out of 2), numeric instance is lower than the required minimum (minimum: 1, found: 0)]'; got HTTP 400 with $.message '[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 2)]'. Verdict mismatch on $.message only (status, __type and x-amzn-errortype all agree). Cluster divergence_key service=pipes|CreatePipe|status=400->400|keys=$.message, affected_count 6: pipes-create-pipe-msk-client-certificate-secret-arn-pattern#task#2, pipes-create-pipe-msk-consumer-group-id-pattern#task#3, pipes-create-pipe-role-arn-length-bounds#task#3, pipes-create-pipe-tag-value-length-bound#task#8, pipes-create-pipe-top-level-violation-hides-target-parameter-violation#task#1, pipes-event-bus-target-endpoint-id-length-bounds#task#4. Model basis: com.amazonaws.pipes#MSKAccessCredentials is a 2-member union (hence 'matched 0 out of 2'); PipeSourceManagedStreamingKafkaParameters.BatchSize has @range min 1 max 10000 (hence 'minimum: 1, found: 0').

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call CreatePipe with a request that violates two constraints at once: an MSK SourceParameters block whose Credentials union member value does not satisfy SecretManagerArn's @pattern/@length (so the 2-member union matches 0 alternatives) AND whose BatchSize is 0 (below @range min 1).
3. Observe HTTP 400 ValidationException (correct) but with message '[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 2)]' instead of AWS's '[instance failed to match exactly one schema (matched 0 out of 2), numeric instance is lower than the required minimum (minimum: 1, found: 0)]'.
4. Re-replay fixture pipes-create-pipe-msk-client-certificate-secret-arn-pattern step task#2, plus the other five steps in the cluster listed under Traces, to confirm the ordering now matches.
