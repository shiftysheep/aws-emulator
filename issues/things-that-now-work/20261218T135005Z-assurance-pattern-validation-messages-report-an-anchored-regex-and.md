Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-delete-invitation-unknown-environment
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-delete-invitation-unknown-environment assurance-environment-create-get-list-delete-lifecycle assurance-environment-name-and-description-length-bounds assurance-get-resource-activities-query-results-refusals assurance-revoke-permission-set-refusals assurance-start-resource-activities-query-refusals assurance-get-invitation-unknown-environment
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|DeleteInvitation|4xx->4xx|$.message
Issue-Key: assurance|CreateEnvironment|4xx->4xx|$.message
Issue-Key: assurance|GetResourceActivitiesQueryResults|4xx->4xx|$.message
Issue-Key: assurance|RevokePermissionSet|4xx->4xx|$.message
Issue-Key: assurance|StartResourceActivitiesQuery|4xx->4xx|$.message
Issue-Key: assurance|GetInvitation|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# Pattern validation messages report an anchored regex and misordered errors

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteInvitation

## Description
For @pattern violations, AWS Assurance reports the constraint as `Member must satisfy regular expression pattern: <pattern>` where <pattern> is the pattern WITHOUT the `^`/`$` anchors the Smithy trait carries, and without the rejected value. This emulator reports the raw anchored trait value and prefixes the rejected value; on one operation it also reports the pattern it actually enforces rather than the modeled one, and it orders multiple validation errors by its own evaluation order rather than AWS's. 6 causes.

Cause 1 of 6 — DeleteInvitation.inviteeAccountId pattern.
AWS: Smithy: DeleteInvitation.inviteeAccountId @pattern ^[0-9]{12}$; error ValidationException (400). Recorded message: "1 validation error detected: Value at 'inviteeAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}" — fixed text apart from the member name and the un-anchored pattern.
Emulator: "1 validation error detected: Value 'abcdefghijkl' at 'inviteeAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]{12}$".
Why: a client that surfaces or matches the constraint text gets a different pattern string than AWS publishes, and the value echo leaks input back into a message AWS keeps value-free.
Fix: the shared request-validation message formatter (pattern branch) — strip the anchors and drop the value prefix.
Traces: assurance-delete-invitation-unknown-environment#task#3, #task#4.

Cause 2 of 6 — CreateEnvironment.environmentName pattern. Smithy: EnvironmentName @pattern ^[a-zA-Z0-9._-]+$. AWS: "... Member must satisfy regular expression pattern: [a-zA-Z0-9._-]+"; emulator: "Value '<name with a space>' at 'environmentName' ... pattern: ^[a-zA-Z0-9._-]+$". Traces: assurance-environment-create-get-list-delete-lifecycle#task#6; assurance-environment-name-and-description-length-bounds#task#3, #task#4.

Cause 3 of 6 — GetResourceActivitiesQueryResults.queryId pattern. AWS: "... pattern: [A-Za-z0-9_-]+"; emulator echoes the value and the anchored form ^[A-Za-z0-9_-]+$. Traces: assurance-get-resource-activities-query-results-refusals#task#2, #task#3.

Cause 4 of 6 — RevokePermissionSet.assignmentId pattern. AWS: "... pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_:/.]*"; emulator echoes the value and ^[a-zA-Z0-9][a-zA-Z0-9\\-_:/.]*$. Traces: assurance-revoke-permission-set-refusals#task#2, #task#3.

Cause 5 of 6 — StartResourceActivitiesQuery.actorArn pattern is the WRONG pattern, not merely anchored. AWS reports `Member must satisfy regular expression pattern: arn:[^\\s#\\u0000-\\u001F\\u007F-\\u00A0\\u2028\\u2029]+`; the emulator reports `^arn:.+$`, i.e. it validates with a looser substitute pattern and publishes that substitute. Both the enforced rule and the reported text must be the modeled ARN pattern. Traces: assurance-start-resource-activities-query-refusals#task#2, #task#3.

Cause 6 of 6 — GetInvitation.inviteeAccountId: multiple violations reported in the wrong order. AWS reports pattern before length: "2 validation errors detected: Value at 'inviteeAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}; Value at 'inviteeAccountId' failed to satisfy constraint: Member must have length greater than or equal to 12". The emulator reports length first and also echoes the value and anchors. When one member violates several constraints the clauses must be joined with '; ' in AWS's order (pattern, then length). Traces: assurance-get-invitation-unknown-environment#task#4.

## Evidence
Representative (cause 1), fixture assurance-delete-invitation-unknown-environment step task#3, DeleteInvitation, status 400 expected and 400 received, body $.message:
  expected: "1 validation error detected: Value at 'inviteeAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}"
  actual:   "1 validation error detected: Value 'abcdefghijkl' at 'inviteeAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]{12}$"
Cause 5 evidence: expected pattern "arn:[^\\s#\\u0000-\\u001F\\u007F-\\u00A0\\u2028\\u2029]+", actual "^arn:.+$".
Cause 6 evidence: expected "2 validation errors detected: ... pattern: [0-9]{12}; ... length greater than or equal to 12", actual reports the length clause first. 12 fixture steps across 6 clusters.

## Steps to Reproduce
1. Replay fixture assurance-delete-invitation-unknown-environment step task#3: DeleteInvitation with inviteeAccountId='abcdefghijkl'.
2. Observe the 400 message carries the anchored pattern ^[0-9]{12}$ and the echoed value.
3. Repeat for CreateEnvironment (name containing a space), GetResourceActivitiesQueryResults (queryId='query.id'), RevokePermissionSet (assignmentId='-leading-hyphen'), StartResourceActivitiesQuery (actorArn='role/not-an-arn'), and GetInvitation (inviteeAccountId='12345678901', which violates both pattern and length).
