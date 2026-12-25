Issue-Source: trace-sweep-divergence
Issue-Trace: group-attribute-and-configuration-refusals
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: group-attribute-and-configuration-refusals
Issue-Shape-Id: com.amazonaws.resourcegroups#Ardi
Issue-Key: resource-groups|UpdateGroup|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.resourcegroups#Ardi
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# resource-groups UpdateGroup pattern validation message drops the regex anchors from the modeled pattern

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGroup

## Description
One net-new root cause in the resource-groups emulator: the validation-error message UpdateGroup emits for a pattern violation does not reproduce the modeled regular expression verbatim — it strips the leading `^` and trailing `$` anchors that are part of the trait's value.

Cause 1 of 1 - UpdateGroup rejects an out-of-pattern Owner with the right status and error class, but renders the pattern in the message without its anchors.
AWS: Smithy (services/service-com-amazonaws-resourcegroups-ardi) - UpdateGroupInput.Owner targets `Owner` with @length min 0 max 300 and @pattern "^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$"; BadRequestException is modeled on UpdateGroup with httpError 400. An Owner value that is inside the length bound but violates that pattern is refused at input-validation time with HTTP 400 and Message "1 validation error detected: Value at 'owner' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". In that message the fixed text is "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the count of failing members, the offending member's wire (lowerCamel) name taken from the request — here 'owner' — and the member's modeled @pattern reproduced EXACTLY as the model states it, anchors included. The requirement is therefore that the emitted pattern string is byte-identical to the @pattern trait of the member that failed.
Emulator: HTTP 400 with the correct error class and the correct surrounding text, but the pattern is rendered as "([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)" — the `^` prefix and `$` suffix of the modeled trait are missing, so the message body does not match AWS's.
Why: the validation message is the only machine-readable statement of which constraint failed; clients and SDK test suites that parse it (or echo it to users to show the accepted format) are handed a pattern that is NOT the service's pattern — an unanchored regex matches any string containing a legal substring, so the message describes a strictly weaker rule than the one that was enforced, and a caller correcting its input against the quoted pattern can still be refused.
Fix: the resource-groups handler's input-validation message formatter — when building the "Member must satisfy regular expression pattern" text, emit the member's @pattern value verbatim from the model instead of a stripped/recompiled form. The same formatter serves every pattern-constrained member of the service (GroupName, Group, Description, DisplayName), so all of them are affected.
Traces: group-attribute-and-configuration-refusals#task#10.

Related open issues that do NOT cover this cause: 20261216T234900Z-resource-groups-accepts-requests-aws-refuses-creategroup-updategroup.md covers UpdateGroup requests that are accepted instead of refused (and DeleteGroup not evaluating its pattern at all); this cluster is the opposite — the refusal happens, only its message text diverges — and that issue does not carry this step's replay key.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (score 84.9%, 16/106 steps mismatched). Divergence cluster service=resource-groups|UpdateGroup|status=400->400|keys=$.Message, representative group-attribute-and-configuration-refusals#task#10, affected_count 1.

Status: expected 400, got 400 (agrees).
$.Message: value_mismatch —
  expected: "1 validation error detected: Value at 'owner' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$"
  actual:   "1 validation error detected: Value at 'owner' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)"
The only difference is the missing `^` and `$` anchors; the modeled trait on UpdateGroupInput.Owner is "^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$", so the expected form is the model's value unaltered. Fixed text of the message: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the error count, the member name 'owner' (from the request's failing member) and the member's modeled pattern.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. POST /update-group (UpdateGroup) naming an existing group with an Owner value that is 0..300 characters long but contains a character outside [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@].
3. Observe HTTP 400 and read $.Message: the emulator quotes the pattern as "([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)" while AWS quotes the modeled trait "^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$".
4. Replay group-attribute-and-configuration-refusals#task#10 to confirm the fix; the step must pass with the anchored pattern in the message.
