Issue-Source: trace-sweep-divergence
Issue-Trace: backup-external-appliance-lookup-and-listing-errors
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-external-appliance-lookup-and-listing-errors unknown-appliance-and-malformed-provider-refusals backup-external-sizing-rule-frequency-floor-and-list-token-pattern list-appliances-max-results-bounds list-appliances-next-token-length backup-external-appliance-sizing-recommendation-by-node-type backup-external-sizing-log-change-rate-bounds sizing-backup-rule-frequency-floor sizing-full-backup-after-days-bounds sizing-mssql-backup-rule-count-bounds backup-external-node-and-disk-refusals-without-appliance backup-external-resource-target-refusals-without-appliance backup-external-resource-target-unknown-and-invalid-refusals
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external|GetAppliance|4xx->4xx|$.message
Issue-Key: backup-external|ListAppliances|4xx->4xx|$.message
Issue-Key: backup-external|GetApplianceSizingRecommendation|4xx->4xx|$.message
Issue-Key: backup-external|GetNode|4xx->4xx|$.message
Issue-Key: backup-external|DeleteNode|4xx->4xx|$.message
Issue-Key: backup-external|AssociateDisk|4xx->4xx|$.message
Issue-Key: backup-external|ListResourceTargets|4xx->4xx|$.message
Issue-Key: backup-external|GetResourceTarget|4xx->4xx|$.message
Issue-Key: backup-external|UpdateResourceTarget|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# backup-external ValidationException messages echo rejected values, anchor patterns, and reorder enum sets

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppliance

## Description
NINE distinct causes, all in how this service renders the body of a constraint-violation ValidationException. Every one is a WIRE divergence replayed from the fixture corpus: in all nine the HTTP status (400) and the error code (ValidationException) are correct and ONLY the `message` member's text diverges, so a client that matches on AWS's documented message text never matches. Three independent faults are at work and each member below is a separate cause a fixer must close: (a) the rejected value is interpolated into the message, where AWS omits it; (b) a @pattern constraint is rendered WITH its ^ and $ anchors, where AWS renders the pattern with the anchors stripped; (c) an enum value set is rendered in sorted order, where AWS renders the model's declaration order.

The requirement for this service's constraint-violation message is: fixed text "1 validation error detected: Value at '<member>' failed to satisfy constraint: " followed by the constraint clause. The only variable parts are the member name as the wire spells it (lowerCamel: maxResults, nextToken, applianceArn, nodeArn, projectionYears, diskType, resourceTargetType, arn, name) and the constraint's own parameters taken from the Smithy model (the numeric bound, the pattern text, the enum value list). The request's rejected value is NOT part of the template; any value quoted below is one recording's fill-in, not a requirement.

NOTE: open issue 20261216T194918Z-backup-external-createappliance-omits-image-skips-role-idempotency.md (cause 2) reports the same value-interpolation fault from the BEHAVIORAL suite for clientToken/applianceIamRoleArn/nextToken on CreateAppliance and ListAppliances. It carries none of the replay keys below, so these wire causes are filed here; a fixer closing that issue's cause 2 should re-replay these fixtures too. The two anchor-rendering and enum-ordering faults are not covered by it at all.

Cause 1 of 9: GetAppliance renders a @pattern WITH its ^/$ anchors (fixture backup-external-appliance-lookup-and-listing-errors, step task#2).
AWS: Smithy GetApplianceInput.ApplianceArn targets ApplianceArn (@length max 256, @pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}$); error ValidationException, httpError 400. The recorded response renders the clause as "Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}" — the modeled pattern with the leading ^ and trailing $ removed — and does not quote the submitted ARN.
Emulator: answers "1 validation error detected: Value '<the submitted arn>' at 'applianceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:...{36}$" — both the value and the anchors added.
Why: a caller or test asserting on the documented refusal text for a malformed appliance ARN cannot match it, and a caller that reuses the reported pattern to pre-validate its own input compiles a different regex than AWS published.
Fix: the shared constraint-violation message renderer in this service's centralized deserialize->validate step (mounted via smithy_macros::smithy_model! at services/service-com-amazonaws-backupexternal-backupexternal/src/lib.rs:19) — strip the anchors when rendering a @pattern clause and drop the "Value '<value>' " interpolation.
Traces: backup-external-appliance-lookup-and-listing-errors#task#2 (also unknown-appliance-and-malformed-provider-refusals#task#3).

Cause 2 of 9: ListAppliances maxResults range violation quotes the value (fixture backup-external-appliance-lookup-and-listing-errors, step task#4).
AWS: Smithy ListAppliancesInput.MaxResults (httpQuery maxResults, @range min 1 max 100); ValidationException/400. Recorded message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the bound 100 comes from the model, nothing else varies.
Emulator: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Why: pagination clients that classify a bad page size by the exact message text mis-handle the refusal.
Fix: same shared renderer, @range branch.
Traces: backup-external-appliance-lookup-and-listing-errors#task#4 (cluster of 6: backup-external-sizing-rule-frequency-floor-and-list-token-pattern#task#3, list-appliances-max-results-bounds#task#3, list-appliances-max-results-bounds#task#4, list-appliances-next-token-length#task#1, list-appliances-next-token-length#task#3).

Cause 3 of 9: GetApplianceSizingRecommendation projectionYears range violation quotes the value (fixture backup-external-appliance-sizing-recommendation-by-node-type, step task#4).
AWS: Smithy GetApplianceSizingRecommendationInput.ProjectionYears (@range min 1 max 5, required); ValidationException/400. Recorded message: "1 validation error detected: Value at 'projectionYears' failed to satisfy constraint: Member must have value less than or equal to 5".
Emulator: "1 validation error detected: Value '6' at 'projectionYears' failed to satisfy constraint: Member must have value less than or equal to 5".
Why: same text mismatch on the sizing path, which is the widest cluster in the corpus (9 steps) — every sizing negative test sees it.
Fix: same shared renderer, @range branch.
Traces: backup-external-appliance-sizing-recommendation-by-node-type#task#4 (cluster of 9: backup-external-sizing-log-change-rate-bounds#task#2/#task#4, backup-external-sizing-rule-frequency-floor-and-list-token-pattern#task#2, sizing-backup-rule-frequency-floor#task#2, sizing-full-backup-after-days-bounds#task#2/#task#4, sizing-mssql-backup-rule-count-bounds#task#3/#task#4).

Cause 4 of 9: GetNode nodeArn pattern violation adds anchors and the value (fixture backup-external-node-and-disk-refusals-without-appliance, step task#6).
AWS: Smithy GetNodeInput.NodeArn targets NodeArn (@pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance-node:[a-zA-Z0-9-]{36}$); ValidationException/400. Recorded message: "1 validation error detected: Value at 'nodeArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance-node:[a-zA-Z0-9-]{36}".
Emulator: same clause but prefixed with "Value '<the submitted appliance arn>' " and the pattern wrapped in ^...$.
Why: a client passing an appliance ARN where a node ARN belongs cannot recognise AWS's refusal text.
Fix: same shared renderer, @pattern branch.
Traces: backup-external-node-and-disk-refusals-without-appliance#task#6.

Cause 5 of 9: DeleteNode applianceArn pattern violation adds anchors and the value (fixture backup-external-node-and-disk-refusals-without-appliance, step task#7).
AWS: Smithy DeleteNodeInput.ApplianceArn targets ApplianceArn (@pattern ^arn:...:appliance:[a-zA-Z0-9-]{36}$); ValidationException/400. Recorded message: "1 validation error detected: Value at 'applianceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}".
Emulator: adds "Value '<the submitted node arn>' " and the ^/$ anchors.
Why: as cause 4, on the delete path — the mutating call's refusal text is what a caller logs and matches.
Fix: same shared renderer, @pattern branch.
Traces: backup-external-node-and-disk-refusals-without-appliance#task#7.

Cause 6 of 9: AssociateDisk diskType enum violation quotes the value (fixture backup-external-node-and-disk-refusals-without-appliance, step task#8).
AWS: Smithy AssociateDiskInput.DiskType targets enum DiskType with values DATA, METADATA; ValidationException/400. Recorded message: "1 validation error detected: Value at 'diskType' failed to satisfy constraint: Member must satisfy enum value set: [DATA, METADATA]" — the bracketed set is the model's value list, the rejected value is absent.
Emulator: "1 validation error detected: Value 'CACHE' at 'diskType' failed to satisfy constraint: Member must satisfy enum value set: [DATA, METADATA]".
Why: an unknown disk type is refused with text no client can match; the set itself is right here, only the value echo is wrong.
Fix: same shared renderer, enum branch.
Traces: backup-external-node-and-disk-refusals-without-appliance#task#8 (also #task#9).

Cause 7 of 9: ListResourceTargets resourceTargetType enum set is re-sorted (fixture backup-external-resource-target-refusals-without-appliance, step task#6).
AWS: Smithy ListResourceTargetsInput.ResourceTargetType targets enum ResourceTargetType; ValidationException/400. Recorded message: "1 validation error detected: Value at 'resourceTargetType' failed to satisfy constraint: Member must satisfy enum value set: [VMWARE_VM, SERVER_FILESYSTEM, NAS_FILESYSTEM, MSSQL_DATABASE, ORACLEDB_DATABASE]" — the set is rendered in the model's DECLARATION order, not alphabetically.
Emulator: "1 validation error detected: Value 'TAPE_LIBRARY' at 'resourceTargetType' failed to satisfy constraint: Member must satisfy enum value set: [MSSQL_DATABASE, NAS_FILESYSTEM, ORACLEDB_DATABASE, SERVER_FILESYSTEM, VMWARE_VM]" — both the value echo AND an alphabetically sorted set.
Why: two divergences in one line; a caller that parses the bracketed set to offer the allowed values gets them in an order AWS never emits, and exact-text assertions fail.
Fix: same shared renderer, enum branch — preserve the enum's declaration order from the model instead of sorting the value list.
Traces: backup-external-resource-target-refusals-without-appliance#task#6 (also #task#7, backup-external-resource-target-unknown-and-invalid-refusals#task#2).

Cause 8 of 9: GetResourceTarget arn pattern violation adds anchors and the value (fixture backup-external-resource-target-refusals-without-appliance, step task#8).
AWS: Smithy GetResourceTargetInput.Arn targets ResourceTargetArn (@pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-target:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$); ValidationException/400. Recorded message: "1 validation error detected: Value at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-target:[a-z0-9-]{1,30}/[a-z0-9]{1,36}".
Emulator: adds "Value '<the submitted string>' " and the ^/$ anchors.
Why: the commonest client mistake on this path (a non-ARN string) is refused with unmatched text.
Fix: same shared renderer, @pattern branch.
Traces: backup-external-resource-target-refusals-without-appliance#task#8 (also backup-external-resource-target-unknown-and-invalid-refusals#task#6).

Cause 9 of 9: UpdateResourceTarget name length violation quotes the value (fixture backup-external-resource-target-refusals-without-appliance, step task#9).
AWS: Smithy UpdateResourceTargetInput.Name targets ResourceName (@length min 0 max 64); ValidationException/400. Recorded message: "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length less than or equal to 64" — only the bound 64 comes from the model.
Emulator: splices the whole over-long name in after "Value ", so the error body grows with the rejected input.
Why: unmatched text, and an over-length member is reflected verbatim into an error body AWS keeps free of request data.
Fix: same shared renderer, @length branch.
Traces: backup-external-resource-target-refusals-without-appliance#task#9 (also backup-external-resource-target-unknown-and-invalid-refusals#task#8).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 64 steps, 3 passed (4.7%), 61 mismatched, 11 divergence clusters — all of them backup-external, nine of them these constraint-message causes. Every cause below is status 400 -> 400 and code ValidationException -> ValidationException; the divergent key is $.message only.

Cause 1 (GetAppliance, backup-external-appliance-lookup-and-listing-errors#task#2, 2 steps):
  expected $.message = "1 validation error detected: Value at 'applianceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}"
  actual   $.message = "1 validation error detected: Value 'arn:aws:backup-external:us-west-2:000000000000:appliance:short-id' at 'applianceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}$"

Cause 2 (ListAppliances, backup-external-appliance-lookup-and-listing-errors#task#4, 6 steps):
  expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  actual   "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"

Cause 3 (GetApplianceSizingRecommendation, backup-external-appliance-sizing-recommendation-by-node-type#task#4, 9 steps):
  expected "1 validation error detected: Value at 'projectionYears' failed to satisfy constraint: Member must have value less than or equal to 5"
  actual   "1 validation error detected: Value '6' at 'projectionYears' failed to satisfy constraint: Member must have value less than or equal to 5"

Cause 4 (GetNode, backup-external-node-and-disk-refusals-without-appliance#task#6, 1 step):
  expected "1 validation error detected: Value at 'nodeArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance-node:[a-zA-Z0-9-]{36}"
  actual   same with "Value 'arn:aws:backup-external:us-west-2:000000000000:appliance:4e5f6a7b-0000-4000-8000-dd8bed26c0d5' at 'nodeArn'" and the pattern wrapped in ^...$

Cause 5 (DeleteNode, backup-external-node-and-disk-refusals-without-appliance#task#7, 1 step):
  expected "1 validation error detected: Value at 'applianceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}"
  actual   same with "Value 'arn:aws:backup-external:us-west-2:000000000000:appliance-node:0a1b2c3d-0000-4000-8000-93d18aa96d33' at 'applianceArn'" and ^...$ anchors

Cause 6 (AssociateDisk, backup-external-node-and-disk-refusals-without-appliance#task#8, 2 steps):
  expected "1 validation error detected: Value at 'diskType' failed to satisfy constraint: Member must satisfy enum value set: [DATA, METADATA]"
  actual   "1 validation error detected: Value 'CACHE' at 'diskType' failed to satisfy constraint: Member must satisfy enum value set: [DATA, METADATA]"

Cause 7 (ListResourceTargets, backup-external-resource-target-refusals-without-appliance#task#6, 3 steps):
  expected "1 validation error detected: Value at 'resourceTargetType' failed to satisfy constraint: Member must satisfy enum value set: [VMWARE_VM, SERVER_FILESYSTEM, NAS_FILESYSTEM, MSSQL_DATABASE, ORACLEDB_DATABASE]"
  actual   "1 validation error detected: Value 'TAPE_LIBRARY' at 'resourceTargetType' failed to satisfy constraint: Member must satisfy enum value set: [MSSQL_DATABASE, NAS_FILESYSTEM, ORACLEDB_DATABASE, SERVER_FILESYSTEM, VMWARE_VM]"

Cause 8 (GetResourceTarget, backup-external-resource-target-refusals-without-appliance#task#8, 2 steps):
  expected "1 validation error detected: Value at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-target:[a-z0-9-]{1,30}/[a-z0-9]{1,36}"
  actual   "1 validation error detected: Value 'not-a-target-arn' at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-target:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$"

Cause 9 (UpdateResourceTarget, backup-external-resource-target-refusals-without-appliance#task#9, 2 steps):
  expected "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length less than or equal to 64"
  actual   "1 validation error detected: Value 'nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64"

The quoted ARNs, 'CACHE', '101', '6', 'not-a-target-arn' and the 65-character name are this corpus's fill-ins; the requirement is that NONE of them appear in the message at all.

## Steps to Reproduce
Boot the emulator and point a backup-external client at its data listener, then replay the named fixture steps (replay_wire_corpus reproduces all nine):

1. GET /appliances/appliance/arn:aws:backup-external:us-west-2:000000000000:appliance:short-id (an ARN whose id is not 36 chars) — fixture backup-external-appliance-lookup-and-listing-errors step task#2. Inspect $.message: it quotes the ARN and prints the pattern with ^ and $.
2. GET /appliances/appliance?maxResults=101 — step task#4 of the same fixture. $.message quotes '101'.
3. POST /appliances/sizing-recommendation with ProjectionYears=6 (Workloads and NodeType valid) — fixture backup-external-appliance-sizing-recommendation-by-node-type step task#4. $.message quotes '6'.
4. GET /appliances/appliance/{validApplianceArn}/node/{anApplianceArnUsedAsNodeArn} — fixture backup-external-node-and-disk-refusals-without-appliance step task#6.
5. DELETE /appliances/appliance/{aNodeArnUsedAsApplianceArn}/node/{nodeArn} — same fixture step task#7.
6. POST /appliances/appliance/{applianceArn}/node/{nodeArn}/associate-disk with DiskType="CACHE" — same fixture step task#8.
7. GET /resources/targets?resourceTargetType=TAPE_LIBRARY — fixture backup-external-resource-target-refusals-without-appliance step task#6. Compare the bracketed enum set's ORDER against the model's declaration order.
8. GET /resources/targets/not-a-target-arn — same fixture step task#8.
9. PATCH /resources/targets/{validTargetArn} with Name set to a 65-character string — same fixture step task#9.

Each returns 400/ValidationException (correct) with a $.message that (a) interpolates the rejected value, and/or (b) anchors the pattern, and/or (c) sorts the enum value set.
