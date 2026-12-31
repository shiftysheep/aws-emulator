Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-untag-resource-tag-key-off-pattern-refused
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-untag-resource-tag-key-off-pattern-refused sso-admin-create-instance-access-control-attribute-source-off-pattern-rejected sso-admin-update-instance-exclude-application-arn-off-pattern-rejected sso-admin-update-instance-exclude-application-arn-over-length-refused
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|UntagResource|4xx->4xx|$.Message
Issue-Key: sso-admin|CreateInstanceAccessControlAttributeConfiguration|4xx->4xx|$.Message
Issue-Key: sso-admin|UpdateInstance|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sso-admin reports collection constraint violations per element not per collection

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
3 causes, one defect family: when a member of a LIST-typed input fails its constraints, the sso-admin validator names the offending ELEMENT and reports only the single constraint it checked, where AWS names the COLLECTION member and collapses the element target's whole constraint set into one bracketed list.

AWS's collection form (Smithy com.amazonaws.ssoadmin, awsJson1_1; the bracketed clauses are the element shape's modelled @length min/max and @pattern):
  "Value of input '<collectionMemberPath>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]"
Fixed text: "Value of input '", "' failed to satisfy constraint: Member must satisfy constraint: [", the three inner clause prefixes, "]". Variable parts: the collection member path, the bounds and the pattern, all from the model; NO element index appears anywhere.

The emulator instead emits the single-constraint form against an indexed element path ("<collectionMemberPath>.1.member", or the element path with ".1.member" appended inside a nested path), dropping the sibling length clauses entirely.

Why: the message is a requirement. A caller is told only about the one constraint the emulator happened to evaluate, so it never learns the length bounds on the element and can retry with a value that fails again; and the ".1.member" index the emulator invents is not a path AWS ever emits, so any client or test matching on AWS's wording fails. It also leaks the emulator's internal per-element iteration into the public contract.

Fix: the collection-member branch of the sso-admin input validator — report the violation against the collection member path and render the element target's full constraint set as the bracketed "Member must satisfy constraint: [...]" list, ordered max-length, min-length, pattern.

Cause 1 of 3: UntagResource, off-pattern tag key.
  AWS: "Value of input 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]"
  Emulator: "Value of input 'tagKeys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)"
  Traces: fixture sso-admin-untag-resource-tag-key-off-pattern-refused, step task#4.

Cause 2 of 3: CreateInstanceAccessControlAttributeConfiguration, off-pattern attribute value source.
  AWS keeps the path at the collection member and collapses the set: "Value of input 'instanceAccessControlAttributeConfiguration.accessControlAttributes.1.member.value.source' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}_.:\\/=+\\-@\\[\\]\\{\\}\\$\\\\\"]*]"
  Emulator: appends a further ".1.member" to that path ("...value.source.1.member") and emits only the pattern clause.
  Traces: fixture sso-admin-create-instance-access-control-attribute-source-off-pattern-rejected, step task#1.

Cause 3 of 3: UpdateInstance, off-pattern / over-long excluded application ARN.
  AWS: "Value of input 'networkConfiguration.excludeApplicationArns' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1224, Member must have length greater than or equal to 10, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+]"
  Emulator: "Value of input 'networkConfiguration.excludeApplicationArns.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+"
  Traces: fixture sso-admin-update-instance-exclude-application-arn-off-pattern-rejected, step task#2 (cluster also covers sso-admin-update-instance-exclude-application-arn-over-length-refused#task#1 and #task#3).

No open issue covered any of these before this sweep. Related but distinct: the companion issue "sso-admin ValidationException emits clauses AWS omits and orders them wrongly" covers scalar-member clause selection and ordering.

## Evidence
All three clusters: verdict `mismatch`, expected_status 400 / actual_status 400, diverging key `$.Message` only.

Cause 1 (sso-admin-untag-resource-tag-key-off-pattern-refused#task#4):
  expected "Value of input 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]"
  got      "Value of input 'tagKeys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)"

Cause 2 (sso-admin-create-instance-access-control-attribute-source-off-pattern-rejected#task#1):
  expected path '...accessControlAttributes.1.member.value.source' with the bracketed three-clause set [length <= 256, length >= 0, pattern]
  got      path '...accessControlAttributes.1.member.value.source.1.member' with the pattern clause alone

Cause 3 (sso-admin-update-instance-exclude-application-arn-off-pattern-rejected#task#2):
  expected "Value of input 'networkConfiguration.excludeApplicationArns' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1224, Member must have length greater than or equal to 10, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+]"
  got      the same pattern clause alone against 'networkConfiguration.excludeApplicationArns.1.member'

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it.
2. Cause 1: UntagResource with a TagKeys entry containing a character outside ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*).
3. Cause 2: CreateInstanceAccessControlAttributeConfiguration with an AccessControlAttributes[].Value.Source entry outside the modelled pattern.
4. Cause 3: UpdateInstance with a NetworkConfiguration.ExcludeApplicationArns entry that is off-pattern or outside the 10..1224 length bound.
5. In each case observe HTTP 400 ValidationException whose Message names '<collection>.1.member' and carries only one constraint clause, where AWS names '<collection>' and carries the bracketed three-clause set.
6. Replay fixture sso-admin-untag-resource-tag-key-off-pattern-refused step task#4 plus the two fixture#step bindings in trace_ids.
