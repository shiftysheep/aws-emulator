Issue-Source: trace-sweep-divergence
Issue-Trace: synthetics-associate-resource-arn-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: synthetics-associate-resource-arn-pattern synthetics-create-canary-replica-subnet-count synthetics-start-canary-dry-run-base-run-id-length synthetics-start-canary-dry-run-visual-references-count synthetics-update-canary-remove-replica-location-length
Issue-Shape-Id: com.amazonaws.synthetics#Synthetics
Issue-Key: synthetics|AssociateResource|4xx->4xx|$.Message
Issue-Key: synthetics|CreateCanary|4xx->4xx|$.Message
Issue-Key: synthetics|StartCanaryDryRun|4xx->4xx|$.Message
Issue-Key: synthetics|UpdateCanary|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.synthetics#Synthetics
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# Synthetics validation error Message renders value and pattern unlike AWS

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateResource

## Description
Four distinct defects in how the synthetics request-validation layer RENDERS its 400 ValidationException Message. In every one of them the status (400) and the error code (ValidationException) are right and only the Message text diverges, but the message of a validation error is part of the contract: the rendered value, the member path and the constraint clause are what a caller reads and what a constraint-mapping client parses.

Cause 1 of 4 - AssociateResource quotes the regex with its ^...$ anchors.
AWS: Smithy: AssociateResource.ResourceArn targets CanaryArn, @length 1..2048, @pattern "^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}$"; modeled error ValidationException (httpError 400). On a value failing that pattern AWS answers 400 ValidationException with Message "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts taken from the request and the model: the rejected value, the lowerCamel member path (here 'resourceArn'), and the modelled pattern WITH THE LEADING ^ AND TRAILING $ STRIPPED, i.e. "arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}".
Emulator: identical message except the pattern is emitted verbatim from the model, anchors included ("^arn:...$").
Why: a client that echoes the pattern to a user, or compares it against the SDK/model pattern AWS publishes in these messages, sees a regex AWS never sends.
Fix: the pattern-constraint clause of the shared validation-message renderer in the synthetics service crate (strip a leading ^ and trailing $ when formatting a @pattern into the message).
Traces: synthetics-associate-resource-arn-pattern#task#2, synthetics-associate-resource-arn-pattern#task#3.

Cause 2 of 4 - CreateCanary renders an over-long list as an item COUNT instead of its members.
AWS: Smithy: CreateCanary.AddReplicaLocations member .VpcConfig (VpcConfigInput) .SubnetIds @length max 16; error ValidationException (400). AWS renders the offending list value as its members joined by ", " inside square brackets: "1 validation error detected: Value '[<id1>, <id2>, ...]' at 'addReplicaLocations.1.member.vpcConfig.subnetIds' failed to satisfy constraint: Member must have length less than or equal to 16". Fixed text is the "1 validation error detected: Value '...' at '...' failed to satisfy constraint: Member must have length less than or equal to " frame plus the limit 16 from the model; the bracketed member list and the indexed member path come from the request.
Emulator: same frame but the value is replaced by a count summary, e.g. Value '17 items'.
Why: the message no longer names which values were submitted, so a caller cannot tell which entry to drop.
Fix: the value formatter of the validation-message renderer - list values must be expanded to their members, not summarised.
Traces: synthetics-create-canary-replica-subnet-count#task#1.

Cause 3 of 4 - StartCanaryDryRun truncates a long string value and appends a byte count.
AWS: Smithy: StartCanaryDryRun.VisualReference (VisualReferenceInput) .BaseCanaryRunId @length 1..1024, required; error ValidationException (400). AWS echoes the rejected string IN FULL inside the message: "1 validation error detected: Value '<the whole submitted string>' at 'visualReference.baseCanaryRunId' failed to satisfy constraint: Member must have length less than or equal to 1024".
Emulator: truncates the value after a few hundred characters and appends an emulator-only marker, "...'... [1025 bytes]' at 'visualReference.baseCanaryRunId' ...". The "[<n> bytes]" notation is not AWS wording at all.
Why: the message carries text AWS never emits, and a caller diffing the echoed value against what it sent sees a mismatch.
Fix: the value formatter of the validation-message renderer - do not truncate or annotate string values.
Traces: synthetics-start-canary-dry-run-base-run-id-length#task#1, synthetics-start-canary-dry-run-visual-references-count#task#1, synthetics-start-canary-dry-run-visual-references-count#task#3.

Cause 4 of 4 - UpdateCanary reports a list MEMBER constraint at the member path with one clause, where AWS reports it at the list path with the composite clause set.
AWS: Smithy: UpdateCanary.RemoveReplicaLocations is a list (@length min 1) whose member targets Location with @length 1..20 and @pattern "^[a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-{0,1}[0-9]{0,1}$". When a member violates those, AWS attributes the failure to the LIST and lists every member constraint: "1 validation error detected: Value '[<member values>]' at 'removeReplicaLocations' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 20, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^[a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-{0,1}[0-9]{0,1}$]". Fixed text: the "Member must satisfy constraint: [...]" composite frame and the three clause templates; variable: the bracketed member values from the request and the bounds/pattern from the model. Note the pattern inside the composite bracket is NOT anchor-stripped, unlike cause 1.
Emulator: reports one clause at the indexed member path instead - "Value '<member>' at 'removeReplicaLocations.1.member' failed to satisfy constraint: Member must have length less than or equal to 20".
Why: path and clause set both differ, so a client keying off the member path or expecting the composite constraint report mis-attributes the error.
Fix: the list-member branch of the synthetics validation layer - raise member-constraint failures against the list member path with the composite constraint list.
Traces: synthetics-update-canary-remove-replica-location-length#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 4 mismatch clusters (status and x-amzn-errortype matched; $.Message diverged):

1) synthetics-associate-resource-arn-pattern#task#2 (AssociateResource, 400 -> 400)
   expected $.Message: "...failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}"
   actual   $.Message: "...Member must satisfy regular expression pattern: ^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}$"
   (also affects synthetics-associate-resource-arn-pattern#task#3)

2) synthetics-create-canary-replica-subnet-count#task#1 (CreateCanary, 400 -> 400)
   expected $.Message: "1 validation error detected: Value '[subnet-000000000000000a0, subnet-000000000000000a1, ... , subnet-000000000000000b0]' at 'addReplicaLocations.1.member.vpcConfig.subnetIds' failed to satisfy constraint: Member must have length less than or equal to 16"
   actual   $.Message: "1 validation error detected: Value '17 items' at 'addReplicaLocations.1.member.vpcConfig.subnetIds' failed to satisfy constraint: Member must have length less than or equal to 16"

3) synthetics-start-canary-dry-run-base-run-id-length#task#1 (StartCanaryDryRun, 400 -> 400)
   expected $.Message: the full 1025-character value echoed at 'visualReference.baseCanaryRunId'
   actual   $.Message: value cut short and suffixed "... [1025 bytes]"
   (also affects synthetics-start-canary-dry-run-visual-references-count#task#1 and #task#3)

4) synthetics-update-canary-remove-replica-location-length#task#1 (UpdateCanary, 400 -> 400)
   expected $.Message: "1 validation error detected: Value '[us-abcdefghijklmnopqr]' at 'removeReplicaLocations' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 20, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^[a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-{0,1}[0-9]{0,1}$]"
   actual   $.Message: "1 validation error detected: Value 'us-abcdefghijklmnopqr' at 'removeReplicaLocations.1.member' failed to satisfy constraint: Member must have length less than or equal to 20"

Model evidence (services/service-com-amazonaws-synthetics-synthetics/smithy-model/com-amazonaws-synthetics-synthetics.json): AssociateResource.ResourceArn->CanaryArn @pattern ^arn:...$; VpcConfigInput.SubnetIds @length max 16; VisualReferenceInput.BaseCanaryRunId @length 1..1024; RemoveReplicaLocations member->Location @length 1..20 + @pattern.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. AssociateResource with GroupIdentifier=<existing group> and ResourceArn containing an uppercase canary name (e.g. ...:canary:Sim2Real-Upper): 400 ValidationException is returned, but the quoted regex keeps its ^ and $ anchors.
3. CreateCanary with AddReplicaLocations[1].VpcConfig.SubnetIds holding 17 subnet ids: the 400 Message says Value '17 items' instead of listing the ids.
4. StartCanaryDryRun with VisualReference.BaseCanaryRunId of 1025 characters: the 400 Message truncates the value and appends "... [1025 bytes]".
5. UpdateCanary with RemoveReplicaLocations=["us-abcdefghijklmnopqr"]: the 400 Message is reported at 'removeReplicaLocations.1.member' with a single clause instead of at 'removeReplicaLocations' with the composite constraint list.
