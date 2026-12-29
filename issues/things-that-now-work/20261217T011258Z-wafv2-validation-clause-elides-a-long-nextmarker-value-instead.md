Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-available-managed-rule-groups-limit-and-marker-length-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-available-managed-rule-groups-limit-and-marker-length-edges wafv2-event-actors-next-marker-length-bounds wafv2-event-actors-next-marker-pattern-edge wafv2-event-actors-time-window-bounds wafv2-list-api-keys-limit-and-marker-length-edges wafv2-list-ipsets-limit-and-marker-above-max wafv2-list-logging-configurations-marker-and-limit-upper-bounds wafv2-list-regex-pattern-sets-limit-and-marker-upper-bounds wafv2-list-rule-groups-limit-and-marker-maxima wafv2-managed-rule-sets-list-limit-and-marker-length-bounds
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListAvailableManagedRuleGroups|4xx->4xx|$.message
Issue-Key: wafv2|ListEventActors|4xx->4xx|$.message
Issue-Key: wafv2|ListAPIKeys|4xx->4xx|$.message
Issue-Key: wafv2|ListIPSets|4xx->4xx|$.message
Issue-Key: wafv2|ListLoggingConfigurations|4xx->4xx|$.message
Issue-Key: wafv2|ListRegexPatternSets|4xx->4xx|$.message
Issue-Key: wafv2|ListRuleGroups|4xx->4xx|$.message
Issue-Key: wafv2|ListManagedRuleSets|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# Validation clause elides a long nextMarker value instead of echoing it in full

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableManagedRuleGroups

## Description
Eight causes, one per listing operation, all of the SAME shape: when a `NextMarker` longer than its modelled maximum is sent, the emulator refuses it with the right status (400) and the right code (`ValidationException`), but the clause it writes does not echo the rejected value — it cuts the echo at 256 bytes and appends `... [<n> bytes]`. WAF echoes the value in full, however long it is.

The shared defect is `fn echoed` in the service's validation-clause helper (`services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs`, lines 4636-4654): `const MAX_ECHOED_VALUE: usize = 256;` and `format!("{}... [{} bytes]", &value[..end], value.len())`. Every clause below goes through it, which is why one fix closes all eight — but each cause is a separate operation's recorded refusal and each must be re-replayed.

The message template for this class is: `1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to <max>`. Fixed text: everything outside the angle brackets. Variable: `<value>` is the string the request sent, echoed IN FULL (never elided, never summarised by byte count); `<memberPath>` is the member's lowerCamel path (`nextMarker`); `<max>` is the member's modelled `@length` maximum. The per-recording filler characters (`k`, `m`, `a`, `Q`, `sim2real...`) are request values, not part of the template.

Cause 1 of 8: ListAvailableManagedRuleGroups, `NextMarker` of 257 characters.
AWS: Smithy `ListAvailableManagedRuleGroups.NextMarker` -> `NextMarker` `@length(min 1, max 256)`; recorded response is 400 `ValidationException` whose message quotes the whole 257-character value at `nextMarker`.
Emulator: same status and code, but the message quotes the first 256 bytes followed by `... [257 bytes]`.
Why: a client (or an operator reading logs) that matches or displays the rejected marker sees a mangled value and, for a marker it round-trips, cannot tell which marker was refused.
Fix: the shared clause renderer — drop the elision in `echoed` so the clause carries the caller's value verbatim.
Traces: wafv2-available-managed-rule-groups-limit-and-marker-length-edges#task#2.

Cause 2 of 8: ListEventActors, `NextMarker` of 1025 characters.
AWS: Smithy `ListEventActors.NextMarker` -> `EventNextMarker` `@length(min 1, max 1024)`, `@pattern(\S)`; recorded 400 `ValidationException` quoting the whole 1025-character value at `nextMarker` with `... less than or equal to 1024`.
Emulator: identical except the value is cut to 256 bytes and suffixed `... [1025 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-event-actors-next-marker-length-bounds#task#1 (cluster also covers wafv2-event-actors-next-marker-length-bounds#task#3, wafv2-event-actors-next-marker-pattern-edge#task#3, wafv2-event-actors-time-window-bounds#task#6 and #task#7).

Cause 3 of 8: ListAPIKeys, over-long `NextMarker`.
AWS: Smithy `ListAPIKeys.NextMarker` `@length(max 256)`; recorded 400 `ValidationException` quoting the full value at `nextMarker`.
Emulator: elided echo with `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-list-api-keys-limit-and-marker-length-edges#task#4.

Cause 4 of 8: ListIPSets, over-long `NextMarker`.
AWS: Smithy `ListIPSets.NextMarker` `@length(max 256)`; recorded 400 `ValidationException` quoting the full value.
Emulator: elided echo with `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-list-ipsets-limit-and-marker-above-max#task#3.

Cause 5 of 8: ListLoggingConfigurations, over-long `NextMarker`.
AWS: Smithy `ListLoggingConfigurations.NextMarker` `@length(max 256)`; recorded 400 `ValidationException` quoting the full value.
Emulator: elided echo with `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-list-logging-configurations-marker-and-limit-upper-bounds#task#1.

Cause 6 of 8: ListRegexPatternSets, over-long `NextMarker`.
AWS: Smithy `ListRegexPatternSets.NextMarker` `@length(max 256)`; recorded 400 `ValidationException` quoting the full value.
Emulator: elided echo with `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-list-regex-pattern-sets-limit-and-marker-upper-bounds#task#4.

Cause 7 of 8: ListRuleGroups, over-long `NextMarker`.
AWS: Smithy `ListRuleGroups.NextMarker` `@length(max 256)`; recorded 400 `ValidationException` quoting the full value.
Emulator: elided echo with `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-list-rule-groups-limit-and-marker-maxima#task#4.

Cause 8 of 8: ListManagedRuleSets, over-long `NextMarker`.
AWS: Smithy `ListManagedRuleSets.NextMarker` `@length(max 256)`; recorded 400 `ValidationException` quoting the full value.
Emulator: elided echo with `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-managed-rule-sets-list-limit-and-marker-length-bounds#task#3.

No open issue covers this: the nearest, 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence.md, is about map-key clause wording for PutManagedRuleSetVersions, not about the echoed value's length.

## Evidence
Replay verdict `mismatch` on key `$.message` for each cluster; status and `__type` agree.
Representative (ListAvailableManagedRuleGroups): expected "1 validation error detected: Value 'kkkk…kkz' at 'nextMarker' failed to satisfy constraint: Member must have length less than or equal to 256" (full 257-character value), actual the same sentence with the value rendered "kkkk…kkk... [257 bytes]".
ListEventActors: expected the full 1025-character 'sim2real…x' value, actual "sim2real…sim2real... [1025 bytes]".
The remaining six clusters differ identically, each with its own filler value and its own modelled maximum.
Source: `fn echoed` in services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs:4644-4654 caps the echo at 256 bytes and formats the elision as `"{}... [{} bytes]"`.

## Steps to Reproduce
1. Replay fixture wafv2-available-managed-rule-groups-limit-and-marker-length-edges step task#2: call ListAvailableManagedRuleGroups with Scope REGIONAL and a NextMarker of 257 characters. Observe 400 ValidationException whose message elides the value as `... [257 bytes]`; WAF quotes all 257 characters.
2. Replay wafv2-event-actors-next-marker-length-bounds#task#1 (ListEventActors, 1025-character NextMarker, max 1024) for the 1024-bound variant.
3. Replay the other six listed fixture#step bindings — ListAPIKeys, ListIPSets, ListLoggingConfigurations, ListRegexPatternSets, ListRuleGroups, ListManagedRuleSets — each with a NextMarker one character over its modelled maximum.
4. In each case compare the `message` member with the recorded one: the only difference is the elision of the echoed value.
