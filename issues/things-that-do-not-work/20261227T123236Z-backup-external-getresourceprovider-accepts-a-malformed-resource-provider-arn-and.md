Issue-Source: trace-sweep-divergence
Issue-Trace: unknown-appliance-and-malformed-provider-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: unknown-appliance-and-malformed-provider-refusals
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external|GetResourceProvider|4xx->4xx|$.Message
Issue-Key: backup-external|GetResourceProvider|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: backup-external|GetResourceProvider|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 24404eff6b9d7f7021b62ac29e478bf65614c1c9

# GetResourceProvider accepts a malformed resource-provider ARN and answers 404 instead of 400 ValidationException

> _Note: this issue was identified against the code base at commit `24404eff6b9d7f7021b62ac29e478bf65614c1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceProvider

## Description
Cause 1 of 1: GetResourceProvider does not validate its `Arn` path label against the modeled ARN constraint before looking the provider up, so a syntactically malformed resource-provider ARN is treated as a well-formed ARN that merely names nothing.

AWS: Smithy model services/service-com-amazonaws-backupexternal-backupexternal/smithy-model/com-amazonaws-backupexternal-backupexternal.json — GetResourceProvider.Arn targets ResourceProviderArn, is @required, @httpLabel on GET /resources/providers/{Arn}, @length max 256 and @pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$. The operation models ValidationException (errorKind client, httpError 400, required member Message, doc "The request contains invalid parameters.") alongside ResourceNotFoundException (404). An ARN value that does not satisfy that pattern is a malformed parameter, not a missing resource, so AWS refuses it at input validation with HTTP 400 and a ValidationException whose Message is the fixed text "Malformed resource ARN." — that message has no variable part; it names neither the offending value nor the member. Recorded behavior confirms it: the fixture step expects status 400 with $.Message == 'Malformed resource ARN.'. A lookup is never reached, so the resource's existence is irrelevant to the refusal.

Emulator: the replay shows status 404 with x-amzn-errortype: ResourceNotFoundException and $.Message == 'Resource provider not found: vcenter/0123456789abcdef' — i.e. the malformed ARN was carried straight into the store lookup and the miss was reported as a not-found resource. (The quoted provider type/id in that message is the value echoed from the request; the fixed text is "Resource provider not found: ". That whole message belongs to the not-found class and should not be produced for this request at all.)

Why: a client cannot tell a bad request from an absent resource. A caller that builds an ARN wrongly (wrong partition, wrong service namespace, missing/short account id, bad provider-type or id segment) is told the provider does not exist instead of that its input is invalid, so it takes the not-found branch: it re-creates a provider that may already exist under the correct ARN, or treats a typo'd ARN as a successful deletion. It also breaks error-class handling — ValidationException is a non-retryable input fault the SDK surfaces as such, while a 404 is commonly a benign "not there yet" in polling and idempotency logic.

Fix: input validation for GetResourceProvider. The `Arn` httpLabel must be checked against the ResourceProviderArn @pattern/@length on the deserialize→validate leg, before crate::state::...::resource_provider() is consulted, and a violation must be answered as ValidationException (400) with Message "Malformed resource ARN.". Note the operation's error channel as scaffolded cannot express that outcome: its #[operation_error] extra_errors lists only ResourceNotFoundException and InternalServerException, so ValidationException has to be admitted to GetResourceProviderErrorModeled (or raised by the shared validation layer) as part of the fix. The same label validation should precede the lookup for every operation of this service that takes a constrained ARN label.

Traces: fixture unknown-appliance-and-malformed-provider-refusals, step task#2 (the sibling unknown-appliance refusal in the same fixture passes, so the gap is specific to the provider-ARN path). Handler: services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_resource_provider.rs lines 179-208 (lookup at line 201, unconditional ResourceNotFoundException at lines 202-206); error channel declared at lines 123-131.

## Evidence
Replay divergence (verdict=mismatch, divergence_key service=backup-external|GetResourceProvider|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status):
  expected: HTTP 400, $.Message = 'Malformed resource ARN.'
  actual:   HTTP 404, x-amzn-errortype = 'ResourceNotFoundException', $.Message = 'Resource provider not found: vcenter/0123456789abcdef'
Detail as reported: "status: expected 400, got 404; $.Message: value_mismatch (expected 'Malformed resource ARN.', got 'Resource provider not found: vcenter/0123456789abcdef'); $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')".
Model evidence: GetResourceProvider.Arn @httpLabel @required, @length max 256, @pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$; errors include ValidationException (400) and ResourceNotFoundException (404).
Code evidence: src/ops/get_resource_provider.rs performs no pattern/length check on input.arn; line 201 goes straight to store.resource_provider(&region, &input.arn) and lines 202-206 return ResourceNotFoundException on any miss. ValidationException is absent from the operation's error enum (lines 123-131).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), trace set simparity-wire-aws-v1.
2. Fixture `unknown-appliance-and-malformed-provider-refusals`, step `task#2` issues GetResourceProvider (GET /resources/providers/{Arn}) with an Arn that violates the ResourceProviderArn pattern.
3. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message 'Resource provider not found: <type>/<id>'.
4. Expected: HTTP 400 ValidationException with Message exactly 'Malformed resource ARN.', with no store lookup performed.
