Issue-Source: trace-sweep-divergence
Issue-Trace: arc-region-switch-create-plan-report-bucket-path-off-pattern
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: arc-region-switch-create-plan-report-bucket-path-off-pattern arc-region-switch-delete-plan-arn-off-pattern-rejected arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected arc-region-switch-untag-resource-tag-key-length-bounds
Issue-Shape-Id: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Key: arc-region-switch|CreatePlan|4xx->4xx|$.message
Issue-Key: arc-region-switch|DeletePlan|4xx->4xx|$.message
Issue-Key: arc-region-switch|ListServiceQuotaWarnings|4xx->4xx|$.message
Issue-Key: arc-region-switch|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Trace-Services: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 2d1bc5d3261afba34c74853db7f69bff2aa08daf

# Constraint-validation messages leak regex anchors and mis-frame list-member violations

> _Note: this issue was identified against the code base at commit `2d1bc5d3261afba34c74853db7f69bff2aa08daf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePlan

## Description
Four replayed steps across four operations diverge for one shared reason: the message this service renders for a request that violates a modelled input constraint is built differently from AWS's. The HTTP status (400) is right in every one of them; only the message text differs, in two systematic ways — (a) the regular expression is printed with the model's leading `^` and trailing `$` still attached, where AWS strips them, and (b) a constraint that belongs to a LIST's member shape is reported against the individual element at an indexed path, where AWS reports it against the whole collection and enumerates every constraint the member shape carries. Four causes, all in the same renderer:

Cause 1 of 4 — CreatePlan, `reportConfiguration.reportOutput[...].s3Configuration.bucketPath` off pattern (anchor leak).
AWS: Smithy CreatePlan.reportConfiguration -> ReportConfiguration, whose report-output S3 configuration constrains the bucket path by @pattern; the recorded refusal is HTTP 400 with message "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value copied from the request, the dotted member path of the offending member within the request, and the model's pattern WITH ITS ANCHORS REMOVED — AWS prints `(?:s3://)?[a-z0-9][a-z0-9-]{1,61}[a-z0-9](?:/[^/ ][^/]*)*/?`, i.e. the pattern minus the leading `^` and trailing `$`. Note AWS DOES use the indexed `<list>.<n>.member.<field>` form when the constraint is on a field nested inside a list element (here `reportConfiguration.reportOutput.1.member.s3Configuration.bucketPath`); the emulator already agrees on that path.
Emulator: same status, same path, but prints the pattern verbatim from the model including the anchors (`^(?:s3://)?...$`), so the message differs from AWS's in exactly those two characters.
Why: a client that matches, logs or re-surfaces the validation sentence (test assertions on the refusal text, UI surfacing of "must satisfy regular expression pattern: X", tooling that re-applies the printed pattern to pre-validate input) sees a pattern string AWS never emits; re-applying the anchored form to a value AWS would accept under partial-match semantics can even change the verdict.
Fix: the shared input-constraint message renderer used by this service's operation input schemas (the @pattern branch), which must strip the anchors before interpolating the pattern.
Traces: arc-region-switch-create-plan-report-bucket-path-off-pattern#task#1 (and task#2).

Cause 2 of 4 — DeletePlan, `arn` off pattern (anchor leak).
AWS: Smithy DeletePlan.arn -> PlanArn, @required, @pattern ^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})$. A value failing it is refused 400 with the same sentence template as Cause 1, the pattern again printed without `^`/`$`.
Emulator: 400 with the anchored pattern interpolated (`^arn:aws[a-zA-Z-]*:...([a-z0-9]{6})$`).
Why: as Cause 1 — the refusal text a client reads back does not match AWS's.
Fix: the same @pattern branch of the constraint message renderer; nothing operation-specific.
Traces: arc-region-switch-delete-plan-arn-off-pattern-rejected#task#3 (and task#4).

Cause 3 of 4 — ListServiceQuotaWarnings, an element of `planArns` off pattern (collection framing + anchor leak).
AWS: Smithy ListServiceQuotaWarnings.planArns -> PlanArnList (@length max 100), whose member targets PlanArn with the plan-ARN @pattern. When the violated constraint belongs to the LIST MEMBER shape itself, AWS reports the whole collection: "1 validation error detected: Value '[<elements, comma-separated>]' at 'planArns' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: <pattern, anchors stripped>]". Fixed text: the "1 validation error detected: Value '" prefix, the bracketed rendering of the list value, the path "planArns" (the list member's own name, NOT an index), "failed to satisfy constraint: Member must satisfy constraint: [" and the bracketed inner constraint list. Variable parts: the request's list elements and the model's pattern.
Emulator: reports the single offending element at an indexed path instead — "Value '<element>' at 'planArns.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^...$" — so it loses the bracketed list value, loses the collection path, loses the "Member must satisfy constraint: [...]" wrapper, and leaks the anchors.
Why: the refusal names a member path (`planArns.1.member`) that AWS never emits, so client-side parsers that map the path back to a request field, and assertions on the refusal text, both fail against the emulator even though the request was rejected for the right reason.
Fix: the constraint message renderer's list handling — a violation of a list member's own constraints must be framed against the collection (bracketed value, un-indexed path, nested `Member must satisfy constraint: [...]` list), not against the element.
Traces: arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected#task#4 (and task#5).

Cause 4 of 4 — UntagResource, an over-long `resourceTagKeys` element (collection framing + only the violated bound enumerated).
AWS: Smithy UntagResource.resourceTagKeys -> TagKeys (@length min 0, max 200), member -> TagKey @length(min 1, max 128). AWS frames it against the collection AND enumerates EVERY constraint the member shape carries, not only the one violated: "1 validation error detected: Value '[<keys, comma-separated>]' at 'resourceTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" — the two bounds are fixed text derived from the member's @length (max first, then min); the only variable part is the bracketed list of keys from the request.
Emulator: "Value '<key>' at 'resourceTagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" — element instead of collection, indexed path, and only the violated bound listed.
Why: same as Cause 3, plus the enumerated-bounds difference means a client that reads the printed constraints to learn the field's limits learns only half of them.
Fix: the same list handling in the constraint message renderer, which must emit the member shape's full constraint list in AWS's order.
Traces: arc-region-switch-untag-resource-tag-key-length-bounds#task#3 (and task#4).

No open issue covers this. The open arc-region-switch issue "Argument/state validation refusals answer with IllegalArgumentException where AWS answers ValidationException" is adjacent but distinct: it is about the error CODE of service-side refusals and explicitly notes the messages there already match AWS; this issue is about the TEXT the modelled-constraint validator renders, with the code/status already correct.

## Evidence
Replay of simparity-wire-aws-v1, 4 mismatch clusters (8 steps), status matched in all, $.message diverged:

1) arc-region-switch-create-plan-report-bucket-path-off-pattern#task#1, CreatePlan, 400 -> 400
   expected $.message: "1 validation error detected: Value 'Report_Bucket/runs' at 'reportConfiguration.reportOutput.1.member.s3Configuration.bucketPath' failed to satisfy constraint: Member must satisfy regular expression pattern: (?:s3://)?[a-z0-9][a-z0-9-]{1,61}[a-z0-9](?:/[^/ ][^/]*)*/?"
   actual   $.message: same sentence but pattern rendered as "^(?:s3://)?[a-z0-9][a-z0-9-]{1,61}[a-z0-9](?:/[^/ ][^/]*)*/?$"

2) arc-region-switch-delete-plan-arn-off-pattern-rejected#task#3, DeletePlan, 400 -> 400
   expected pattern text: "arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})"
   actual  pattern text: "^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})$"

3) arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected#task#4, ListServiceQuotaWarnings, 400 -> 400
   expected: "1 validation error detected: Value '[arn:aws:arc-region-switch::000000000000:plan/sim2real-trailing-:abc123]' at 'planArns' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})]"
   actual:   "1 validation error detected: Value 'arn:aws:arc-region-switch::000000000000:plan/sim2real-trailing-:abc123' at 'planArns.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})$"

4) arc-region-switch-untag-resource-tag-key-length-bounds#task#3, UntagResource, 400 -> 400
   expected: "1 validation error detected: Value '[<129-char key>]' at 'resourceTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"
   actual:   "1 validation error detected: Value '<129-char key>' at 'resourceTagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"

(The quoted ARNs, bucket path and tag key are the recordings' values filling the template, not requirements.) Model: smithy_query on services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json — PlanArnList.member -> PlanArn @pattern ^arn:...$; TagKeys.member -> TagKey @length(min 1, max 128); CreatePlan.reportConfiguration -> ReportConfiguration.

## Steps to Reproduce
1. Boot the emulator and point an AWS client at the arc-region-switch endpoint.
2. Cause 1: CreatePlan with a valid name/regions/recoveryApproach/executionRole/workflows plus a reportConfiguration whose S3 report-output bucket path violates the bucket-path pattern (e.g. an uppercase/underscore bucket segment). Read the 400 response's `message`: the pattern is printed with `^`...`$`; AWS prints it without them.
3. Cause 2: DeletePlan with an `arn` that fails the PlanArn pattern (e.g. a plan ARN with an upper-case suffix). Same anchor leak in `message`.
4. Cause 3: ListServiceQuotaWarnings with `planArns` containing one element that fails the PlanArn pattern. The emulator reports `'planArns.1.member'` with the bare element; AWS reports the bracketed list at `'planArns'` wrapped in `Member must satisfy constraint: [...]`.
5. Cause 4: UntagResource with `resourceTagKeys` containing a 129-character key. The emulator reports `'resourceTagKeys.1.member'` and only the max bound; AWS reports the bracketed list at `'resourceTagKeys'` with both bounds enumerated.
6. Re-replay: arc-region-switch-create-plan-report-bucket-path-off-pattern#task#1 and #task#2, arc-region-switch-delete-plan-arn-off-pattern-rejected#task#3 and #task#4, arc-region-switch-list-service-quota-warnings-plan-arn-off-pattern-rejected#task#4 and #task#5, arc-region-switch-untag-resource-tag-key-length-bounds#task#3 and #task#4.
