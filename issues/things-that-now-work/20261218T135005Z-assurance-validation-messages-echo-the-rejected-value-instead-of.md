Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-environment-lookup-and-paging-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-environment-lookup-and-paging-refusals assurance-list-environments-page-size-bounds assurance-evidence-list-filters-and-pages assurance-list-inbound-invitations-filter-and-page-bounds assurance-list-outbound-invitations-unknown-environment assurance-list-permission-set-assignments-refusals assurance-batch-get-comment-own-and-missing-keys assurance-project-filter-limit-name-pattern-and-paging assurance-assign-permission-set-unknown-environment assurance-list-frameworks-custom-versions-and-paging
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|ListEnvironments|4xx->4xx|$.message
Issue-Key: assurance|ListEvidence|4xx->4xx|$.message
Issue-Key: assurance|ListInboundInvitations|4xx->4xx|$.message
Issue-Key: assurance|ListOutboundInvitations|4xx->4xx|$.message
Issue-Key: assurance|ListPermissionSetAssignments|4xx->4xx|$.message
Issue-Key: assurance|BatchGetComment|4xx->4xx|$.message
Issue-Key: assurance|CreateProject|4xx->4xx|$.message
Issue-Key: assurance|AssignPermissionSet|4xx->4xx|$.message
Issue-Key: assurance|ListFrameworks|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# Validation messages echo the rejected value instead of AWS's value-less text

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEnvironments

## Description
This emulator renders AWS Assurance constraint-violation ValidationException messages with a `Value '<rejected value>' at '<member>'` prefix. For this service AWS emits the value-less form `Value at '<member>' failed to satisfy constraint: ...`. The fixed text of the message is `N validation error(s) detected: Value at '<member>' failed to satisfy constraint: <constraint clause>`; the only variable parts are the member name, the constraint clause's limit/value-set, and the error count. The rejected value is NOT part of the template for this service. 9 causes, all the same rendering bug, one per constrained member family.

Cause 1 of 9 — ListEnvironments.maxResults below range.
AWS: Smithy: ListEnvironments.maxResults @range min 1 max 1000; error ValidationException (httpError 400). Recorded response 400 with message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: 400 with "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" — the rejected value is injected.
Why: clients and tests that match the AWS message text (or diff against recorded AWS responses) see an unexpected message for a correctly-rejected request.
Fix: the shared request-validation message formatter for this service (the component that renders range/length/pattern/enum violations).
Traces: assurance-environment-lookup-and-paging-refusals#task#5, #task#6; assurance-list-environments-page-size-bounds#task#2, #task#3.

Cause 2 of 9 — ListEvidence.maxResults below range. Same AWS/Emulator divergence as cause 1 on member 'maxResults'. Traces: assurance-evidence-list-filters-and-pages#task#10.

Cause 3 of 9 — ListInboundInvitations.maxResults below range. Same divergence. Traces: assurance-list-inbound-invitations-filter-and-page-bounds#task#3, #task#4, #task#5.

Cause 4 of 9 — ListOutboundInvitations.maxResults above range. AWS message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"; emulator prefixes "Value '1001' at". Traces: assurance-list-outbound-invitations-unknown-environment#task#2, #task#3, #task#4.

Cause 5 of 9 — ListPermissionSetAssignments.maxResults above range. Same as cause 4. Traces: assurance-list-permission-set-assignments-refusals#task#2, #task#3.

Cause 6 of 9 — BatchGetComment.keys below minimum list length.
AWS: expected "1 validation error detected: Value at 'keys' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: "Value '0 items' at 'keys' ..." — it renders a collection's size as a pseudo-value `N items`, which AWS never emits.
Traces: assurance-batch-get-comment-own-and-missing-keys#task#14.

Cause 7 of 9 — CreateProject.resourceFilters above maximum list length. Smithy: CreateProject.resourceFilters -> ResourceFiltersList @length max 10. AWS: "1 validation error detected: Value at 'resourceFilters' failed to satisfy constraint: Member must have length less than or equal to 10"; emulator emits "Value '11 items' at 'resourceFilters' ...". Traces: assurance-project-filter-limit-name-pattern-and-paging#task#3, #task#6.

Cause 8 of 9 — AssignPermissionSet.principalType not in enum. AWS: "1 validation error detected: Value at 'principalType' failed to satisfy constraint: Member must satisfy enum value set: [USER, GROUP]"; emulator emits "Value 'ROLE' at 'principalType' ...". Traces: assurance-assign-permission-set-unknown-environment#task#2, #task#3.

Cause 9 of 9 — ListFrameworks.type not in enum. Two defects in one message: the rejected value is echoed, AND the enum value set is listed in the emulator's internal order. AWS: "1 validation error detected: Value at 'type' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM, MANAGED]"; emulator: "Value 'SHARED' at 'type' failed to satisfy constraint: Member must satisfy enum value set: [MANAGED, CUSTOM]". The value set must be rendered in the order AWS reports it, not the model's declaration order. Traces: assurance-list-frameworks-custom-versions-and-paging#task#8, #task#9.

## Evidence
Representative (cause 1), fixture assurance-environment-lookup-and-paging-refusals step task#5, ListEnvironments, status 400 expected and 400 received, body $.message:
  expected: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  actual:   "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
Identical expected-vs-actual shape on BatchGetComment ('0 items'), CreateProject ('11 items'), AssignPermissionSet ('ROLE'), ListFrameworks ('SHARED' plus value-set order [MANAGED, CUSTOM] vs [CUSTOM, MANAGED]), ListEvidence / ListInboundInvitations / ListOutboundInvitations / ListPermissionSetAssignments (maxResults). 22 fixture steps across 9 clusters.

## Steps to Reproduce
1. Replay fixture assurance-environment-lookup-and-paging-refusals and run step task#5: ListEnvironments with maxResults=0.
2. Observe the 400 ValidationException message contains "Value '0' at 'maxResults'" instead of "Value at 'maxResults'".
3. Repeat for the other 8 causes' fixtures/steps listed in the description (BatchGetComment with an empty keys list, CreateProject with 11 resourceFilters, AssignPermissionSet with principalType=ROLE, ListFrameworks with type=SHARED, and the maxResults bounds on ListEvidence / ListInboundInvitations / ListOutboundInvitations / ListPermissionSetAssignments).
