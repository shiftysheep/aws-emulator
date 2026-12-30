Issue-Source: trace-sweep-divergence
Issue-Trace: application-signals-instrumentation-batch-delete-scope-environment-length
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-signals-instrumentation-batch-delete-scope-environment-length application-signals-instrumentation-name-length-bounds application-signals-instrumentation-line-number-lower-bound
Issue-Shape-Id: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Key: application-signals|GetInstrumentationConfiguration|2xx->2xx|$.Configuration.CreatedAt
Issue-Key: application-signals|GetInstrumentationConfiguration|2xx->2xx|$.Configuration.ExpiresAt
Issue-Key: application-signals|BatchDeleteInstrumentationConfigurations|2xx->2xx|$.SuccessfulDeletions[*].ResourceArn
Issue-Key: application-signals|CreateInstrumentationConfiguration|2xx->2xx|$.CreatedAt
Issue-Key: application-signals|CreateInstrumentationConfiguration|2xx->2xx|$.ExpiresAt
Issue-Key: application-signals|ListInstrumentationConfigurations|2xx->2xx|$.LatestConfigurations[*].CreatedAt
Issue-Key: application-signals|ListInstrumentationConfigurations|2xx->2xx|$.LatestConfigurations[*].ExpiresAt
Issue-Key: application-signals|ListInstrumentationConfigurations|2xx->2xx|$.SyncedAt
Issue-Finder-Service: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Trace-Services: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# application-signals instrumentation-configuration responses emit fractional-epoch timestamps and omit SuccessfulDeletions ResourceArn

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInstrumentationConfiguration

## Description
Seven causes, all application-signals, all on 200-OK responses of the dynamic-instrumentation-configuration operations. Six are the same serialization defect seen on six different response members/operations — Timestamp members are serialized as floating-point epoch seconds carrying sub-second fractional digits instead of the whole-second epoch form AWS emits, so the fixtures' shape assertion on those members fails — and the seventh is an omitted response member on BatchDeleteInstrumentationConfigurations. Seven causes must be closed before submitting.

=== Cause 1 of 7: GetInstrumentationConfiguration emits Configuration.CreatedAt / Configuration.ExpiresAt as fractional epoch seconds ===
AWS: Smithy: GetInstrumentationConfiguration output member Configuration targets InstrumentationConfiguration, whose CreatedAt (required) and ExpiresAt target smithy.api#Timestamp with NO @timestampFormat trait, so the restJson1 default epoch-seconds encoding applies. Recorded behavior only for the exact numeric form: the recordings carry a whole-second epoch number for these members, which is why the fixture asserts their SHAPE rather than their value (the instant itself changes every run and is not a requirement).
Emulator: serializes them with sub-second fractional precision (e.g. $.Configuration.CreatedAt = 1798545524.6751578, $.Configuration.ExpiresAt = 1798631924.6751578), which fails the shape assertion.
Why: a client that round-trips a configuration timestamp — passing a returned CreatedAt/ExpiresAt back as an input Timestamp, keying state on it, or comparing it to an epoch-second clock — gets a value with a different numeric shape from AWS's; strict SDK deserializers and anything treating epoch-seconds as integral truncate or reject it, and the same configuration read twice reports differing sub-second noise.
Fix: the response serializer for InstrumentationConfiguration's Timestamp members (shared epoch-seconds timestamp encoding used by the instrumentation-configuration handlers).
Traces: application-signals-instrumentation-batch-delete-scope-environment-length#task#4 (cluster also covers application-signals-instrumentation-name-length-bounds#task#6).

=== Cause 2 of 7: BatchDeleteInstrumentationConfigurations omits SuccessfulDeletions[].ResourceArn ===
AWS: Smithy: BatchDeleteInstrumentationConfigurations output member SuccessfulDeletions (required) targets BatchDeleteSuccessfulDeletionList of BatchDeleteSuccessfulDeletion {ResourceArn, SignalType, LocationHash}. Recorded behavior: for the deletions performed by this request AWS populates ResourceArn with the deleted configuration's instrumentationConfig ARN. The ARN is built from the request and the emulator's state — partition, region, 12-digit account, the configuration's service name, environment/location path and the 16-hex location hash (the model's InstrumentationConfigurationArn @pattern ^arn:[^:]+:application-signals:[^:]+:[0-9]{12}:instrumentationConfig/.+/[0-9a-f]{16}$) — so the recorded ARN's concrete names and hash are fillers for that template, not requirements.
Emulator: returns the SuccessfulDeletions entry with ResourceArn absent (null/omitted), so the element identifies nothing.
Why: a client cannot tell WHICH configurations a batch delete removed. Reconciliation loops that diff requested ARNs against returned ARNs see every deletion as unconfirmed and either retry deletes or report drift, even though DeletedCount says work was done.
Fix: BatchDeleteInstrumentationConfigurations' handler/state lookup — populate ResourceArn on each successful deletion from the stored configuration's ARN.
Traces: application-signals-instrumentation-batch-delete-scope-environment-length#task#5.

=== Cause 3 of 7: CreateInstrumentationConfiguration emits CreatedAt as fractional epoch seconds ===
AWS: Smithy: CreateInstrumentationConfiguration output member CreatedAt (required) targets smithy.api#Timestamp, no @timestampFormat, restJson1 epoch-seconds default; recorded behavior only for the whole-second numeric form, asserted by shape because the instant varies per run.
Emulator: returns $.CreatedAt = 1798545523.3014498, with sub-second fractional digits.
Why: the create response is the first and often only place a client learns the configuration's creation instant; a non-AWS-shaped number there propagates into every record the client stores.
Fix: same epoch-seconds timestamp encoding in CreateInstrumentationConfiguration's response serializer.
Traces: application-signals-instrumentation-line-number-lower-bound#task#1.

=== Cause 4 of 7: GetInstrumentationConfiguration emits Configuration.CreatedAt as fractional epoch seconds on the read-back path ===
AWS: as Cause 1 — InstrumentationConfiguration.CreatedAt is a plain Timestamp serialized as epoch seconds under restJson1; recorded behavior only for the whole-second form.
Emulator: returns $.Configuration.CreatedAt = 1798545523.3014498 on the configuration read following a create, i.e. the fractional value is also what the emulator persists and replays, not just a one-off formatting slip in create.
Why: create-then-get consistency checks compare the two timestamps against AWS's shape and against each other; a fractional epoch means neither comparison behaves as it does against AWS.
Fix: as Cause 1 — the serializer, and the stored precision behind it, for InstrumentationConfiguration.CreatedAt.
Traces: application-signals-instrumentation-line-number-lower-bound#task#2.

=== Cause 5 of 7: CreateInstrumentationConfiguration emits both CreatedAt and ExpiresAt as fractional epoch seconds ===
AWS: Smithy: CreateInstrumentationConfiguration takes ExpiresAt as an input Timestamp and echoes ExpiresAt plus the required CreatedAt in its output; both are plain Timestamps under restJson1 epoch-seconds. Recorded behavior only: whole-second epoch numbers, shape-asserted. An echoed ExpiresAt must round-trip the instant the request supplied.
Emulator: returns $.CreatedAt = 1798545538.6937075 and $.ExpiresAt = 1798631938.6937075 — the echoed expiry inherits the create call's sub-second remainder, so it is not the value the client sent either.
Why: expiry drives when the emulator should stop serving a configuration; a client that sets an exact expiry and reads back a differently-shaped, fractionally-offset value cannot verify its own request was honoured.
Fix: the same timestamp encoding, plus preserving the request's ExpiresAt rather than deriving it from the create clock.
Traces: application-signals-instrumentation-name-length-bounds#setup#1.

=== Cause 6 of 7: ListInstrumentationConfigurations emits LatestConfigurations[].CreatedAt / .ExpiresAt and SyncedAt as fractional epoch seconds ===
AWS: Smithy: ListInstrumentationConfigurations output has SyncedAt (required Timestamp) alongside LatestConfigurations of InstrumentationConfigurationsWithoutServiceEnv, whose entries carry CreatedAt/ExpiresAt Timestamps; all plain Timestamps, restJson1 epoch-seconds, no @timestampFormat. Recorded behavior only for the whole-second form; the instants are shape-asserted.
Emulator: returns $.LatestConfigurations[0].CreatedAt = 1798545538.6937075, $.LatestConfigurations[0].ExpiresAt = 1798631938.6937075 and $.SyncedAt = 1798545538.7120283.
Why: SyncedAt is the member agents feed back as the next poll's SyncedAt input to decide whether configurations Changed; a fractional epoch sent back on the next request shifts the comparison boundary, so polling clients can see spurious or missed change signals.
Fix: the same epoch-seconds encoding applied to the list response, including nested configuration entries and the page-level SyncedAt.
Traces: application-signals-instrumentation-name-length-bounds#task#2.

=== Cause 7 of 7: ListInstrumentationConfigurations emits SyncedAt alone as a fractional epoch second on a repeat poll ===
AWS: as Cause 6 — SyncedAt is a required plain Timestamp serialized as epoch seconds; recorded behavior only for the whole-second form.
Emulator: returns $.SyncedAt = 1798545538.7198877 on the follow-up poll, confirming every sync stamp the emulator mints carries sub-second precision.
Why: same polling impact as Cause 6, reached on the steady-state path a real agent spends all its time on.
Fix: as Cause 6.
Traces: application-signals-instrumentation-name-length-bounds#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (26 fixtures, 151 steps, 19 mismatched, score 87.4%). Every cause below returned HTTP 200 where 200 was expected; the divergence is in the response body. `<shaped-not-asserted>` is the fixture's shape assertion on a member whose recorded instant varies per run.

Cause 1 — GetInstrumentationConfiguration, fixture application-signals-instrumentation-batch-delete-scope-environment-length step task#4 (affected also: application-signals-instrumentation-name-length-bounds#task#6):
  $.Configuration.CreatedAt: expected '<shaped-not-asserted>', got 1798545524.6751578
  $.Configuration.ExpiresAt: expected '<shaped-not-asserted>', got 1798631924.6751578

Cause 2 — BatchDeleteInstrumentationConfigurations, fixture application-signals-instrumentation-batch-delete-scope-environment-length step task#5:
  $.SuccessfulDeletions[0].ResourceArn: missing — expected an instrumentationConfig ARN of the form arn:aws:application-signals:<region>:<account>:instrumentationConfig/<service>/<location-path>/<16-hex location hash> (recorded instance: arn:aws:application-signals:us-west-2:000000000000:instrumentationConfig/sim2real-probe-asig-bdi-32a9ff3f/sim2real-probe-asig-bdi-32a9ff3f-eee...eee/SNAPSHOT/f216cf37a1f60aa6), got None

Cause 3 — CreateInstrumentationConfiguration, fixture application-signals-instrumentation-line-number-lower-bound step task#1:
  $.CreatedAt: expected '<shaped-not-asserted>', got 1798545523.3014498

Cause 4 — GetInstrumentationConfiguration, fixture application-signals-instrumentation-line-number-lower-bound step task#2:
  $.Configuration.CreatedAt: expected '<shaped-not-asserted>', got 1798545523.3014498

Cause 5 — CreateInstrumentationConfiguration, fixture application-signals-instrumentation-name-length-bounds step setup#1:
  $.CreatedAt: expected '<shaped-not-asserted>', got 1798545538.6937075
  $.ExpiresAt: expected '<shaped-not-asserted>', got 1798631938.6937075

Cause 6 — ListInstrumentationConfigurations, fixture application-signals-instrumentation-name-length-bounds step task#2:
  $.LatestConfigurations[0].CreatedAt: expected '<shaped-not-asserted>', got 1798545538.6937075
  $.LatestConfigurations[0].ExpiresAt: expected '<shaped-not-asserted>', got 1798631938.6937075
  $.SyncedAt: expected '<shaped-not-asserted>', got 1798545538.7120283

Cause 7 — ListInstrumentationConfigurations, fixture application-signals-instrumentation-name-length-bounds step task#3:
  $.SyncedAt: expected '<shaped-not-asserted>', got 1798545538.7198877

Model grounding (smithy_query on services/service-com-amazonaws-applicationsignals-applicationsignals/smithy-model/com-amazonaws-applicationsignals-applicationsignals.json): protocol restJson1 (epoch-seconds is the default timestamp encoding); InstrumentationConfiguration.CreatedAt (required) and .ExpiresAt target smithy.api#Timestamp with no @timestampFormat; ListInstrumentationConfigurations output SyncedAt is a required Timestamp and LatestConfigurations is a list of configurations carrying the same Timestamp members; BatchDeleteSuccessfulDeletion has members ResourceArn/SignalType/LocationHash; InstrumentationConfigurationArn @pattern ^arn:[^:]+:application-signals:[^:]+:[0-9]{12}:instrumentationConfig/.+/[0-9a-f]{16}$. The concrete epoch values and ARN above are this run's / the recording's fillers, not requirements.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus); all seven causes reproduce as 200-vs-200 body mismatches.
3. Per cause, individually:
   a. CreateInstrumentationConfiguration with a valid Service/Environment/InstrumentationType/SignalType/Location/CaptureConfiguration and an explicit ExpiresAt -> inspect $.CreatedAt and $.ExpiresAt: they carry sub-second fractional digits instead of AWS's whole-second epoch form, and ExpiresAt does not round-trip the supplied instant. Fixtures application-signals-instrumentation-line-number-lower-bound#task#1 and application-signals-instrumentation-name-length-bounds#setup#1.
   b. GetInstrumentationConfiguration for that configuration -> $.Configuration.CreatedAt and $.Configuration.ExpiresAt show the same fractional epoch seconds. Fixtures application-signals-instrumentation-line-number-lower-bound#task#2 and application-signals-instrumentation-batch-delete-scope-environment-length#task#4.
   c. ListInstrumentationConfigurations for the same Service/Environment/InstrumentationType -> $.SyncedAt and $.LatestConfigurations[0].CreatedAt/.ExpiresAt show fractional epoch seconds; poll a second time and $.SyncedAt is fractional again. Fixture application-signals-instrumentation-name-length-bounds, steps task#2 and task#3.
   d. BatchDeleteInstrumentationConfigurations against that configuration -> $.SuccessfulDeletions[0].ResourceArn is absent where AWS returns the deleted configuration's instrumentationConfig ARN. Fixture application-signals-instrumentation-batch-delete-scope-environment-length#task#5.
