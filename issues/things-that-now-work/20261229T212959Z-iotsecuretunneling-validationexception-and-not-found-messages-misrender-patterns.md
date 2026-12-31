Issue-Source: trace-sweep-divergence
Issue-Trace: iotsecuretunneling-close-tunnel-id-pattern
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsecuretunneling-close-tunnel-id-pattern iotsecuretunneling-list-tunnels-next-token-pattern iotsecuretunneling-list-tunnels-thing-name-length-bounds iotsecuretunneling-list-tunnels-thing-name-pattern iotsecuretunneling-rotate-tunnel-access-token-client-mode-enum iotsecuretunneling-open-tunnel-destination-service-name-length iotsecuretunneling-open-tunnel-destination-service-name-pattern-refused iotsecuretunneling-open-tunnel-destination-services-bound iotsecuretunneling-open-tunnel-destination-thing-name-length iotsecuretunneling-open-tunnel-tag-count-bounds iotsecuretunneling-open-tunnel-tag-key-length-bounds iotsecuretunneling-open-tunnel-tag-value-over-256-chars-refused iotsecuretunneling-open-tunnel-tag-value-pattern iotsecuretunneling-open-tunnel-thing-name-pattern iotsecuretunneling-untag-resource-tag-key-count-bounds iotsecuretunneling-untag-resource-tag-key-length-bounds iotsecuretunneling-untag-resource-tag-key-pattern iotsecuretunneling-list-tags-for-resource-arn-length-bounds
Issue-Shape-Id: com.amazonaws.iotsecuretunneling#IoTSecuredTunneling
Issue-Key: iotsecuretunneling|CloseTunnel|4xx->4xx|$.message
Issue-Key: iotsecuretunneling|ListTunnels|4xx->4xx|$.message
Issue-Key: iotsecuretunneling|RotateTunnelAccessToken|4xx->4xx|$.message
Issue-Key: iotsecuretunneling|OpenTunnel|4xx->4xx|$.message
Issue-Key: iotsecuretunneling|UntagResource|4xx->4xx|$.message
Issue-Key: iotsecuretunneling|ListTagsForResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotsecuretunneling#IoTSecuredTunneling
Issue-Trace-Services: com.amazonaws.iotsecuretunneling#IoTSecuredTunneling
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iotsecuretunneling: ValidationException and not-found messages misrender patterns, enum sets and list values

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CloseTunnel

## Description
The HTTP status (400) and the error class are right on every path below; what diverges is the MESSAGE the refusal carries. Because the message is a requirement of an error class, a client or test that asserts on AWS's wording fails against the emulator even though the code matches. Five of the six causes come from one shared place — the generated constraint-validation layer that renders `1 validation error detected: ...` for this crate — and the sixth is the not-found message that ARN-addressed tag reads build. There are SIX causes in this issue; all six must be closed.

Cause 1 of 6 — CloseTunnel: the quoted regular expression is anchored.
AWS: Smithy `CloseTunnelRequest.tunnelId` -> `TunnelId` @pattern `^[a-zA-Z0-9_\-+=:]{1,128}$`. A value outside that class is refused 400 `ValidationException` whose message is `1 validation error detected: Value '<value>' at 'tunnelId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\-+=:]{1,128}`. Fixed text: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `. Variable parts: the rejected value and the member path, both taken from the request. AWS quotes the character class WITHOUT the `^` and `$` anchors.
Emulator: emits the same sentence but with the anchored form `^[a-zA-Z0-9_\-+=:]{1,128}$`, i.e. it prints the Smithy trait verbatim.
Why: a client that matches or displays the advertised pattern gets a pattern AWS never publishes, and any assertion on the refusal text fails.
Fix: the shared constraint-validation message renderer (the `validate` stage of the request walk described in the crate's op docs) must strip the leading `^` and trailing `$` when rendering a @pattern into a constraint message.
Traces: iotsecuretunneling-close-tunnel-id-pattern#task#1 (also #task#2).

Cause 2 of 6 — ListTunnels: the same anchored-pattern rendering on `nextToken` and `thingName`.
AWS: Smithy `ListTunnelsRequest.nextToken` -> `NextToken` @pattern `^[a-zA-Z0-9_=-]{1,4096}$`; `thingName` -> `ThingName` @pattern `^[a-zA-Z0-9:_-]+$` with @length 1..128. Refusal message for the token: `1 validation error detected: Value '<value>' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_=-]{1,4096}` — again the unanchored class.
Emulator: renders `^[a-zA-Z0-9_=-]{1,4096}$`.
Why: same as cause 1, on the paging and filter inputs clients validate most often.
Fix: same renderer; this cause is listed separately because it is reached through ListTunnels' own input members (nextToken and thingName) and must be re-replayed on those fixtures.
Traces: iotsecuretunneling-list-tunnels-next-token-pattern#task#2 (also #task#3, iotsecuretunneling-list-tunnels-thing-name-length-bounds#task#3, iotsecuretunneling-list-tunnels-thing-name-pattern#task#1 and #task#3).

Cause 3 of 6 — RotateTunnelAccessToken: the enum value set is listed in model declaration order, not AWS's order.
AWS: Smithy `RotateTunnelAccessTokenRequest.clientMode` -> enum `ClientMode`. An unmodelled value is refused 400 `ValidationException`: `1 validation error detected: Value '<value>' at 'clientMode' failed to satisfy constraint: Member must satisfy enum value set: [ALL, DESTINATION, SOURCE]`. Fixed text is the sentence and the bracketed set; the variable part is only the rejected value. AWS sorts the set, it does not use the model's declaration order.
Emulator: answers `Member must satisfy enum value set: [SOURCE, DESTINATION, ALL]` — the `ClientMode` declaration order.
Why: a client that parses the advertised set, or a test asserting the refusal text, sees a set AWS never emits.
Fix: the shared constraint-validation renderer must sort enum values when rendering an enum-constraint message.
Traces: iotsecuretunneling-rotate-tunnel-access-token-client-mode-enum#task#1 (also #task#2).

Cause 4 of 6 — OpenTunnel: a list-member violation is reported per element with one constraint, instead of once for the list with the member's whole constraint set.
AWS: Smithy `OpenTunnelRequest.destinationConfig` -> `DestinationConfig.services` -> `ServiceList` (@length min 1), member `Service` with @length 1..128 and @pattern `^[a-zA-Z0-9:_-]+$`. When any element violates a member constraint, AWS reports ONE error against the LIST member path, quotes the whole list rendered as `[elem, elem, ...]`, and names the member's full constraint set: `1 validation error detected: Value '[<elements>]' at 'destinationConfig.services' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9:_-]+]`. Fixed text: the sentence plus the bracketed constraint list in that order; variable parts: the list elements from the request and the member path.
Emulator: reports the offending ELEMENT instead — path `destinationConfig.services.1.member`, the bare element as the value, and only the one constraint that failed: `... at 'destinationConfig.services.1.member' failed to satisfy constraint: Member must have length less than or equal to 128`.
Why: a client that reads the member path to highlight the bad field is pointed at a path AWS never emits, and the advertised constraint set is incomplete.
Fix: the shared constraint-validation renderer's collection handling — aggregate member-constraint violations to the list member path and render the member's whole constraint set.
Traces: iotsecuretunneling-open-tunnel-destination-service-name-length#task#1 (cluster of 13: also #task#2, iotsecuretunneling-open-tunnel-destination-service-name-pattern-refused#task#1, iotsecuretunneling-open-tunnel-destination-services-bound#task#1, iotsecuretunneling-open-tunnel-destination-thing-name-length#task#1 and #task#2, iotsecuretunneling-open-tunnel-tag-count-bounds#task#1 and #task#2, iotsecuretunneling-open-tunnel-tag-key-length-bounds#task#2 and #task#3, iotsecuretunneling-open-tunnel-tag-value-over-256-chars-refused#task#1, iotsecuretunneling-open-tunnel-tag-value-pattern#task#3, iotsecuretunneling-open-tunnel-thing-name-pattern#task#1).

Cause 5 of 6 — UntagResource: a list value that violates the list's own @length is summarised as a count instead of being quoted.
AWS: Smithy `UntagResourceRequest.tagKeys` -> `TagKeyList` @length 0..200. A longer list is refused 400 `ValidationException` quoting the submitted list itself: `1 validation error detected: Value '[<key>, <key>, ...]' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200`. Fixed text: the sentence and the bound clause, with the bound (200) taken from the model; the variable part is the comma-separated submitted keys.
Emulator: substitutes a count for the value — `Value '201 items' at 'tagKeys' ...`.
Why: the refusal no longer tells the caller which keys were submitted, and the text differs from AWS for every over-long list.
Fix: the shared constraint-validation renderer must render a collection value as its bracketed, comma-joined elements rather than an `N items` summary.
Traces: iotsecuretunneling-untag-resource-tag-key-count-bounds#task#1 (also iotsecuretunneling-untag-resource-tag-key-length-bounds#task#1 and #task#3, iotsecuretunneling-untag-resource-tag-key-pattern#task#1).

Cause 6 of 6 — ListTagsForResource: the not-found message echoes the whole resource ARN instead of the tunnel id lifted from it.
AWS: Smithy `ListTagsForResourceRequest.resourceArn` -> `AmazonResourceName` @length 1..1011; operation error `ResourceNotFoundException`. When the ARN names no tunnel, AWS's message is `Tunnel <tunnelId> does not exist.` — fixed text `Tunnel ` and ` does not exist.`, with the variable part being the tunnel-id resource part taken from the submitted ARN, NOT the full ARN.
Emulator: answers `Tunnel arn:aws:iot:<region>:<account>:tunnel/<tunnelId> does not exist.`, i.e. it echoes the request's whole ARN as the tunnel id.
Why: a client that parses the id out of the refusal, or asserts the sentence, gets an identifier AWS never reports; it also leaks the account/region partition back into a message that is supposed to name only the resource.
Fix: the not-found path of the ARN-addressed tag handlers (ListTagsForResource / the shared ARN-to-tunnel resolution in the crate's state helpers) must format the message from the parsed tunnel-id resource part. NOTE the resolved issue 20261029T071638Z-iotsecuretunneling-listtagsforresource-error-response.md changed this helper in the opposite direction; it does not cover this divergence.
Traces: iotsecuretunneling-list-tags-for-resource-arn-length-bounds#task#2 (also #task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 (29 fixtures, 114 steps, 84 passed, 30 mismatched). All six causes compare expected vs actual on $.message with matching HTTP status.

Cause 1 (CloseTunnel, 400 -> 400):
  expected: "1 validation error detected: Value 'sim2real-probe-ist-cid-89eb27d9/bad' at 'tunnelId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-+=:]{1,128}"
  actual:   "... Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-+=:]{1,128}$"

Cause 2 (ListTunnels, 400 -> 400):
  expected: "1 validation error detected: Value 'abc.def' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_=-]{1,4096}"
  actual:   "... pattern: ^[a-zA-Z0-9_=-]{1,4096}$"

Cause 3 (RotateTunnelAccessToken, 400 -> 400):
  expected: "... Value 'BOTH' at 'clientMode' failed to satisfy constraint: Member must satisfy enum value set: [ALL, DESTINATION, SOURCE]"
  actual:   "... enum value set: [SOURCE, DESTINATION, ALL]"

Cause 4 (OpenTunnel, 400 -> 400):
  expected: "... Value '[<service names>]' at 'destinationConfig.services' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9:_-]+]"
  actual:   "... Value '<single service name>' at 'destinationConfig.services.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 5 (UntagResource, 400 -> 400):
  expected: "... Value '[k001, k002, ... k201]' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200"
  actual:   "... Value '201 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200"

Cause 6 (ListTagsForResource, 400 -> 400):
  expected: "Tunnel <tunnelId> does not exist."
  actual:   "Tunnel arn:aws:iot:<region>:<account>:tunnel/<tunnelId> does not exist."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: CloseTunnel with a tunnelId containing a character outside [a-zA-Z0-9_\-+=:] (fixture iotsecuretunneling-close-tunnel-id-pattern, step task#1) and compare $.message.
3. Cause 2: ListTunnels with nextToken='abc.def' (fixture iotsecuretunneling-list-tunnels-next-token-pattern, step task#2), and likewise an out-of-class/over-long thingName.
4. Cause 3: RotateTunnelAccessToken with clientMode='BOTH' (fixture iotsecuretunneling-rotate-tunnel-access-token-client-mode-enum, step task#1).
5. Cause 4: OpenTunnel with a destinationConfig.services element longer than 128 characters (fixture iotsecuretunneling-open-tunnel-destination-service-name-length, step task#1).
6. Cause 5: UntagResource with 201 tagKeys (fixture iotsecuretunneling-untag-resource-tag-key-count-bounds, step task#1).
7. Cause 6: ListTagsForResource with a well-formed tunnel ARN naming no existing tunnel (fixture iotsecuretunneling-list-tags-for-resource-arn-length-bounds, step task#2).
In every case the HTTP status and error code match AWS; only $.message diverges.
