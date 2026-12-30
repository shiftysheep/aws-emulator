Issue-Source: trace-sweep-divergence
Issue-Trace: events-event-bus-resource-policy-cross-account-permission
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-event-bus-resource-policy-cross-account-permission events-list-api-destinations-filter-patterns events-list-api-destinations-next-token-length
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|DescribeEventBus|2xx->2xx|$.Policy
Issue-Key: events|ListApiDestinations|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: b53f5811db2c41f82f51558f7001565cd4dace15

# events: 2 net-new causes — PutPermission principal rendering and unanchored validation-pattern messages

> _Note: this issue was identified against the code base at commit `b53f5811db2c41f82f51558f7001565cd4dace15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEventBus

## Description
Two net-new wire divergences in the eventbridge (`events`) emulator, both in how a value supplied by the request is rendered back to the client: once in the event-bus resource policy, once in a validation error message.

Cause 1 of 2: an account-id Principal granted with PutPermission is stored/rendered as an IAM root ARN instead of the bare 12-digit account id (fixture events-event-bus-resource-policy-cross-account-permission, step task#4, DescribeEventBus).

AWS: PutPermissionRequest.Principal is modelled as a string of length 1..12 with pattern ^(\d{12}|\*)$ and is documented as "The 12-digit Amazon Web Services account ID that you are permitting to put events to your default event bus. Specify \"*\" to permit any account to put events to your default event bus." (Smithy: PutPermission input member Principal, com.amazonaws.eventbridge). The statement EventBridge adds to the bus resource policy — read back as the `Policy` member of DescribeEventBus (HTTP 200) — carries that value verbatim: an account grant is rendered `"Principal": {"AWS": "<the 12-digit account id from the request>"}` (the fixed text is the `AWS` key; the value comes from the request), and a wildcard grant is the scalar `"Principal": "*"`. The modelled pattern cannot even express an ARN, so the account id is the only thing the policy can faithfully echo.

Emulator: DescribeEventBus answers 200, but the statement's principal is the expanded root ARN — `"Principal": {"AWS": "arn:aws:iam::<account-id>:root"}` where AWS serves `"Principal": {"AWS": "<account-id>"}`. Every other field of the statement (Sid, Effect, Action, Resource) matches; only $.Policy diverges on the principal rendering.

Why: a client that reads the bus policy back to compare it with what it granted — idempotent re-grant logic, IaC drift detection, policy diffing, or any code that indexes statements by principal account id — never finds the account id string it wrote, so the grant reads as absent or changed on every poll and a converging controller re-issues PutPermission forever.

Fix: the eventbridge PutPermission handler's policy-statement construction (and/or the DescribeEventBus `Policy` serializer that renders stored statements) in the events service crate — persist/emit the Principal exactly as supplied: the bare 12-digit account id under the `AWS` key, the scalar `"*"` for a wildcard, with no ARN expansion.

Related: the open behavioral issue "events: PutPermission stores an account-id principal as an IAM root ARN, so the bus policy never carries the bare 12-digit account id" (20261225T180141Z-events-putpermission-stores-an-account-id-principal-as--r2.md) describes the same root cause but carries no wire replay key, so this cause is filed here with its fixture/step binding; fixing one should close both.

Traces: events-event-bus-resource-policy-cross-account-permission#task#4 (mismatch, $.Policy).

Cause 2 of 2: the ValidationException message for a pattern violation reproduces the regular expression with its ^ and $ anchors stripped (fixture events-list-api-destinations-filter-patterns, step task#6, ListApiDestinations; same cluster also covers events-list-api-destinations-next-token-length steps task#9/#10/#11).

AWS: ListApiDestinations' ConnectionArn is modelled with length 1..1600 and pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+$ (Smithy: ListApiDestinations input member ConnectionArn / shape ConnectionArn). A value that fails it is refused with HTTP 400 and __type ValidationException whose message follows the standard AWS constraint-violation template: "<n> validation error detected: Value '<the value from the request>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the pattern exactly as the model states it>". The fixed text is " validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the violation count, the rejected value and the member name from the request, and the pattern string taken from the model — including its leading ^ and trailing $.

Emulator: the status (400), __type and the rest of the sentence are right, but the pattern it quotes is the model's pattern with the anchors removed: it emits "...Member must satisfy regular expression pattern: arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+" where AWS emits "...pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+$". This is systematic, not specific to one member: the anchors are being dropped wherever a @pattern trait is rendered into a constraint message, so every pattern-violation message in the service is one character short at each end.

Why: the message is a documented part of the error contract. Clients and test suites that assert on the constraint text, surface it to users, or parse the quoted pattern to pre-validate input locally get a pattern that is strictly weaker than the service's — an unanchored match accepts values with leading or trailing garbage — so client-side revalidation disagrees with the server.

Fix: the shared @pattern constraint-validation/message formatter used by the events service's request validation (the code that renders "Member must satisfy regular expression pattern: ...") — quote the model's pattern string verbatim rather than the anchor-stripped form the matcher was compiled from.

Traces: events-list-api-destinations-filter-patterns#task#6 (mismatch, $.message), plus events-list-api-destinations-next-token-length#task#9, #task#10, #task#11 in the same cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1750 steps, 6 mismatched):

Cause 1 — fixture events-event-bus-resource-policy-cross-account-permission, step task#4, DescribeEventBus, expected 200 / actual 200, key $.Policy:
  expected: {"Version":"2012-10-17","Statement":[{"Sid":"<sid>","Effect":"Allow","Principal":{"AWS":"111122223333"},"Action":"events:PutEvents","Resource":"arn:aws:events:<region>:<account>:event-bus/<bus>"}]}
  actual:   {"Version":"2012-10-17","Statement":[{"Sid":"<sid>","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"events:PutEvents","Resource":"arn:aws:events:<region>:<account>:event-bus/<bus>"}]}
  (111122223333 is the documentation account id this run passed as Principal; the requirement is the account id from the request, not that literal value.)
  Model citation: Smithy PutPermissionRequest.Principal — length 1..12, pattern ^(\d{12}|\*)$, "The 12-digit Amazon Web Services account ID ... Specify \"*\" to permit any account".

Cause 2 — fixture events-list-api-destinations-filter-patterns, step task#6, ListApiDestinations, expected 400 / actual 400, key $.message:
  expected: "1 validation error detected: Value '<connection arn>' at 'connectionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws([a-z]|\\-)*:events:([a-z]|\\d|\\-)*:([0-9]{12})?:connection\\/[\\.\\-_A-Za-z0-9]+\\/[\\-A-Za-z0-9]+$"
  actual:   "1 validation error detected: Value '<connection arn>' at 'connectionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws([a-z]|\\-)*:events:([a-z]|\\d|\\-)*:([0-9]{12})?:connection\\/[\\.\\-_A-Za-z0-9]+\\/[\\-A-Za-z0-9]+"
  Difference: the leading ^ and trailing $ of the quoted pattern are missing. Same cluster: events-list-api-destinations-next-token-length#task#9, #task#10, #task#11.
  Model citation: Smithy ListApiDestinations input member ConnectionArn — length 1..1600, pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+$.

## Steps to Reproduce
Cause 1 (fixture events-event-bus-resource-policy-cross-account-permission, step task#4):
1. CreateEventBus(Name=<bus>).
2. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="<12-digit account id>", StatementId="<sid>").
3. DescribeEventBus(Name=<bus>) and json-parse the Policy member.
4. Observe the statement's Principal is {"AWS": "arn:aws:iam::<account id>:root"}; AWS returns {"AWS": "<account id>"} — the bare account id exactly as the request supplied it.

Cause 2 (fixture events-list-api-destinations-filter-patterns, step task#6):
1. Call ListApiDestinations with a ConnectionArn that violates the modelled pattern (e.g. a connection ARN with no "/<connection-id>" suffix).
2. Observe HTTP 400 / __type ValidationException, and read the message.
3. The quoted regular expression is missing its leading ^ and trailing $; AWS quotes the model's pattern verbatim, anchors included. Reproduces identically on events-list-api-destinations-next-token-length steps task#9, task#10 and task#11.
