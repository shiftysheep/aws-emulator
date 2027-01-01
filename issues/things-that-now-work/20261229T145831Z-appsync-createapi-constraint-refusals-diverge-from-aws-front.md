Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-create-api-log-level-outside-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-create-api-log-level-outside-enum appsync-create-event-api-lambda-authorizer-ttl-range
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateApi|4xx->4xx|$.message
Issue-Key: appsync|CreateApi|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 1884acb5f5d211115ddaf5310e25740ed959633a

# appsync CreateApi constraint refusals diverge from AWS front-door validation sentences

> _Note: this issue was identified against the code base at commit `1884acb5f5d211115ddaf5310e25740ed959633a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
Two independent net-new appsync defects in how CreateApi refuses a request that violates a MODELED input constraint on eventConfig. Neither is stub-blocked and neither is marked OWNED by an open issue in the replay report. Both are service=appsync and BOTH must be closed before this issue is submitted. They share one fault: the emulator does not reproduce AWS's front-door constraint refusal for CreateApi — one gets the constraint sentence's variable part wrong, the other does not produce the constraint sentence (or its error class) at all.

Cause 1 of 2: the enum-constraint sentence for eventConfig.logConfig.logLevel lists the allowed enum values in the wrong order. Fixture appsync-create-api-log-level-outside-enum, step task#2.
AWS: Smithy: CreateApi input EventConfig$logConfig : EventLogConfig; EventLogConfig$logLevel is @required and targets the enum EventLogLevel. A CreateApi carrying a logLevel outside that enum is refused by the front door's input validation with HTTP 400 and the standard constraint sentence "1 validation error detected: Value at 'eventConfig.logConfig.logLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ERROR, INFO, DEBUG, NONE]". Fixed text: "<n> validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<allowed values>]". The variable parts taken from the request are the error count and the member path; the bracketed value list is fixed for the shape and AWS emits it in its own canonical order ALL, ERROR, INFO, DEBUG, NONE — which is NOT the order the on-disk model declares the enum in (NONE, ERROR, ALL, INFO, DEBUG). Recorded behavior establishes the ordering.
Emulator: answers the right status (400) and the right sentence skeleton and member path, but renders the value list in the model's declaration order: got "1 validation error detected: Value at 'eventConfig.logConfig.logLevel' failed to satisfy constraint: Member must satisfy enum value set: [NONE, ERROR, ALL, INFO, DEBUG]".
Why: this sentence is the only machine-readable statement of which member was wrong and what it accepts. A client that matches the refusal text exactly (error-mapping tables, SDK/CLI regression assertions, log and alarm matchers, IaC wrappers that surface the service sentence to a user) matches nothing against the emulator, and anything that PARSES the bracketed list to offer the valid choices presents them in an order AWS never emits, so a diff of emulator output against a recorded AWS response never converges.
Fix: the enum-constraint message builder in the appsync input-validation layer that renders CreateApi/UpdateApi eventConfig violations — the allowed-value list must come from AWS's canonical order for the enum, not from the Smithy model's member declaration order.
Traces: appsync-create-api-log-level-outside-enum#task#2.

Cause 2 of 2: a lambdaAuthorizerConfig.authorizerResultTtlInSeconds below the modeled range is refused with a hand-written service message and the wrong error class, instead of AWS's range-constraint sentence. Fixture appsync-create-event-api-lambda-authorizer-ttl-range, steps task#3 and task#4.
AWS: Smithy: EventConfig$authProviders : AuthProviders (list, @required); an AWS_LAMBDA provider carries lambdaAuthorizerConfig : LambdaAuthorizerConfig, whose authorizerResultTtlInSeconds targets TTL — an integer with @range min 0, max 3600 and @default 0 (doc: "The maximum value is one hour (3600 seconds)"). A value outside that range never reaches the operation: the front door refuses it with HTTP 400 and the standard range sentence "1 validation error detected: Value at 'eventConfig.authProviders.1.member.lambdaAuthorizerConfig.authorizerResultTtlInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 0", with an x-amzn-errortype that is NOT the operation's modeled BadRequestException (the recording asserts the error shape, and the sentence is the protocol validation layer's, i.e. ValidationException). Fixed text: "<n> validation error detected: Value at '<member path>' failed to satisfy constraint: Member must have value greater than or equal to <min>"; the variable parts are the error count, the fully qualified member path built from the request (note the list index and the '.member.' segment for the list element) and the range bound from the model.
Emulator: answers 400 but with the message 'Authorizer result TTL cannot be < 0' — a sentence of the emulator's own invention that names no member path, no index and no bound — and sets x-amzn-errortype: BadRequestException, a modeled operation error, where AWS answers the protocol-level validation error.
Why: a client cannot tell from the emulator's answer WHICH auth provider in the list was wrong (AWS states the index and the full member path) nor what bound it violated, so validation feedback that AWS makes actionable becomes opaque; and because the error class is a service-specific BadRequestException rather than the generic input-shape violation, client retry/report logic that separates "my request was malformed" from "the service rejected my configuration" takes the wrong branch. Open issue 20261229T122032Z-appsync-8-net-new-causes-event-api-auth covers (its Cause 2) only the MISSING-required-member case for eventConfig; it carries neither of these fixtures' replay keys and says nothing about range-constraint refusals on authorizerResultTtlInSeconds.
Fix: the appsync CreateApi (and UpdateApi, which validates the same EventConfig) input-validation layer — @range violations on modeled members must be raised by the generated constraint validator as the protocol validation error with AWS's range sentence and fully qualified member path, before the handler's own semantic checks get a chance to emit a bespoke BadRequestException.
Traces: appsync-create-event-api-lambda-authorizer-ttl-range#task#3, appsync-create-event-api-lambda-authorizer-ttl-range#task#4.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against this checkout: 183 fixtures replayed, 1521/1551 steps passed (98.1%), 20 mismatched, 10 divergence clusters. Eight clusters are marked owned_by an open appsync/iam issue and skipped; the two below carry owned_by: [] and stub_path: "" — they are net-new.

Cause 1 — cluster service=appsync|CreateApi|status=400->400|keys=$.message, fixture appsync-create-api-log-level-outside-enum step task#2 (affected_count 1), verdict mismatch, expected_status 400, actual_status 400:
  $.message: value_mismatch
    expected "1 validation error detected: Value at 'eventConfig.logConfig.logLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ERROR, INFO, DEBUG, NONE]"
    got      "1 validation error detected: Value at 'eventConfig.logConfig.logLevel' failed to satisfy constraint: Member must satisfy enum value set: [NONE, ERROR, ALL, INFO, DEBUG]"
  The status, the member path and every other word of the sentence agree; only the ordering of the bracketed enum value set differs.
  Model evidence (smithy_query shape=EventLogLevel on services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/smithy-model/com-amazonaws-appsync-awsdeepdishcontrolplaneservice.json): type enum, values ["NONE", "ERROR", "ALL", "INFO", "DEBUG"] — i.e. the emulator is echoing declaration order, and AWS's recorded order is ALL, ERROR, INFO, DEBUG, NONE. smithy_query shape=EventLogConfig: logLevel target EventLogLevel, required true.

Cause 2 — cluster service=appsync|CreateApi|status=400->400|keys=$.message,$headers.x-amzn-errortype, fixture appsync-create-event-api-lambda-authorizer-ttl-range step task#3 (affected: task#3, task#4; affected_count 2), verdict mismatch, expected_status 400, actual_status 400:
  $.message: value_mismatch
    expected "1 validation error detected: Value at 'eventConfig.authProviders.1.member.lambdaAuthorizerConfig.authorizerResultTtlInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 0"
    got      'Authorizer result TTL cannot be < 0'
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')
  Model evidence (smithy_query shape=LambdaAuthorizerConfig,TTL): authorizerResultTtlInSeconds target TTL, default 0, range {min: 0, max: 3600}; TTL is an integer with range {min: 0, max: 3600}. smithy_query shape=EventConfig: authProviders target AuthProviders (list), required true — hence the 'authProviders.1.member....' path segment AWS emits for the second list element.

## Steps to Reproduce
0. Build and boot the emulator from this checkout and replay wire corpus simparity-wire-aws-v1. Both fixtures named below must pass before this issue is closed: appsync-create-api-log-level-outside-enum (step task#2) and appsync-create-event-api-lambda-authorizer-ttl-range (steps task#3 and task#4).
1. Cause 1: call CreateApi (POST /v2/apis) with a well-formed name and an eventConfig whose logConfig.logLevel is a string outside EventLogLevel (e.g. 'VERBOSE'), with client-side parameter validation disabled so the value reaches the wire. Expect HTTP 400 and message exactly "1 validation error detected: Value at 'eventConfig.logConfig.logLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ERROR, INFO, DEBUG, NONE]". The emulator emits the same sentence with the list as [NONE, ERROR, ALL, INFO, DEBUG]. Confirm each of ALL/ERROR/INFO/DEBUG/NONE is still accepted, and that the refusal creates nothing (ListApis shows no API of that name).
2. Cause 2: call CreateApi with an eventConfig whose authProviders has two entries, the SECOND being {authType: AWS_LAMBDA, lambdaAuthorizerConfig: {authorizerUri: <a lambda arn>, authorizerResultTtlInSeconds: -1}}. Expect HTTP 400, an x-amzn-errortype that is the protocol validation error (not the modeled BadRequestException), and message exactly "1 validation error detected: Value at 'eventConfig.authProviders.1.member.lambdaAuthorizerConfig.authorizerResultTtlInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 0". The emulator answers 'Authorizer result TTL cannot be < 0' with x-amzn-errortype: BadRequestException. Repeat with the provider at index 0 and confirm the member path tracks the real list index; repeat with a value above 3600 and confirm the symmetric 'less than or equal to 3600' sentence; confirm 0, 3600 and an omitted value are all accepted.
