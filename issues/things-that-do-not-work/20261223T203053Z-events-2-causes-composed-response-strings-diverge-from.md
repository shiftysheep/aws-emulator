Issue-Source: trace-sweep-divergence
Issue-Trace: events-list-archives-event-source-arn-pattern-edge
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-list-archives-event-source-arn-pattern-edge events-put-permission-action-length-bound events-put-permission-event-bus-name-length-bounds events-remove-permission-statement-and-bus-name-character-sets events-remove-permission-statement-id-and-bus-name-length-edges
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|ListArchives|4xx->4xx|$.message
Issue-Key: events|DescribeEventBus|2xx->2xx|$.Policy
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: c1dcf3745d28200d5581a960192f296fe152ae9f

# events: 2 causes — composed response strings diverge from AWS (ListArchives pattern clause anchors, event-bus policy Principal)

> _Note: this issue was identified against the code base at commit `c1dcf3745d28200d5581a960192f296fe152ae9f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListArchives

## Description
Two net-new root causes in the EventBridge (events) wire surface. Both are strings the emulator COMPOSES into a response body — a validation-refusal clause and a resource-policy document — rendered in the emulator's own form rather than in the form AWS emits. Six replayed fixture steps across ListArchives, PutPermission/RemovePermission and DescribeEventBus. Numbered so each is closed on its own; BOTH causes must be re-replayed before this issue is submitted.

Cause 1 of 2: the pattern clause of a ListArchives validation refusal quotes EventSourceArn's regular expression with its leading ^ and trailing $ stripped.
AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json): ListArchives.EventSourceArn -> EventBusArn @length 1..1600 @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$ ; ListArchives models only InternalException (500) and ResourceNotFoundException (400) and no input-constraint error, so a member-constraint violation travels on the protocol ValidationException channel. Recorded behavior: the refusal is 400 with the message "1 validation error detected: Value '<the value the request carried>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$". The FIXED text is the whole "N validation error(s) detected: Value ... at ... failed to satisfy constraint: Member must satisfy regular expression pattern: ..." frame AND the quoted pattern, which for this ARN-typed member is quoted WITH both anchors; the only VARIABLE part is the value echoed from the request (the recorded ARN is a per-run probe value) and the member name taken from the request shape.
Emulator: same status (400) and the same frame, but the quoted pattern is the anchorless "arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+" — the ^ and the $ are both missing ($.message value_mismatch, status 400 on both sides, divergence_key service=events|ListArchives|status=400->400|keys=$.message).
Hypothesis: the shared clause renderer normalizes every @pattern it quotes by dropping surrounding anchors.
Related-but-not-covering open issues (named here because neither carries a replay key for this ListArchives cluster, which the replay reports with owned_by empty): 20261220T183612Z-events-4-causes-modeled-member-constraints-unenforced-or.md Cause 1 records the same anchor-stripping for CreateArchive.EventSourceArn and ListReplays.EventSourceArn and explicitly ASSERTS that the ListArchives.EventSourceArn cluster is covered by 20261210T165808Z-events-6-causes-refusal-wording-clause-order-bus.md — it is not; that cluster is unowned and is refiled here. That second issue also records that AWS quotes RuleName's pattern WITHOUT anchors, so this cannot be fixed by globally re-adding anchors: the renderer must reproduce each member's pattern exactly as AWS quotes it for that member.
Why: the error message is a requirement. A client or conformance test that matches the refusal text, or that re-uses the quoted pattern to pre-validate EventSourceArn locally, receives a regex that is NOT the one the service enforces — an unanchored pattern accepts any value with a matching substring, so client-side pre-validation built from the message silently admits values the service refuses.
Fix: the shared request-boundary constraint validator that renders the "N validation error(s) detected" message for this service — quote the member's pattern as AWS quotes it (anchors preserved for the ARN-typed EventBusArn/ArchiveArn members), rather than stripping anchors from every pattern.
Traces: events-list-archives-event-source-arn-pattern-edge#task#4 and #task#5 (ListArchives).

Cause 2 of 2: a grant installed by PutPermission records its Principal as the bare 12-digit account id, where AWS normalizes it into the account's root IAM ARN, so the policy DescribeEventBus reports is not the document AWS would report.
AWS: Smithy: PutPermission.Principal -> Principal @length 1..12 @pattern ^(\d{12}|\*)$, documented as "The 12-digit Amazon Web Services account ID that you are permitting to put events to your default event bus"; DescribeEventBus.Policy is modeled only as String, so the model does not state the rendering — recorded behavior only for the document's shape. The recording shows that after PutPermission with a 12-digit Principal, DescribeEventBus answers 200 with Policy = {"Version":"2012-10-17","Statement":[{"Sid":"<the StatementId from the request>","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<the account id from the request>:root"},"Action":"<the Action from the request>","Resource":"<the ARN of the addressed event bus>"}]}. The FIXED parts are the "Version":"2012-10-17" envelope, the "Effect":"Allow", the Principal key "AWS", and the arn:aws:iam::<account>:root TEMPLATE; the VARIABLE parts are the Sid, Action and account id taken from the request and the Resource ARN composed from the emulator's region/account and the addressed bus name (the recorded ids and bus names are per-run probe values).
Emulator: the same 200 and the same envelope, but Principal is rendered as {"AWS":"<account id>"} — the bare account id instead of arn:aws:iam::<account id>:root ($.Policy value_mismatch, status 200 on both sides, divergence_key service=events|DescribeEventBus|status=200->200|keys=$.Policy). The grant is assembled by crate::state::permission_statement(&sid, &action, &principal, &resource, condition), called from the PutPermission handler, which stores the Principal value verbatim.
Why: the policy document is the authoritative answer to "who may publish to this bus". A client that parses Policy to evaluate or display the grant, that diffs the reported policy against the document it intends to install, or that round-trips DescribeEventBus.Policy back through PutPermission's Policy parameter, sees a Principal in a form AWS never emits — so a diff reports a spurious change on every reconciliation, and an IAM-policy parser that expects a principal ARN fails to resolve the bare digits.
Fix: the events state layer's policy-statement construction (crate::state::permission_statement and the BusPolicy document serializer it feeds) — normalize a 12-digit Principal into the account's root IAM ARN when the statement is built or rendered, leaving "*" as-is.
Traces: events-put-permission-action-length-bound#task#5, events-put-permission-event-bus-name-length-bounds#task#3, events-remove-permission-statement-and-bus-name-character-sets#task#5, events-remove-permission-statement-id-and-bus-name-length-edges#task#4 (all DescribeEventBus readbacks).

Bootstrap gate: get_bootstrap_status() reports NO pending services at all (it lists crate tokens such as service-com-amazonaws-eventbridge-awsevents rather than the wire's 'events' token), and the corpus replayed 1733/1750 steps green against a serving emulator (bootstrap_signal false, emulator_up true), so both causes are fidelity findings on a stood-up service.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, steps_total 1750, steps_passed 1733, steps_mismatched 17, steps_blocked 0, steps_errored 0, score_pct 99.0, bootstrap_signal false, divergence_count 10. Of the 10 clusters, 8 carry a non-empty owned_by and are NOT refiled here; the two below have stub_path empty and owned_by empty (net-new, unowned).

Cause 1 — fixture events-list-archives-event-source-arn-pattern-edge, step task#4 (ListArchives), status 400 on both sides; affected_count 2 (task#4, task#5):
  $.message value_mismatch — expected "1 validation error detected: Value '<the malformed event-bus ARN the request carried>' at 'eventSourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$", got the identical string with the pattern rendered as "arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+" (leading ^ and trailing $ both removed).
  divergence_key: service=events|ListArchives|status=400->400|keys=$.message
  (The recorded probe value was an ARN whose 'event-bus' segment ran into the bus name with no '/' separator, so the @pattern genuinely fails; the ARN itself is a per-run probe value. The frame and the quoted pattern are the requirement.)

Cause 2 — fixture events-put-permission-action-length-bound, step task#5 (DescribeEventBus), status 200 on both sides; affected_count 4 (events-put-permission-action-length-bound#task#5, events-put-permission-event-bus-name-length-bounds#task#3, events-remove-permission-statement-and-bus-name-character-sets#task#5, events-remove-permission-statement-id-and-bus-name-length-edges#task#4):
  $.Policy value_mismatch — expected '{"Version":"2012-10-17","Statement":[{"Sid":"<statement id>","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"events:PutEvents","Resource":"arn:aws:events:<region>:<account>:event-bus/<bus>"}]}', got the identical document with '"Principal":{"AWS":"<account>"}' — the bare 12-digit account id in place of the root IAM ARN. Every other member of the statement (Sid, Effect, Action, Resource) matches.
  divergence_key: service=events|DescribeEventBus|status=200->200|keys=$.Policy
  Emulator code path: services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_permission.rs:270-276 calls crate::state::permission_statement(&sid, &action, &principal, &resource, condition) with the request's Principal verbatim; the stored statement is what DescribeEventBus later renders as Policy.
  (The account id, bus name and statement id in the recording are per-run probe values; the arn:aws:iam::<account>:root TEMPLATE is the requirement.)

Smithy model consulted: services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json — ListArchives (NamePrefix -> ArchiveName @length 1..48 @pattern ^[\.\-_A-Za-z0-9]+$, EventSourceArn -> EventBusArn @length 1..1600 @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$, NextToken @length 1..2048, Limit 1..100; errors InternalException 500 / ResourceNotFoundException 400 only), PutPermission (EventBusName -> NonPartnerEventBusName @length 1..256 @pattern ^[\.\-_A-Za-z0-9]+$, Action @length 1..64 @pattern ^events:[a-zA-Z]+$, Principal @length 1..12 @pattern ^(\d{12}|\*)$, StatementId @length 1..64 @pattern ^[a-zA-Z0-9-_]+$, Condition, Policy -> String; errors ConcurrentModification/Internal/OperationDisabled/PolicyLengthExceeded/ResourceNotFound), DescribeEventBus (Name -> EventBusNameOrArn @length 1..1600; output Policy -> String, with no modeled rendering of the document).

## Steps to Reproduce
Cause 1 (ListArchives pattern clause loses its anchors):
1. Call ListArchives with EventSourceArn set to an event-bus ARN whose resource portion contains NO '/' separator, e.g. 'arn:aws:events:<region>:<account>:event-bus<busName>' (the 'event-bus' segment run into the bus name).
2. Expect 400 ValidationException whose clause quotes the pattern WITH its anchors: "1 validation error detected: Value '<that value>' at 'eventSourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$".
3. Observe the same status and frame but with the pattern rendered anchorless: "...pattern: arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+".
4. Control (must keep passing): a refusal quoting RuleName's pattern is quoted WITHOUT anchors by AWS, so the fix must be per-member, not a global re-anchoring.

Cause 2 (event-bus policy Principal is not normalized to the root ARN):
1. CreateEventBus Name=<a bus name>.
2. PutPermission EventBusName=<that bus> StatementId=<a valid sid> Action='events:PutEvents' Principal=<the emulator's own 12-digit account id>.
3. DescribeEventBus Name=<that bus> — expect 200 with Policy = {"Version":"2012-10-17","Statement":[{"Sid":"<sid>","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"events:PutEvents","Resource":"arn:aws:events:<region>:<account>:event-bus/<bus>"}]}.
4. Observe 200 with the same document except '"Principal":{"AWS":"<account>"}' — the bare account id instead of the root IAM ARN.
5. Repeat with Principal='*' — that value is NOT an account id and must stay rendered as "*".
6. Repeat after RemovePermission of a different statement id (the readback path the remove-permission fixtures exercise) — the surviving statement still reports the bare account id.
