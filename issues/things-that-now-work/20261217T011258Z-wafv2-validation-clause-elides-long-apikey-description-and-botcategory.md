Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-decrypt-api-key-length-and-pattern-edges
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-decrypt-api-key-length-and-pattern-edges wafv2-rule-group-create-name-and-description-length-edges wafv2-top-path-statistics-bot-category-length-bounds
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|GetDecryptedAPIKey|4xx->4xx|$.message
Issue-Key: wafv2|CreateRuleGroup|4xx->4xx|$.message
Issue-Key: wafv2|GetTopPathStatisticsByTraffic|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# Validation clause elides long APIKey, description and botCategory values instead of echoing them

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDecryptedAPIKey

## Description
Three causes on non-pagination members, same shape as the nextMarker family filed alongside this issue but on different operations and different members, so each needs its own replay: an over-long string member is refused with the right status and code, but the clause does not echo the rejected value — it is cut at 256 bytes and suffixed `... [<n> bytes]`.

Shared defect: `fn echoed` in `services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs` (lines 4636-4654), `const MAX_ECHOED_VALUE: usize = 256`.

Message template: `1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to <max>`. Fixed text is everything outside the brackets; `<value>` is the caller's string echoed in full, `<memberPath>` the lowerCamel member path, `<max>` the modelled maximum. The filler characters in the recordings are request values, not part of the template.

Cause 1 of 3: GetDecryptedAPIKey with an over-long `APIKey`.
AWS: Smithy `GetDecryptedAPIKey.APIKey` -> `APIKey` `@length(min 1, max 2048)`, `@pattern(\S)`, required; recorded response is 400 `ValidationException` quoting the whole rejected key at `aPIKey`.
Emulator: same status and code, value cut to 256 bytes with the byte-count elision appended.
Why: a client that logs or matches the refused key sees a mangled value.
Fix: the shared clause renderer (`echoed`) — echo the caller's value verbatim.
Traces: wafv2-decrypt-api-key-length-and-pattern-edges#task#3.

Cause 2 of 3: CreateRuleGroup with a `Description` one character over the maximum.
AWS: Smithy `CreateRuleGroup.Description` -> `EntityDescription` `@length(max 256)`; recorded 400 `ValidationException` quoting the whole 257-character description at `description`.
Emulator: value cut to 256 bytes plus `... [257 bytes]`.
Why: as cause 1 — and here the elided prefix is indistinguishable from a value that would have been accepted, so the message no longer shows why it was refused.
Fix: as cause 1.
Traces: wafv2-rule-group-create-name-and-description-length-edges#task#2.

Cause 3 of 3: GetTopPathStatisticsByTraffic with an over-long `BotCategory`.
AWS: the member is modelled `@length(max 256)`; recorded 400 `ValidationException` quoting the whole value at `botCategory`.
Emulator: value cut to 256 bytes plus `... [257 bytes]`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-top-path-statistics-bot-category-length-bounds#task#5.

## Evidence
Replay verdict `mismatch` on `$.message` only; status 400 and `ValidationException` agree in all three.
Cause 1: expected "1 validation error detected: Value 'kkkk…' at 'aPIKey' failed to satisfy constraint: …" with the key quoted in full; actual the same with "… [n bytes]" in place of the tail.
Cause 2: expected "… Value 'Rule group description at its documented maximum length … two hundredxxy' at 'description' failed to satisfy constraint: Member must have length less than or equal to 256"; actual "… two hundredxx... [257 bytes]".
Cause 3: expected the full 257-character 'cccc…c' value at 'botCategory'; actual "cccc…c... [257 bytes]".
Source: services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs:4644-4654.

## Steps to Reproduce
1. Replay wafv2-decrypt-api-key-length-and-pattern-edges step task#3: GetDecryptedAPIKey with an APIKey longer than 2048 characters; compare `message` with the recorded one.
2. Replay wafv2-rule-group-create-name-and-description-length-edges step task#2: CreateRuleGroup with a 257-character Description.
3. Replay wafv2-top-path-statistics-bot-category-length-bounds step task#5: GetTopPathStatisticsByTraffic with a 257-character BotCategory.
4. In each, the only divergence is that the echoed value is truncated to 256 bytes and suffixed with its byte count.
