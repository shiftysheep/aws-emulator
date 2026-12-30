Issue-Source: trace-sweep-divergence
Issue-Trace: backup-gateway-absent-gateway-operations-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-gateway-absent-gateway-operations-refused backup-gateway-put-maintenance-start-time-day-of-week-range backup-gateway-bandwidth-schedule-interval-count-bound
Issue-Shape-Id: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Key: backup-gateway|GetGateway|4xx->4xx|$.ErrorCode
Issue-Key: backup-gateway|GetGateway|4xx->4xx|$.Message
Issue-Key: backup-gateway|GetGateway|4xx->4xx|$.__type
Issue-Key: backup-gateway|UpdateGatewaySoftwareNow|4xx->4xx|$.ErrorCode
Issue-Key: backup-gateway|UpdateGatewaySoftwareNow|4xx->4xx|$.Message
Issue-Key: backup-gateway|UpdateGatewaySoftwareNow|4xx->4xx|$.__type
Issue-Key: backup-gateway|PutBandwidthRateLimitSchedule|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Trace-Services: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# backup-gateway states the wrong refusal for three recorded failures: absent-gateway shape and rejected-value rendering

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGateway

## Description
Three recorded refusals of this service come back with a status AWS also sends, but with an error shape, error code and message AWS does not. This issue bundles THREE causes; all three must be closed before it is submitted.

Cause 1 of 4 numbering note: there are 3 causes. Cause 1 of 3: GetGateway on a well-formed GatewayArn the account holds no gateway under.
  AWS: answers HTTP 400 with __type 'com.amazonaws.backuponpremises#ValidationException', ErrorCode 'InvalidParameter' and Message 'The specified request contains invalid parameters.'. Smithy: ValidationException is one of this service's common errors (digest -> common_errors: InternalServerException, ThrottlingException, ValidationException) with @httpError 400, and its ErrorCode member is documented 'A description of what caused the validation error'; ResourceNotFoundException is declared on GetGateway with @httpError 404. The model does not say WHICH of the two an absent-but-well-formed gateway ARN takes, so this is recorded behavior only: for GetGateway the recording shows AWS refusing the REQUEST as carrying invalid parameters rather than reporting a resource it looked for and missed. The whole Message is fixed text for this error class - it names no member, echoes no ARN, and takes nothing from the request or from state - and the ErrorCode is the fixed token 'InvalidParameter'. Note also that the recorded __type is namespace-qualified ('com.amazonaws.backuponpremises#<Shape>').
  Emulator: answers HTTP 400 with __type 'ResourceNotFoundException' (bare, unqualified), ErrorCode 'GatewayNotFound' and Message 'The specified gateway was not found.' - the one refusal this crate composes for an ARN it holds no record under.
  Why: a client branches on the exception type and on ErrorCode. It is told the gateway is missing rather than that its request was refused, so SDK/user code matching ValidationException never fires, retry-and-create or 'create if absent' logic takes the wrong branch, and an error-type assertion against real AWS fails against the emulator.
  Fix: the absent-record arm of the GetGateway handler - it must take this service's invalid-request-parameters refusal (the ValidationException/InvalidParameter wording the crate already owns, used today only by TestHypervisorConfiguration) instead of the missing-gateway refusal. The sibling steps of the same fixture that exercise the OTHER gateway operations passed, so this is per-operation routing of the condition, not a change to the shared missing-gateway refusal itself. The open issue 20261226T153939Z-backup-gateway-getbandwidthratelimitschedule-error-response asserts the opposite - that GatewayNotFound is the right answer for every operation that acts on a gateway and only the comments are wrong - so it does not cover this and its premise is what the recording contradicts for GetGateway and UpdateGatewaySoftwareNow.
  Traces: backup-gateway-absent-gateway-operations-refused#task#1 (representative); same cluster also backup-gateway-put-maintenance-start-time-day-of-week-range#task#4.

Cause 2 of 3: UpdateGatewaySoftwareNow on a well-formed GatewayArn the account holds no gateway under.
  AWS: same class and same wording as cause 1 - HTTP 400, __type 'com.amazonaws.backuponpremises#ValidationException', ErrorCode 'InvalidParameter', Message 'The specified request contains invalid parameters.' (all fixed text). Smithy: UpdateGatewaySoftwareNow declares ResourceNotFoundException (@httpError 404) and inherits the service-common ValidationException (@httpError 400); which one an absent gateway takes is recorded behavior only.
  Emulator: HTTP 400, __type 'ResourceNotFoundException', ErrorCode 'GatewayNotFound', Message 'The specified gateway was not found.'.
  Why: same as cause 1 - the caller of a software-update trigger is told a resource is missing instead of that the request was refused, so type-based and code-based branching diverges from AWS.
  Fix: the absent-record arm of the UpdateGatewaySoftwareNow handler, routed to the same invalid-request-parameters refusal as cause 1.
  Traces: backup-gateway-absent-gateway-operations-refused#task#9.

Cause 3 of 3: PutBandwidthRateLimitSchedule with more intervals than the model allows - the boundary ValidationException echoes a COUNT placeholder instead of the rejected value.
  AWS: Smithy: PutBandwidthRateLimitScheduleInput.BandwidthRateLimitIntervals targets BandwidthRateLimitIntervals, @required, @length min 0 max 20. A request carrying more than 20 intervals is refused at HTTP 400 with the standard constraint-violation envelope in the lowercase 'message' field: "1 validation error detected: Value '<the rejected list>' at 'bandwidthRateLimitIntervals' failed to satisfy constraint: Member must have length less than or equal to 20". Fixed text: '1 validation error detected: ', "Value '", "' at '", "' failed to satisfy constraint: ", 'Member must have length less than or equal to '. Variable parts, all taken from the request and the model: the rejected VALUE - every interval the request carried, rendered element by element as BandwidthRateLimitInterval(averageUploadRateLimitInBitsPerSec=<n>, startHourOfDay=<n>, endHourOfDay=<n>, startMinuteOfHour=<n>, endMinuteOfHour=<n>, daysOfWeek=[<n>, ...]) inside a bracketed, comma-separated list - the lowerCamel member path 'bandwidthRateLimitIntervals', and the bound 20 from the model. The recorded response echoes the WHOLE list; no interval of it is elided.
  Emulator: HTTP 400 and the same envelope, clause and bound, but the rejected value is rendered as an item COUNT rather than as the value: the validating walk hands the collection-length check the string '<N> items', so the clause reads "Value '24 items' at 'bandwidthRateLimitIntervals' failed to satisfy constraint: Member must have length less than or equal to 20". A faithful rendering would additionally be clipped, because the same walk stores every echoed value elided to 256 bytes with a '... [<N> bytes]' suffix, and the recorded AWS value is far longer than that.
  Why: the message is the only place a client is told WHAT was refused. A caller that logs or parses it to see which intervals it sent gets a count, so a schedule-builder cannot show the offending schedule back to a user, and any assertion written against the AWS message text fails.
  Fix: the shared constraint-validation walk's rendering of a collection value for a collection-level @length violation (it must render the collection's elements, not their number), and the echo cap that would clip a value AWS echoes whole; this service's refusal-wording seam interpolates whatever value the walk recorded, so it needs no change.
  Traces: backup-gateway-bandwidth-schedule-interval-count-bound#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 90 steps, 86 passed, 4 mismatched, 0 blocked, score 95.6%, emulator_up=true (so nothing here is a bootstrap gap).

Cause 1 - divergence_key service=backup-gateway|GetGateway|status=400->400|keys=$.ErrorCode,$.Message,$.__type, fixture backup-gateway-absent-gateway-operations-refused step task#1 (cluster also covers backup-gateway-put-maintenance-start-time-day-of-week-range#task#4):
  $.__type:    expected 'com.amazonaws.backuponpremises#ValidationException', got 'ResourceNotFoundException'
  $.ErrorCode: expected 'InvalidParameter',                                    got 'GatewayNotFound'
  $.Message:   expected 'The specified request contains invalid parameters.',  got 'The specified gateway was not found.'
  Status 400 on both sides.

Cause 2 - divergence_key service=backup-gateway|UpdateGatewaySoftwareNow|status=400->400|keys=$.ErrorCode,$.Message,$.__type, fixture backup-gateway-absent-gateway-operations-refused step task#9: byte-identical expected/actual triple to cause 1.

The wording the recording asks for already exists in this crate, unused by these two operations: services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:414 (INVALID_PARAMETER = "InvalidParameter") and :418 (INVALID_PARAMETER_MESSAGE = "The specified request contains invalid parameters."), composed by state::invalid_request_parameters. The wording actually sent is state.rs:371 (GATEWAY_NOT_FOUND = "GatewayNotFound") and :376 (GATEWAY_NOT_FOUND_MESSAGE = "The specified gateway was not found."), reached through MissingResource::Gateway. state.rs:357-371 claims GatewayNotFound is the answer of 'every operation of this service that resolves a gateway ARN in order to READ, WRITE or act on the gateway it names' - GetGateway and UpdateGatewaySoftwareNow are exactly such operations, and the recording shows AWS answering them the other way.

Cause 3 - divergence_key service=backup-gateway|PutBandwidthRateLimitSchedule|status=400->400|keys=$.message, fixture backup-gateway-bandwidth-schedule-interval-count-bound step task#1. Status 400 on both sides; only $.message diverges. Expected (recorded, opening of a message that goes on to list every interval sent):
  "1 validation error detected: Value '[BandwidthRateLimitInterval(averageUploadRateLimitInBitsPerSec=102400, startHourOfDay=0, endHourOfDay=0, startMinuteOfHour=0, endMinuteOfHour=59, daysOfWeek=[1]), BandwidthRateLimitInterval(averageUploadRateLimitInBitsPerSec=102400, startHourOfDay=1, endHourOfDay=1, startMinuteOfHour=0, endMinuteOfHour=59, daysOfWeek=[1]), ... ]' at 'bandwidthRateLimitIntervals' failed to satisfy constraint: Member must have length less than or equal to 20"
The emulator cannot produce that value at all: vendor/smithy-schema-server/src/constraints.rs:1309 performs the collection-length check as
  this.check_collection_length(schema, index, &format!("{index} items"));
so the Violation's value is the literal '<N> items' and LengthTrait::check (constraints.rs:229-238) stores that as the echoed value; Violation::message / the service's own clause builder (services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/service.rs:88-144, 220-229) then interpolate it verbatim into the AWS envelope. Independently, constraints.rs:406 caps every echoed value at MAX_ECHOED_VALUE = 256 bytes and constraints.rs:417-427 appends '... [<N> bytes]', which would clip the recorded value even once the elements are rendered.

Model facts used: smithy_query digest + shape on services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/smithy-model/com-amazonaws-backupgateway-backuponpremises-v20210101.json - common_errors = [InternalServerException, ThrottlingException, ValidationException]; ValidationException @httpError 400 with members ErrorCode/Message; ResourceNotFoundException @httpError 404; GetGateway and UpdateGatewaySoftwareNow each declare ResourceNotFoundException; BandwidthRateLimitIntervals @length 0..20.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout; confirm /__admin/health answers 200.
2. Cause 1: replay fixture backup-gateway-absent-gateway-operations-refused, step task#1 - a GetGateway whose GatewayArn satisfies the member's @length 50..180 and the gateway ARN pattern but names no gateway the store holds. Observe HTTP 400 with body __type 'ResourceNotFoundException', ErrorCode 'GatewayNotFound', Message 'The specified gateway was not found.' where the recording has __type 'com.amazonaws.backuponpremises#ValidationException', ErrorCode 'InvalidParameter', Message 'The specified request contains invalid parameters.'. The same divergence reproduces at backup-gateway-put-maintenance-start-time-day-of-week-range#task#4.
3. Cause 2: replay fixture backup-gateway-absent-gateway-operations-refused, step task#9 - UpdateGatewaySoftwareNow with the same kind of unknown GatewayArn. Observe the identical wrong triple. Note that the other steps of this fixture, which call the remaining gateway operations with the same unknown ARN, PASS - so only these two operations are mis-routed.
4. Cause 3: replay fixture backup-gateway-bandwidth-schedule-interval-count-bound, step task#1 - PutBandwidthRateLimitSchedule for an existing gateway carrying more than 20 BandwidthRateLimitIntervals (the fixture sends one per hour of the day). Observe HTTP 400 whose lowercase 'message' reads "1 validation error detected: Value '<N> items' at 'bandwidthRateLimitIntervals' failed to satisfy constraint: Member must have length less than or equal to 20", where the recording echoes the whole rejected list of intervals in place of '<N> items'.
5. Read vendor/smithy-schema-server/src/constraints.rs:1309 for the '{index} items' placeholder and :401-427 for the 256-byte echo cap that would clip a faithful rendering.
6. After fixing, re-replay all three bindings: backup-gateway-absent-gateway-operations-refused#task#1, backup-gateway-absent-gateway-operations-refused#task#9 and backup-gateway-bandwidth-schedule-interval-count-bound#task#1.
