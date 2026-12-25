Issue-Source: trace-sweep-divergence
Issue-Trace: iot-create-command-length-edges
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-create-command-length-edges iot-create-command-pattern-edges iot-delete-command-id-length-edge iot-delete-command-id-pattern-edge iot-get-command-id-length-edge iot-get-command-id-pattern-edge iot-delete-package-version-name-pattern-edge iot-package-version-delete-name-length-bounds iot-list-commands-page-size-and-parameter-name-edges iot-list-commands-parameter-name-filter-pattern iot-update-command-id-and-display-name-character-rules iot-update-command-id-and-display-name-length-edges iot-update-thing-type-name-length-edge update-audit-suppression-description-length-edge iot-list-attached-policies-page-size-bounds iot-update-domain-configuration-status-enum-refused
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|CreateCommand|4xx->4xx|$.message
Issue-Key: iot|DeleteCommand|4xx->4xx|$.message
Issue-Key: iot|GetCommand|4xx->4xx|$.message
Issue-Key: iot|DeletePackageVersion|4xx->4xx|$.message
Issue-Key: iot|ListCommands|4xx->4xx|$.message
Issue-Key: iot|UpdateCommand|4xx->4xx|$.message
Issue-Key: iot|UpdateThingType|4xx->4xx|$.message
Issue-Key: iot|UpdateAuditSuppression|4xx->4xx|$.message
Issue-Key: iot|ListAttachedPolicies|4xx->4xx|$.message
Issue-Key: iot|UpdateDomainConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: d20d75a97716a8fdab75f33e5fa7bb1db3da4582

# iot Commands package and enum validation messages use the wrong template

> _Note: this issue was identified against the code base at commit `d20d75a97716a8fdab75f33e5fa7bb1db3da4582`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCommand

## Description
TEN distinct net-new causes in the iot validation-message builder, all found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator built from this checkout. In all ten the HTTP status (400) and the error code are already correct and only the message text diverges, but in THREE different ways: a wrong sentence prefix on the IoT Commands operations, a pattern clause printed without the model's anchors, and — the inversion of the sibling bundle 'iot validation messages drop the offending value for string input members' — the offending value quoted for INTEGER @range and ENUM members where AWS redacts it. An error message is a requirement: client regexes and operator surfaces key on its fixed text. ALL TEN must be closed before this issue is submitted. Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

Open issue 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md records the value-dropping formatter defect for three OTHER operations and the enum inversion for RegisterCertificateWithoutCA; it covers none of the ten below, and the replay reports every cluster here as unowned.

=== Cause 1 of 10: CreateCommand uses the "1 validation error detected" prefix where the Commands plane says "Validation error detected", and drops the value ===
AWS: Smithy CreateCommand input commandId (httpLabel) @length min 1 max 64, pattern ^[a-zA-Z0-9_-]+$; the operation models ValidationException at httpError 400. Recorded behavior: the IoT Commands plane's sentence is "Validation error detected: Value '<submitted commandId>' at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64" — fixed text "Validation error detected: Value '" with NO leading error count, then the submitted value, then the member/constraint clause from the model.
Emulator: "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64" — two faults at once: the Coral-style "1 validation error detected" prefix used by the rest of iot instead of the Commands plane's "Validation error detected", and the missing "Value '<submitted commandId>' " clause.
Why: a client branching on the sentence sees neither AWS's prefix nor the rejected id; the Commands plane raises ValidationException (a different error family from the rest of iot) and its wording must follow that family.
Fix: the CreateCommand handler's input validation must use the Commands-plane ValidationException message builder, which emits the uncounted prefix and always quotes the submitted value.
Traces: iot-create-command-length-edges#task#3 (representative; cluster also covers iot-create-command-length-edges#task#4, iot-create-command-pattern-edges#task#3 and iot-create-command-pattern-edges#task#4).

=== Cause 2 of 10: DeleteCommand — same wrong prefix and dropped value ===
AWS: Smithy DeleteCommand input commandId @length max 64; refusal 400 ValidationException with "Validation error detected: Value '<submitted commandId>' at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64".
Emulator: "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: as Cause 1. Filed separately because this operation reaches validation through its own handler.
Fix: DeleteCommand input validation / the Commands-plane message builder.
Traces: iot-delete-command-id-length-edge#task#2 (cluster also covers iot-delete-command-id-pattern-edge#task#1).

=== Cause 3 of 10: GetCommand — same wrong prefix and dropped value ===
AWS: Smithy GetCommand (GET /commands/{commandId}) input commandId @length min 1 max 64; refusal 400 ValidationException with "Validation error detected: Value '<submitted commandId>' at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64".
Emulator: "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: as Cause 1.
Fix: GetCommand input validation / the Commands-plane message builder.
Traces: iot-get-command-id-length-edge#task#1 (cluster also covers iot-get-command-id-pattern-edge#task#1).

=== Cause 4 of 10: DeletePackageVersion prints the @pattern without the model's anchors and drops the value ===
AWS: Smithy DeletePackageVersion input packageName whose @pattern is the ANCHORED expression ^[a-zA-Z0-9-_.]+$; refusal 400 with "1 validation error detected: Value '<submitted packageName>' at 'packageName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9-_.]+$". AWS echoes the modeled pattern string VERBATIM, anchors included.
Emulator: "1 validation error detected: Value at 'packageName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_.]+" — the value clause is dropped AND the pattern is re-rendered with the ^ and $ stripped, so the advertised rule is weaker than the one actually enforced.
Why: the pattern in the message is how a client discovers the naming rule; stripped anchors say a substring match suffices, which is not what the service enforces. (Contrast ListThings, where the model's pattern is itself unanchored and the emulator prints it correctly — so the bug is anchor stripping, not a hardcoded alternative.)
Fix: the @pattern arm of the shared constraint-report formatter must emit the member's modeled pattern string unmodified, and must emit the "Value '<submitted value>' " clause.
Traces: iot-delete-package-version-name-pattern-edge#task#1 (cluster also covers #task#2, iot-package-version-delete-name-length-bounds#task#1 and #task#2).

=== Cause 5 of 10: ListCommands commandParameterName message omits the value ===
AWS: Smithy ListCommands input commandParameterName @length max 192; refusal 400 with "1 validation error detected: Value '<submitted commandParameterName>' at 'commandParameterName' failed to satisfy constraint: Member must have length less than or equal to 192". Note this list operation DOES use the counted prefix, so the prefix is per-operation and must be taken from the recording, not globalised.
Emulator: "1 validation error detected: Value at 'commandParameterName' failed to satisfy constraint: Member must have length less than or equal to 192".
Why: the refused filter value is not recoverable from the error.
Fix: ListCommands input validation / the shared formatter.
Traces: iot-list-commands-page-size-and-parameter-name-edges#task#3 (cluster also covers iot-list-commands-parameter-name-filter-pattern#task#4).

=== Cause 6 of 10: UpdateCommand commandId pattern message omits the value ===
AWS: Smithy UpdateCommand input commandId @pattern ^[a-zA-Z0-9_-]+$; refusal 400 with "1 validation error detected: Value '<submitted commandId>' at 'commandId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+".
Emulator: "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+" — value clause dropped.
Why: as Cause 5.
Fix: UpdateCommand input validation / the shared formatter.
Traces: iot-update-command-id-and-display-name-character-rules#task#2 (cluster also covers #task#4, iot-update-command-id-and-display-name-length-edges#task#2 and #task#4).

=== Cause 7 of 10: UpdateThingType thingTypeName length message omits the value ===
AWS: Smithy UpdateThingType input thingTypeName @length max 128; refusal 400 with "1 validation error detected: Value '<submitted thingTypeName>' at 'thingTypeName' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: "1 validation error detected: Value at 'thingTypeName' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: as Cause 5.
Fix: UpdateThingType input validation / the shared formatter.
Traces: iot-update-thing-type-name-length-edge#task#4.

=== Cause 8 of 10: UpdateAuditSuppression description length message omits the value ===
AWS: Smithy UpdateAuditSuppression input description -> AuditDescription @length min 0 max 1000; refusal 400 InvalidRequestException with "1 validation error detected: Value '<submitted description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000".
Emulator: "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000".
Why: as Cause 5. (The charset half of this member's validation is missing outright — see the sibling bundle 'iot refusals diverge: invalid input accepted, wrong status and error class'.)
Fix: UpdateAuditSuppression input validation / the shared formatter.
Traces: update-audit-suppression-description-length-edge#task#2.

=== Cause 9 of 10: ListAttachedPolicies quotes the pageSize value where AWS redacts it ===
AWS: Smithy ListAttachedPolicies input pageSize -> PageSize, an integer with @range min 1 max 250; refusal HTTP 400. For an INTEGER @range violation AWS does NOT echo the value: the message is the wholly fixed sentence "1 validation error detected: Value at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 250" — no variable part at all.
Emulator: "1 validation error detected: Value '251' at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 250" — it quotes the submitted number where AWS prints nothing ('251' is just this recording's submitted pageSize).
Why: the sentence is a non-match for any client asserting AWS's wording, and it shows that the formatter quotes unconditionally — the opposite error from Causes 1-8, so a fix that simply always quotes makes this cause worse.
Fix: the @range arm of the validation-message builder must emit the bare "Value at '<member>'" form for numeric members; the value clause is for string members only.
Traces: iot-list-attached-policies-page-size-bounds#task#6 (cluster also covers #task#7).

=== Cause 10 of 10: UpdateDomainConfiguration quotes the rejected enum value where AWS redacts it ===
AWS: Smithy UpdateDomainConfiguration input domainConfigurationStatus -> DomainConfigurationStatus, enum [ENABLED, DISABLED]; refusal HTTP 400. For an ENUM violation AWS does NOT echo the value and prints the service's full value set as fixed text: "1 validation error detected: Value at 'domainConfigurationStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]".
Emulator: "1 validation error detected: Value 'PAUSED' at 'domainConfigurationStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]" — the value set is right, the quoted value must not be there ('PAUSED' is this recording's submitted status).
Why: as Cause 9; the enum arm has the same unconditional-quoting bug.
Fix: the enum-constraint arm of the validation-message builder must omit the offending value.
Traces: iot-update-domain-configuration-status-enum-refused#task#1 (cluster also covers #task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures, 1558 steps, 146 mismatched, 44 clusters, score 90.6%. All ten clusters are verdict=mismatch with empty stub_path and empty owned_by. Long identifiers below are each recording's submitted value (variable part); prefixes, member names, limits, patterns and enum sets are the fixed text.

Cause 1 — iot-create-command-length-edges#task#3, CreateCommand, expected 400 / actual 400, key $.message:
  expected "Validation error detected: Value 'sim2real-probe-iot-len-0c0dd4f57e19ce92d2adc13a44673a0e363df53ba0' at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 2 — iot-delete-command-id-length-edge#task#2, DeleteCommand, 400 vs 400:
  expected "Validation error detected: Value 'sim2real-probe-iot-del-u-511769f12afe168f783d6f5c737422760869d070' at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 3 — iot-get-command-id-length-edge#task#1, GetCommand, 400 vs 400:
  expected "Validation error detected: Value 'sim2real-probe-iot-cmd-c299647826199cda11fc3ed721e848fe1472dcbd35' at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 4 — iot-delete-package-version-name-pattern-edge#task#1, DeletePackageVersion, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-pkg-027ff1e2~' at 'packageName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9-_.]+$"
  got      "1 validation error detected: Value at 'packageName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_.]+"

Cause 5 — iot-list-commands-page-size-and-parameter-name-edges#task#3, ListCommands, 400 vs 400:
  expected "1 validation error detected: Value 'p0123456789abcdef...' at 'commandParameterName' failed to satisfy constraint: Member must have length less than or equal to 192"
  got      "1 validation error detected: Value at 'commandParameterName' failed to satisfy constraint: Member must have length less than or equal to 192"

Cause 6 — iot-update-command-id-and-display-name-character-rules#task#2, UpdateCommand, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iotupdnone-8096ca53.v2' at 'commandId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+"
  got      "1 validation error detected: Value at 'commandId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+"

Cause 7 — iot-update-thing-type-name-length-edge#task#4, UpdateThingType, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-thing-type-name-one-character-past-the-maximum...' at 'thingTypeName' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value at 'thingTypeName' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 8 — update-audit-suppression-description-length-edge#task#2, UpdateAuditSuppression, 400 vs 400:
  expected "1 validation error detected: Value 'Weak key finding accepted until the batch of sensors is re-provisioned ... Weak key finding ac.' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000"
  got      "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000"

Cause 9 — iot-list-attached-policies-page-size-bounds#task#6, ListAttachedPolicies, 400 vs 400 (INVERTED direction):
  expected "1 validation error detected: Value at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 250"
  got      "1 validation error detected: Value '251' at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 250"

Cause 10 — iot-update-domain-configuration-status-enum-refused#task#1, UpdateDomainConfiguration, 400 vs 400 (INVERTED direction):
  expected "1 validation error detected: Value at 'domainConfigurationStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]"
  got      "1 validation error detected: Value 'PAUSED' at 'domainConfigurationStatus' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]"

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm. Status and error code are already correct in every case — compare only the message.

Cause 1: iot.create_command(commandId=<a 65+ character id>, ...) -> 400; observe the "1 validation error detected" prefix and the missing value clause. Repeat with an id violating ^[a-zA-Z0-9_-]+$.
Cause 2: iot.delete_command(commandId=<a 65+ character id>) -> 400.
Cause 3: iot.get_command(commandId=<a 65+ character id>) -> 400.
Cause 4: iot.delete_package_version(packageName='sim2real-probe-iot-pkg-027ff1e2~', versionName=<any>) -> 400; observe the pattern printed without ^ and $.
Cause 5: iot.list_commands(commandParameterName=<a 193+ character name>) -> 400.
Cause 6: iot.update_command(commandId=<an id containing '.'>) -> 400.
Cause 7: iot.update_thing_type(thingTypeName=<a 129+ character name>) -> 400.
Cause 8: iot.update_audit_suppression(checkName=<valid check>, resourceIdentifier=<valid>, description=<a 1001+ character string>) -> 400.
Cause 9: iot.list_attached_policies(target=<any principal>, pageSize=251) -> 400; observe "Value '251' at 'pageSize'" where AWS prints "Value at 'pageSize'".
Cause 10: iot.update_domain_configuration(domainConfigurationName=<existing>, domainConfigurationStatus='PAUSED') -> 400; observe "Value 'PAUSED' at ..." where AWS prints no value.
