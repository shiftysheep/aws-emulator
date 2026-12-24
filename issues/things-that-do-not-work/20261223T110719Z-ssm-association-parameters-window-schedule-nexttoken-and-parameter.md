Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-create-association-compliance-enum-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-create-association-compliance-enum-edges ssm-update-association-compliance-enum-edges ssm-maintenance-window-schedule-window-id-and-targets-length ssm-put-parameter-advanced-tier-policy-attribute-refusals
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|CreateAssociation|2xx->2xx|$.AssociationDescription.Parameters.AssociationId[*]
Issue-Key: ssm|DescribeAssociation|2xx->2xx|$.AssociationDescription.Parameters.AssociationId[*]
Issue-Key: ssm|UpdateAssociation|2xx->2xx|$.AssociationDescription.Parameters.AssociationId[*]
Issue-Key: ssm|ListAssociationVersions|2xx->2xx|$.AssociationVersions[*]
Issue-Key: ssm|DescribeMaintenanceWindowSchedule|2xx->2xx|$.NextToken
Issue-Key: ssm|DescribeParameters|2xx->2xx|$.Parameters[*].Policies[*]
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1a6290f839086cfb967d6d177c8e68df35c0b295

# ssm association parameters, window schedule NextToken and parameter policy text diverge (3 causes)

> _Note: this issue was identified against the code base at commit `1a6290f839086cfb967d6d177c8e68df35c0b295`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssociation

## Description
Three net-new wire divergences in the SSM emulator, all of them 200-OK responses whose body carries a wrong or missing value. They are bundled because they share a service and all three live in response projection/state rather than in validation. A fixer must close ALL THREE causes before submitting.

None of these is covered by an existing open issue. The adjacent open SSM issues (20261209T123728Z-ssm-input-validation-absent-refusals-aws-returns-400.md, 20261219T095403Z-ssm-more-validation-refusal-defects-wrong-pattern-text.md, 20261220T005249Z-ssm-document-inventory-schema-and-automation-reads-serve.md, 20261222T170731Z-ssm-4-net-new-wire-divergences-listdocuments-catalog.md) cover refusal wording, catalog seeding and document metadata, not the three causes below; the replay reports these six clusters with an empty owned_by.

=== Cause 1 of 3: the association document parameter named AssociationId is stored and returned as an empty string ===
Operations: CreateAssociation, DescribeAssociation, UpdateAssociation, ListAssociationVersions.

AWS: recorded behavior only. The Smithy model types AssociationDescription.Parameters as com.amazonaws.ssm#Parameters, a sensitive map of ParameterName -> ParameterValueList (list of ParameterValue); it states nothing about how a particular parameter name is populated. The recordings show that for an association created against a document that declares a parameter named `AssociationId`, every read of the association reports that parameter's single value as the association's own AssociationId — a UUID identical to AssociationDescription.AssociationId. DescribeAssociation reports `Parameters.AssociationId[0] == 'ec1fb715-d937-47cd-9ebe-6d5b60886476'`, which is that fixture's AssociationId; UpdateAssociation reports `Parameters.AssociationId[0] == 'c6ef8a9c-bd92-4598-9d39-3ab34f8dfa2c'`, likewise that association's id, and ListAssociationVersions repeats the same value inside AssociationVersions[1].Parameters. On CreateAssociation the recorded value is variable, so the fixture asserts only that a value is present and shaped. Hypothesis: SSM auto-populates a document parameter whose name is `AssociationId` with the id it just minted for the association (the same convention AWS-GatherSoftwareInventory relies on for its associationId parameter), rather than echoing what the caller sent.

Emulator: returns the empty string for that parameter value on every one of those reads — `$.AssociationDescription.Parameters.AssociationId[0]` is `''` on CreateAssociation (fixture ssm-create-association-compliance-enum-edges#task#4, 200/200), `''` where AWS gives `ec1fb715-d937-47cd-9ebe-6d5b60886476` on DescribeAssociation (same fixture, task#5), `''` where AWS gives `c6ef8a9c-bd92-4598-9d39-3ab34f8dfa2c` on UpdateAssociation (ssm-update-association-compliance-enum-edges#task#6), and `Parameters: {'AssociationId': ['']}` inside AssociationVersions[1] on ListAssociationVersions (same fixture, task#8). The status is 200 in every case and every other member of the structure matches, so the association record itself is built correctly — only this parameter value is blank. The blank is persisted, not a projection artifact: it survives into the stored association version, which is why ListAssociationVersions repeats it.

Why: a client that reads back its association to discover which parameter values the service resolved gets an empty string. Any downstream consumer that feeds Parameters['AssociationId'] on to a document execution, a compliance join, or an inventory correlation receives an empty identifier instead of the association's UUID, so the correlation silently drops. Because the empty value is also written into the association version history, re-reading an older version never recovers the real value.

Fix: the CreateAssociation/UpdateAssociation handler's association-state construction — the step that resolves document parameter values before the association record is persisted. The resolved value must be written into the stored association (and therefore into each association version), so that CreateAssociation, DescribeAssociation, UpdateAssociation and ListAssociationVersions all project the same non-empty value. No change to the serializer is needed; the state is already shaped right.

Traces: ssm-create-association-compliance-enum-edges#task#4 (CreateAssociation), ssm-create-association-compliance-enum-edges#task#5 (DescribeAssociation), ssm-update-association-compliance-enum-edges#task#6 (UpdateAssociation), ssm-update-association-compliance-enum-edges#task#8 (ListAssociationVersions).

=== Cause 2 of 3: DescribeMaintenanceWindowSchedule omits NextToken ===
Operation: DescribeMaintenanceWindowSchedule.

AWS: Smithy: DescribeMaintenanceWindowSchedule output declares members ScheduledWindowExecutions (ScheduledWindowExecutionList) and NextToken, and the operation carries @paginated with inputToken=NextToken, outputToken=NextToken, items=ScheduledWindowExecutions, pageSize=MaxResults. The recording shows AWS returning a NextToken alongside the page of ScheduledWindowExecutions for a window-id-and-targets query (the token's value is per-run, so the fixture asserts only that the member is present and shaped). This is the expected shape for this operation: the schedule is an open-ended projection of future occurrences, so a page is followed by a continuation token rather than terminating.

Emulator: omits the NextToken member entirely from the 200 response — `$.NextToken: missing (expected '<shaped-not-asserted>', got None)` at ssm-maintenance-window-schedule-window-id-and-targets-length#task#4. The ScheduledWindowExecutions page itself matches.

Why: a paginating client drives this operation until NextToken is absent. With the member never emitted, every caller concludes the first page is the entire schedule and stops, so it sees only the first batch of scheduled executions and can never walk forward through later occurrences. An SDK paginator terminates after one iteration, and code that asserts a token is returned fails.

Fix: the DescribeMaintenanceWindowSchedule handler's pagination logic — it must mint and emit the continuation token for this operation the way the @paginated contract requires, instead of returning a single unterminated page with no token.

Traces: ssm-maintenance-window-schedule-window-id-and-targets-length#task#4.

=== Cause 3 of 3: parameter policy PolicyText is re-serialized instead of round-tripped verbatim ===
Operation: DescribeParameters (policy text originating from PutParameter).

AWS: Smithy: ParameterInlinePolicy.PolicyText targets com.amazonaws.ssm#String and is documented as "The JSON text of the policy." — an opaque string member, not a timestamp and not a structured shape. Parameter Store therefore stores and returns the policy document as the caller wrote it; the Timestamp attribute inside an Expiration policy is a value carried inside that JSON text, not a modeled timestamp the service may reformat. The recording shows the Expiration policy coming back with the Timestamp attribute exactly as submitted, in bare second precision (`..."Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}`), with PolicyType `Expiration` and PolicyStatus `Pending`.

Emulator: returns the same policy with the Timestamp attribute rewritten to millisecond precision — `$.Parameters[0].Policies[0]` comes back with PolicyText `{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00.000Z"}}` where AWS returns `{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}` (ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#8, 200/200). PolicyType and PolicyStatus match; only the embedded text differs, which shows the policy JSON is being parsed into a timestamp and re-emitted in the emulator's own instant format rather than preserved. The fixed part of the requirement is that PolicyText is byte-identical to what the caller submitted; the submitted instant itself (here an expiry far in the future) is a request value, not part of the requirement.

Why: clients diff, hash or re-submit the policy document they read back. A policy whose text differs from what was written makes an idempotent PutParameter look like a change, breaks any configuration tool that compares desired against actual policy text, and breaks signature/checksum comparisons over the policy string. It also misrepresents precision that the caller never expressed.

Fix: the PutParameter policy state — the policy document must be retained as the opaque string it was submitted as, and DescribeParameters/GetParameter projection must emit that stored string unchanged, instead of normalising the Timestamp attribute through a parse-and-reformat of the embedded value.

Traces: ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 2874 steps, 2765 passed, score 96.2%). Six divergence clusters carry an empty owned_by and an empty stub_path, i.e. they are net-new:

Cause 1 — association document parameter resolved to ''
- ssm-create-association-compliance-enum-edges#task#4, CreateAssociation, 200 -> 200:
  $.AssociationDescription.Parameters.AssociationId[0]: value_mismatch (expected '<shaped-not-asserted>', got '')
- ssm-create-association-compliance-enum-edges#task#5, DescribeAssociation, 200 -> 200:
  $.AssociationDescription.Parameters.AssociationId[0]: value_mismatch (expected 'ec1fb715-d937-47cd-9ebe-6d5b60886476', got '')
  — the expected value is that association's own AssociationId.
- ssm-update-association-compliance-enum-edges#task#6, UpdateAssociation, 200 -> 200:
  $.AssociationDescription.Parameters.AssociationId[0]: value_mismatch (expected 'c6ef8a9c-bd92-4598-9d39-3ab34f8dfa2c', got '')
- ssm-update-association-compliance-enum-edges#task#8, ListAssociationVersions, 200 -> 200:
  $.AssociationVersions[1] expected Parameters {'AssociationId': ['c6ef8a9c-bd92-4598-9d39-3ab34f8dfa2c']}, got Parameters {'AssociationId': ['']}; every other member of the version (AssociationId, AssociationVersion '2', AssociationName, ComplianceSeverity 'CRITICAL', SyncCompliance 'MANUAL', ApplyOnlyAtCronInterval false, CalendarNames [], ScheduleExpression 'cron(15 4 ? * SAT *)', Targets) matches.

Cause 2 — missing continuation token
- ssm-maintenance-window-schedule-window-id-and-targets-length#task#4, DescribeMaintenanceWindowSchedule, 200 -> 200:
  $.NextToken: missing (expected '<shaped-not-asserted>', got None)
  Smithy: @paginated(inputToken=NextToken, outputToken=NextToken, items=ScheduledWindowExecutions, pageSize=MaxResults); output members ScheduledWindowExecutions + NextToken.

Cause 3 — policy text re-serialized
- ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#8, DescribeParameters, 200 -> 200:
  expected $.Parameters[0].Policies[0] = {'PolicyStatus': 'Pending', 'PolicyType': 'Expiration', 'PolicyText': '{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}'}
  actual   $.Parameters[0].Policies[0] = {'PolicyStatus': 'Pending', 'PolicyType': 'Expiration', 'PolicyText': '{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00.000Z"}}'}
  Smithy: ParameterInlinePolicy.PolicyText -> com.amazonaws.ssm#String, "The JSON text of the policy."

## Steps to Reproduce
Prerequisite: clone the repo and build the emulator from the checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus with no arguments). All six steps below reach the emulator and answer HTTP 200; the divergences are in the response bodies.

Cause 1 (CreateAssociation / DescribeAssociation / UpdateAssociation / ListAssociationVersions):
1. Replay fixture ssm-create-association-compliance-enum-edges and inspect step task#4 (CreateAssociation against a document that declares a parameter named AssociationId) — read $.AssociationDescription.Parameters.AssociationId[0]; the emulator returns ''.
2. In the same fixture, step task#5 (DescribeAssociation) — the same path is '' where the recording has the association's own AssociationId.
3. Replay fixture ssm-update-association-compliance-enum-edges, step task#6 (UpdateAssociation) — same path, '' instead of the association's AssociationId.
4. Same fixture, step task#8 (ListAssociationVersions) — $.AssociationVersions[1].Parameters.AssociationId[0] is '', showing the blank was persisted into the version history.

Cause 2 (DescribeMaintenanceWindowSchedule):
5. Replay fixture ssm-maintenance-window-schedule-window-id-and-targets-length, step task#4 (DescribeMaintenanceWindowSchedule with a WindowId and Targets) — the 200 response has no NextToken member at all, so a paginating client stops after the first page.

Cause 3 (DescribeParameters policy text):
6. Replay fixture ssm-put-parameter-advanced-tier-policy-attribute-refusals, step task#8 (DescribeParameters for an advanced-tier parameter that was written with an Expiration policy) — compare $.Parameters[0].Policies[0].PolicyText against the policy JSON the fixture's PutParameter submitted: the embedded Timestamp attribute comes back with '.000' milliseconds inserted instead of byte-identical to the submitted text.
