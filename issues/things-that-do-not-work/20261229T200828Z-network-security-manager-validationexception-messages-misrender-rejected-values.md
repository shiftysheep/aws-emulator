Issue-Source: trace-sweep-divergence
Issue-Trace: network-security-manager-rule-description-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-security-manager-rule-description-length-bound network-security-manager-scope-exclude-account-id-pattern network-security-manager-scope-exclude-explicit-arns-limit network-security-manager-scope-explicit-arn-length-bounds network-security-manager-scope-include-account-list-length-bound
Issue-Shape-Id: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Key: network-security-manager|CreateRule|4xx->4xx|$.message
Issue-Key: network-security-manager|CreateScope|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Trace-Services: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Commit: 3119b0e502c1f3fa91087f7ede50cd70e136862f

# network-security-manager ValidationException messages misrender rejected values and member constraints

> _Note: this issue was identified against the code base at commit `3119b0e502c1f3fa91087f7ede50cd70e136862f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRule

## Description
The emulator's ValidationException message builder for networksecuritymanager input validation renders the rejected value and the violated constraints differently from AWS. HTTP status (400) and the error code (ValidationException) are correct in both causes; the `message` string is not, and the message text is part of the API contract. Two distinct causes are bundled here.

Cause 1 of 2: CreateRule abbreviates an over-long rejected value instead of quoting it in full.
  AWS: Smithy model (services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice) CreateRuleInput.ruleDescription -> Description, @length max 256, error ValidationException (httpError 400). AWS's constraint message template is: `1 validation error detected: Value '<the complete rejected value, verbatim>' at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to 256`. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to 256". Variable parts: the rejected value (taken verbatim and in full from the request) and the member path ("ruleDescription"), and the limit (256, from the model). AWS does not elide, truncate or summarize the value, however long it is.
  Emulator: emits the same template but cuts the value off part-way and substitutes a byte-count summary, i.e. `Value '<prefix of the value>... [<n> bytes]' at 'ruleDescription' failed to satisfy constraint: Member must have length less than or equal to 256` — in the replayed step the 257-character description came back as a prefix followed by `... [257 bytes]` where AWS returned the whole 257-character string.
  Why: clients and SDK test suites that assert on, log, or parse the validation message to recover which input value was rejected see a mangled value that does not match the value they sent; any client echoing the message to a user shows a truncated field plus an artifact ("... [N bytes]") that never appears in an AWS response.
  Fix: the shared ValidationException message formatter used by CreateRule input validation — remove the value-abbreviation/byte-count path so the rejected value is interpolated in full.
  Traces: network-security-manager-rule-description-length-bound#task#3 (CreateRule, expected 400 / actual 400, $.message value_mismatch).

Cause 2 of 2: CreateScope reports list-member constraint violations at an indexed element path with a single constraint, instead of AWS's whole-list value with the member's full constraint set.
  AWS: Smithy model AccountIdList (@length max 1000) with member AccountId -> @length min 12 max 12, @pattern ^(?:[0-9]{12})$; CreateScopeInput.scopeConfiguration -> ScopeConfiguration.accountFilter -> AccountFilter.exclude/include -> AccountSet; error ValidationException (httpError 400). For a violation on a list's members AWS renders the value as the whole list in bracketed form and points at the list member itself, with every constraint declared on the element shape aggregated into one bracketed constraint list: `1 validation error detected: Value '[<list elements, comma-separated>]' at '<path to the list member, no element index>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: (?:[0-9]{12})]`. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [", "]" and each per-constraint clause ("Member must have length less than or equal to <max>", "Member must have length greater than or equal to <min>", "Member must satisfy regular expression pattern: <pattern>"). Variable parts: the list contents (from the request), the member path (from the input shape, e.g. scopeConfiguration.accountFilter.exclude.accountIds), and the bounds/pattern (from the model). The same shape of message applies to the other list-bounded members in this cluster (explicit-ARN list length and element length bounds, include-account list length bound).
  Emulator: reports the offending element on its own, at an index-qualified path, with only the one constraint that happened to fail — e.g. `Value '<element>' at 'scopeConfiguration.accountFilter.exclude.accountIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: (?:[0-9]{12})` — where AWS returned the bracketed whole-list value at `scopeConfiguration.accountFilter.exclude.accountIds` with all three member constraints listed.
  Why: the member path a client is told to correct does not exist in the API's input vocabulary (AWS never appends `.<index>.member`), so clients that map the reported path back onto their request model fail to locate the field; and the omitted constraints hide the length bounds, so a client that fixes only the reported pattern violation can be rejected again on the next call.
  Fix: the same ValidationException message formatter / its list-and-member constraint rendering for CreateScope input validation — report the containing list member path without an element index, interpolate the whole list as the value, and aggregate the element shape's declared constraints into the bracketed `Member must satisfy constraint: [...]` list.
  Traces: network-security-manager-scope-exclude-account-id-pattern#task#1 (CreateScope, expected 400 / actual 400, $.message value_mismatch), plus the clustered members network-security-manager-scope-exclude-explicit-arns-limit#task#1, network-security-manager-scope-explicit-arn-length-bounds#task#5, network-security-manager-scope-explicit-arn-length-bounds#task#6, network-security-manager-scope-include-account-list-length-bound#task#1.

Note: the one open issue for this service (20261229T155945Z-network-security-manager-createrule-replays-a-spent-clienttoken) concerns CreateRule clientToken idempotency replay and does not cover either cause above.

## Evidence
Cause 1 — fixture network-security-manager-rule-description-length-bound, step task#3, CreateRule, expected status 400 / actual status 400, divergence on $.message (value_mismatch):
  expected: "1 validation error detected: Value 'Rule description at the documented maximum length Rule description at the documented maximum length Rule description at the documented maximum length Rule description at the documented maximum length Rule description at the documented maximum length Rule dx' at 'ruleDescription' failed to satisfy constraint: Member must have length less than or equal to 256"
  actual:   "1 validation error detected: Value 'Rule description at the documented maximum length Rule description at the documented maximum length Rule description at the documented maximum length Rule description at the documented maximum length Rule description at the documented maximum length Rule d... [257 bytes]' at 'ruleDescription' failed to satisfy constraint: Member must have length less than or equal to 256"
  => the emulator replaces the tail of the rejected value with "... [257 bytes]".

Cause 2 — fixture network-security-manager-scope-exclude-account-id-pattern, step task#1, CreateScope, expected status 400 / actual status 400, divergence on $.message (value_mismatch):
  expected: "1 validation error detected: Value '[12345678901x]' at 'scopeConfiguration.accountFilter.exclude.accountIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: (?:[0-9]{12})]"
  actual:   "1 validation error detected: Value '12345678901x' at 'scopeConfiguration.accountFilter.exclude.accountIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: (?:[0-9]{12})"
  => wrong value rendering (element instead of bracketed list), wrong member path (index-qualified `.1.member` suffix), and only one of the element shape's three constraints reported.
  Cluster also covers: network-security-manager-scope-exclude-explicit-arns-limit#task#1, network-security-manager-scope-explicit-arn-length-bounds#task#5, network-security-manager-scope-explicit-arn-length-bounds#task#6, network-security-manager-scope-include-account-list-length-bound#task#1 (same divergence key: service=network-security-manager|CreateScope|status=400->400|keys=$.message).

Model evidence: CreateRuleInput.ruleDescription -> Description @length{max:256}; AccountIdList @length{max:1000}, member AccountId @length{min:12,max:12} @pattern ^(?:[0-9]{12})$; both operations model ValidationException with httpError 400.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() against it (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture network-security-manager-rule-description-length-bound, step task#3 — POST /rules (CreateRule) with a valid ruleName/firewallType/ruleType/configuration and a ruleDescription of 257 characters (one over the @length max of 256). The response is 400 ValidationException as expected, but compare $.message: the emulator truncates the quoted value and appends "... [257 bytes]" where AWS quotes all 257 characters.
4. Cause 2: replay fixture network-security-manager-scope-exclude-account-id-pattern, step task#1 — POST /scopes (CreateScope) with scopeConfiguration.accountFilter.exclude.accountIds containing an element that is not 12 digits (e.g. "12345678901x"). The response is 400 ValidationException as expected, but compare $.message: the emulator reports the single element at 'scopeConfiguration.accountFilter.exclude.accountIds.1.member' with only the regex constraint, where AWS reports '[12345678901x]' at 'scopeConfiguration.accountFilter.exclude.accountIds' with all three member constraints bracketed.
5. The same cause 2 rendering applies to the other clustered steps: scope-exclude-explicit-arns-limit#task#1, scope-explicit-arn-length-bounds#task#5 and #task#6, scope-include-account-list-length-bound#task#1.
