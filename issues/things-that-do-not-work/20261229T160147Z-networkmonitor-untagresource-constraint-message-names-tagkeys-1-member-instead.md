Issue-Source: trace-sweep-divergence
Issue-Trace: networkmonitor-untag-resource-key-length-bounds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmonitor-untag-resource-key-length-bounds
Issue-Shape-Id: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Key: networkmonitor|UntagResource|4xx->4xx|$.message
Issue-Key: networkmonitor|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Trace-Services: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Commit: 7c892294bcdec5c957f6d59b92db7685bc78928a

# UntagResource constraint message names tagKeys.1.member instead of removedTagKeys and drops the min-length clause

> _Note: this issue was identified against the code base at commit `7c892294bcdec5c957f6d59b92db7685bc78928a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
One cause.
AWS: DELETE /tags/{resourceArn} with a tagKeys entry longer than 128 characters is HTTP 400 with the message '1 validation error detected: Value '[<tagKeys as a bracketed list>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]'. Fixed text: '1 validation error detected: Value '', then ' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]'. The only variable part is the offending value, rendered as the LIST AWS received (square-bracketed), not as the bare element. Note three concrete differences from the emulator: (a) the member path AWS reports is 'removedTagKeys' — its internal member name — not the wire query parameter 'tagKeys' and not an indexed element path; (b) the value is bracketed as a list; (c) the constraint clause is the two-sided 'Member must satisfy constraint: [<max clause>, <min clause>]' form naming BOTH bounds. Smithy: UntagResource.tagKeys target TagKeyList @length(0..200), httpQuery 'tagKeys', member TagKey @length(1..128); the client error is ValidationException (httpError 400).
Emulator: HTTP 400 with x-amzn-errortype ValidationException — the right status and error type — but the message '1 validation error detected: Value '<bare key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128': the value is unbracketed, the path is the indexed wire path 'tagKeys.1.member', and only the max-length clause is stated.
Why: the error message is part of the contract. A client (or test) that matches on AWS's wording — the 'removedTagKeys' member name, the bracketed value, or the two-clause constraint list — does not match the emulator's, so validation-error assertions and any message-driven remediation diverge even though the status and error type agree.
Fix: the UntagResource input validation's message rendering (the constraint-violation formatter for this operation's tagKeys member) — emit AWS's member name, the bracketed list value and both bound clauses.
Traces: networkmonitor-untag-resource-key-length-bounds#task#2; the same cluster also covers #task#3.

## Evidence
Fixture networkmonitor-untag-resource-key-length-bounds step task#2 (expected 400, actual 400):
$.message expected "1 validation error detected: Value '[untag-bound-qqqq...q]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"
$.message actual   "1 validation error detected: Value 'untag-bound-qqqq...q' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"
(the 129-character key itself is a request value filling the template, not part of it). Cluster also covers networkmonitor-untag-resource-key-length-bounds#task#3.
Smithy: UntagResource.tagKeys -> TagKeyList @length(0..200), httpQuery 'tagKeys', member TagKey @length(1..128); ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. DELETE /tags/{resourceArn}?tagKeys=<a 129-character key> against an existing monitor ARN — fixture networkmonitor-untag-resource-key-length-bounds step task#2 (task#3 covers the same with the other bound).
3. Compare $.message with the recorded AWS message: member path 'removedTagKeys' vs 'tagKeys.1.member', bracketed list value vs bare value, and both bound clauses vs only the max-length clause.
