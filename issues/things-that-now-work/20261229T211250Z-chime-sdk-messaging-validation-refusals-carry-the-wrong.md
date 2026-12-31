Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-messaging-batch-channel-membership-member-count-bounds-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-messaging-batch-channel-membership-member-count-bounds-rejected chime-sdk-messaging-create-channel-ban-member-arn-length-bound chime-sdk-messaging-list-channel-bans-next-token-over-length-rejected chime-sdk-messaging-list-channel-messages-sort-order-outside-enum-rejected chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected chime-sdk-messaging-search-channels-field-value-length-bounds-rejected chime-sdk-messaging-untag-resource-tag-key-length-bound
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging|BatchCreateChannelMembership|4xx->4xx|$.message
Issue-Key: chime-sdk-messaging|CreateChannelBan|4xx->4xx|$.message
Issue-Key: chime-sdk-messaging|ListChannelBans|4xx->4xx|$.message
Issue-Key: chime-sdk-messaging|ListChannelMessages|4xx->4xx|$.message
Issue-Key: chime-sdk-messaging|GetMessagingSessionEndpoint|4xx->4xx|$.message
Issue-Key: chime-sdk-messaging|SearchChannels|4xx->4xx|$.message
Issue-Key: chime-sdk-messaging|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: efbcb03cd20c1310656c1ac0eb73090632352e7d

# chime-sdk-messaging validation refusals carry the wrong message text

> _Note: this issue was identified against the code base at commit `efbcb03cd20c1310656c1ac0eb73090632352e7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCreateChannelMembership

## Description
Seven independent defects in how the chime-sdk-messaging emulator WORDS a refusal it otherwise gets right. In every cause below the HTTP status matches the recording (400) and the error code matches; only the message body ($.message) diverges. Each cause is a separate root cause and must be closed on its own; close all seven before submitting.

=== Cause 1 of 7: a constraint failure on a LIST member is reported against the individual element instead of against the list (BatchCreateChannelMembership.MemberArns) ===
AWS: Smithy: BatchCreateChannelMembership input MemberArns -> MemberArns (list, @length 1..100, member ChimeArn @length 5..1600, pattern ^arn:[a-z0-9-\.]{1,63}:...). The model declares the bound but not the message, so: recorded behavior only for the wording. The recording shows HTTP 400 with the message template
  `1 validation error detected: Value '[<e1>, <e2>, ... <eN>]' at '<memberName>' failed to satisfy constraint: <constraint sentence>`
Fixed text: `N validation error(s) detected: `, `Value '`, `' at '`, `' failed to satisfy constraint: `. Variable parts, all taken from the request: the member's wire name in camelCase (`memberArns`) and the WHOLE submitted list rendered in square brackets, elements comma-space separated, printed in full and untruncated — the recording's value is the complete `[arn:...-01, arn:...-02, ... arn:...]` list the request sent. The path is the list member itself, with no `.<index>.member` suffix.
Emulator: emits its own rendering for the same 400 (the replay's recorded `expected` message is the AWS template above; the emulator's differs in exactly this field and in no other). Across the sibling causes 5/6/7 below, where the emulator's text is fully visible, its pattern is to name the offending ELEMENT path (`<memberName>.<index>.member`) and print only that element's value (or elide it), rather than the list path and the whole list. Hypothesis: one shared element-wise constraint checker reports per element, so the list-level rendering AWS uses is never produced.
Why: clients and SDK test suites assert on the validation message and surface it to users. A message naming a different path, and showing one element rather than the submitted collection, tells a caller the wrong thing about which input it must fix, and breaks any log/assertion matching on AWS's text.
Fix: the crate's shared constraint-validation message renderer (the component that formats `N validation error(s) detected: ...` for chime-sdk-messaging), where it formats a violation found inside a list.
Traces: chime-sdk-messaging-batch-channel-membership-member-count-bounds-rejected#task#5.

=== Cause 2 of 7: multiple constraint violations on ONE member are not aggregated (CreateChannelBan.MemberArn) ===
AWS: Smithy: CreateChannelBan.MemberArn -> ChimeArn, @required, @length 5..1600, pattern ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$; error BadRequestException (HTTP 400). Recorded behavior for the wording: when one value breaks more than one constraint AWS counts EVERY violation and joins them, e.g.
  `2 validation errors detected: Value '<value>' at 'memberArn' failed to satisfy constraint: Member must have length less than or equal to 1600; Value '<value>' at 'memberArn' failed to satisfy constraint: <second constraint>`
Fixed text: the `<count> validation errors detected: ` preamble (plural when count > 1), the `Value '...' at '...' failed to satisfy constraint: ` frame, and `; ` as the separator between violations. Variable: the count, the member name (`memberArn`), and the submitted value, repeated once per violation.
Emulator: answers 400 with a message that diverges from that template on the same request (status and code match; only $.message differs), across three steps of the fixture. Hypothesis: validation stops at the first failing constraint, so the preamble count and the second clause are missing.
Why: the count in the preamble and the per-violation clauses are what a caller parses to learn everything that is wrong with the request; reporting one violation makes a caller fix one constraint, retry, and be refused again for the next.
Fix: the same shared constraint-validation renderer plus the per-member validation that feeds it — it must collect all violations for a member before formatting, not return on the first.
Traces: chime-sdk-messaging-create-channel-ban-member-arn-length-bound#task#6 (also #task#8, #task#10).

=== Cause 3 of 7: the enum value-set in a ListChannelMessages SortOrder validation message is listed in the wrong order ===
AWS: Smithy: ListChannelMessages.SortOrder -> SortOrder, an enum whose declared values are [ASCENDING, DESCENDING]. Recorded: a value outside the set is refused HTTP 400 with
  `1 validation error detected: Value '<supplied>' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]`
Fixed text: everything but `<supplied>`, INCLUDING the bracketed value set and its order — AWS prints `[DESCENDING, ASCENDING]`, which is the reverse of the model's declaration order. The only variable part is the rejected value, taken from the request.
Emulator: same status, same code, message `... Member must satisfy enum value set: [ASCENDING, DESCENDING]` — the model's declaration order.
Why: the message is a contract string; a client or conformance test comparing it byte-for-byte against AWS fails on the ordering alone.
Fix: the enum-constraint branch of the validation-message renderer must emit the service's own ordering for the value set, not iterate the model's declaration order.
Traces: chime-sdk-messaging-list-channel-messages-sort-order-outside-enum-rejected#task#6 (also #task#7).

=== Cause 4 of 7: the same enum value-set ordering defect on GetMessagingSessionEndpoint NetworkType ===
AWS: Smithy: GetMessagingSessionEndpoint input NetworkType -> NetworkType (@httpQuery "network-type"), declared values [IPV4_ONLY, DUAL_STACK]. Recorded: an out-of-set value is refused HTTP 400 with
  `1 validation error detected: Value '<supplied>' at 'networkType' failed to satisfy constraint: Member must satisfy enum value set: [DUAL_STACK, IPV4_ONLY]`
again the reverse of declaration order; only `<supplied>` varies.
Emulator: `... enum value set: [IPV4_ONLY, DUAL_STACK]`.
Why: as cause 3 — a byte-exact message divergence on an otherwise correct refusal.
Fix: same renderer branch as cause 3; listed separately because it is a second enum whose service ordering must be carried (fixing one ordering by hand does not fix the other).
Traces: chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected#task#4 (also #task#5).

=== Cause 5 of 7: SearchChannels field-value violations name the element path, print a truncated value, and drop the aggregated constraint list ===
AWS: Smithy: SearchChannels.Fields -> SearchFields; each SearchField carries Values -> SearchFieldValues (list, @length 1..20, member SearchFieldValue @length 1..512, pattern ^[\s\S]*$). Recorded refusal, HTTP 400:
  `1 validation error detected: Value '[<v1>, ...]' at 'fields.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 512, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\s\S]*, Member must not be null]`
Fixed text: the frame plus the bracketed constraint list, which enumerates EVERY constraint the element target carries, in that order. Variable: the list path (`fields.<n>.member.values`, index from the request) and the submitted list value, printed in full.
Emulator: `1 validation error detected: Value '<first 512-ish chars>... [513 bytes]' at 'fields.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 512` — it addresses the element (`.1.member` appended), abbreviates the value with a `... [N bytes]` marker AWS never emits, and names only the one constraint that failed.
Why: the `... [513 bytes]` marker is emulator-invented text that appears in no AWS response; the path and the constraint list also differ, so a caller that locates the bad field from the path, or a test that matches the message, is misled.
Fix: the validation-message renderer for list-member violations — drop the value abbreviation, address the list, and emit the target's full constraint set in the bracketed form.
Traces: chime-sdk-messaging-search-channels-field-value-length-bounds-rejected#task#3 (also #task#5).

=== Cause 6 of 7: UntagResource omits the offending tag key from the validation message and names the element path ===
AWS: Smithy: UntagResource.TagKeys -> TagKeyList (list, @length 1..50, member TagKey @length 1..128, @sensitive). Recorded refusal, HTTP 400:
  `1 validation error detected: Value '[<k1>, <k2>, ...]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`
Note AWS prints the submitted keys even though TagKey is @sensitive, addresses `tagKeys`, and lists both of the member's length constraints. Variable: the submitted key list.
Emulator: `1 validation error detected: Value at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128` — the `Value '<...>'` clause is replaced by a bare `Value`, the element path is used, and only the violated bound is listed.
Why: the caller is told a tag key is too long but not WHICH one, and the path points at an element index rather than the member AWS names; message assertions fail.
Fix: the renderer's handling of @sensitive list members (AWS does not redact here) plus the same list-vs-element addressing as causes 1 and 5.
Traces: chime-sdk-messaging-untag-resource-tag-key-length-bound#task#6 (also #task#7).

=== Cause 7 of 7: a malformed/over-length pagination token is diagnosed as tampering instead of as a payload without an encryption schema version (ListChannelBans) ===
AWS: Smithy: ListChannelBans binds NextToken (@httpQuery "next-token", @length 0..2048, @sensitive) and is @paginated on it. The model does not state the refusal, so: recorded behavior only. The recording shows a token the service cannot interpret refused with HTTP 400 and
  `Pagination token exception in operation '<OperationName>': invalid payload (no encryption schema version)`
Fixed text: `Pagination token exception in operation '` + `': invalid payload (no encryption schema version)`. The one variable part is the operation name the token was presented to, taken from the request (`ListChannelBans` here). The token itself is never echoed.
Emulator: same status and code, message `Pagination token exception in operation 'ListChannelBans': decoding error; possible tampering detected` — a different diagnosis for the same input.
Why: the suffix is how a caller tells an unparseable token apart from a tampered one; a client that distinguishes the two (or logs on "tampering") draws the wrong conclusion from a plain malformed token.
Fix: the pagination-token decoder's refusal path for chime-sdk-messaging — a payload that carries no encryption schema version must take AWS's `invalid payload (no encryption schema version)` suffix, not the generic decode/tamper sentence. Related but NOT covering this: open issue 20261229T161332Z-chime-sdk-messaging-3-net-new-causes-cross.md, whose cause 1 is about a token presented to a DIFFERENT VIEW (`filter parameters changed in the request`); that is a different suffix on a different branch and closing it does not close this one.
Traces: chime-sdk-messaging-list-channel-bans-next-token-over-length-rejected#task#8.

## Evidence
All seven causes replay with the recorded HTTP status and error code and diverge only in $.message.

Cause 1 — BatchCreateChannelMembership, expected 400 / actual 400, key $.message. Expected (AWS): `1 validation error detected: Value '[arn:...:user/<u>-01, arn:...-02, ... ]' at 'memberArns' failed to satisfy constraint: ...` with the whole submitted ARN list printed inline; actual: a differently rendered message for the same refusal.

Cause 2 — CreateChannelBan, expected 400 / actual 400, key $.message, 3 steps. Expected: `2 validation errors detected: Value '<arn>' at 'memberArn' failed to satisfy constraint: Member must have length less than or equal to 1600; Value '<arn>' at 'memberArn' failed to satisfy constraint: ...`; actual diverges (single-violation form).

Cause 3 — ListChannelMessages, 400 vs 400:
  expected `1 validation error detected: Value 'SIDEWAYS' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]`
  actual   `1 validation error detected: Value 'SIDEWAYS' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [ASCENDING, DESCENDING]`
('SIDEWAYS' is this recording's request value, not part of the template.)

Cause 4 — GetMessagingSessionEndpoint, 400 vs 400:
  expected `... Value '<v>' at 'networkType' failed to satisfy constraint: Member must satisfy enum value set: [DUAL_STACK, IPV4_ONLY]`
  actual   `... [IPV4_ONLY, DUAL_STACK]`

Cause 5 — SearchChannels, 400 vs 400:
  expected `1 validation error detected: Value '[<the 513-byte value>]' at 'fields.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 512, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\s\S]*, Member must not be null]`
  actual   `1 validation error detected: Value '<truncated>... [513 bytes]' at 'fields.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 512`

Cause 6 — UntagResource, 400 vs 400:
  expected `1 validation error detected: Value '[<submitted key>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`
  actual   `1 validation error detected: Value at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128`

Cause 7 — ListChannelBans, 400 vs 400:
  expected `Pagination token exception in operation 'ListChannelBans': invalid payload (no encryption schema version)`
  actual   `Pagination token exception in operation 'ListChannelBans': decoding error; possible tampering detected`

## Steps to Reproduce
Common setup for every cause: create an AppInstance and an app-instance user via chime-sdk-identity, create a channel owned by that user, and send every request below with `x-amz-chime-bearer: <that user's ARN>`.

Cause 1: POST /channels/{ChannelArn}/memberships?operation=batch-create with MemberArns containing more ARNs than the list's upper bound (>100 entries). Expect 400 whose message names 'memberArns' and prints the whole submitted list; observe the emulator's rendering instead.

Cause 2: POST /channels/{ChannelArn}/bans with MemberArn set to a value that breaks two constraints at once (longer than 1600 chars AND failing the ChimeArn pattern). Expect `2 validation errors detected: ...; ...`.

Cause 3: GET /channels/{ChannelArn}/messages?sort-order=SIDEWAYS. Expect the enum value set rendered `[DESCENDING, ASCENDING]`.

Cause 4: GET /endpoints/messaging-session?network-type=IPV6_ONLY. Expect the enum value set rendered `[DUAL_STACK, IPV4_ONLY]`.

Cause 5: POST /channels?operation=search with Fields[1].Values containing a 513-character string. Expect the message to address 'fields.1.member.values', print the value in full, and list all four constraints.

Cause 6: DELETE/POST /tags?operation=untag-resource with TagKeys containing a key longer than 128 characters. Expect the submitted key list to appear in the message and the path to be 'tagKeys'.

Cause 7: GET /channels/{ChannelArn}/bans?next-token=<a syntactically valid but uninterpretable token, e.g. an over-length opaque string>. Expect the suffix `invalid payload (no encryption schema version)`; observe `decoding error; possible tampering detected`.
