Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-connector-manifest-flow-log-storage-account-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-connector-manifest-flow-log-storage-account-bounds observabilityadmin-connector-resource-query-selector-bounds observabilityadmin-third-party-enrichment-and-table-integration-refusals
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|PutConnectorTelemetryManifest|4xx->4xx|$.message
Issue-Key: observabilityadmin|ListResourcesByConnector|4xx->4xx|$.message
Issue-Key: observabilityadmin|ListThirdPartyTelemetryEnrichments|4xx->4xx|$.message
Issue-Key: observabilityadmin|ListS3TableIntegrations|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 01288ea6c92b1ed8c19146cd2e85eb20801de251

# ValidationException messages render the offending value and enum set unlike AWS

> _Note: this issue was identified against the code base at commit `01288ea6c92b1ed8c19146cd2e85eb20801de251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConnectorTelemetryManifest

## Description
observabilityadmin returns the right ValidationException status (400) for four distinct constraint violations, but renders the message body differently from AWS in every case. AWS's observabilityadmin validation message has the fixed template "<n> validation error detected: Value <rendered-value-or-nothing> at '<member-path>' failed to satisfy constraint: <constraint clause>", where the member path, the constraint clause and the decision to echo the offending value are properties of the member being validated, not of one request. The emulator's validation layer applies a single, uniform rendering instead, so it echoes the value where AWS suppresses it, suppresses it where AWS echoes it, and emits enum value sets in model-declaration order rather than AWS's order. There are FOUR separate causes to fix here; all four are in the same shared ValidationException message builder, and all four must be closed before this issue is resolved.

Cause 1 of 4: PutConnectorTelemetryManifest, aggregate (list) member under the manifest. AWS: Smithy PutConnectorTelemetryManifest.Manifest (TelemetryManifest) -> azure flow-log customer-managed storage-account list, @length min 1; error ValidationException (httpError 400, member Message). For an AGGREGATE member AWS does not echo the member's value into the message — the fixed text is "1 validation error detected: Value at '<member-path>' failed to satisfy constraint: Member must have length greater than or equal to 1", with only the member path varying (here 'manifest.infrastructure.azure.flowLogs.customerManaged.storageAccounts') and the limit taken from the model's @length min. Recorded behavior confirms the value is absent. Emulator: emits "1 validation error detected: Value '[]' at 'manifest.infrastructure.azure.flowLogs.customerManaged.storageAccounts' failed to satisfy constraint: Member must have length greater than or equal to 1" — it splices a rendered form of the empty list ("Value '[]' ") into a template where AWS has no value at all. Why: a client (or a test) that matches AWS's documented ValidationException text for an empty required collection never matches, and any log scrape or error-message assertion keyed on the AWS wording silently fails to classify the error. Fix: the ValidationException message builder used by PutConnectorTelemetryManifest's input validation must suppress the value clause for aggregate (list/map/structure) members. Traces: observabilityadmin-connector-manifest-flow-log-storage-account-bounds#task#3.

Cause 2 of 4: ListResourcesByConnector, long string member in the selector. AWS: Smithy ListResourcesByConnector.Selector (ConnectorQuery) -> azure subscriptions managementGroupId, @length max 90; error ValidationException (400). The recorded response shows AWS omits the value clause for this member too: "1 validation error detected: Value at 'selector.azure.subscriptions.managementGroupId' failed to satisfy constraint: Member must have length less than or equal to 90" — fixed text with the member path and the model's @length max 90 as the only variable parts. Emulator: emits "1 validation error detected: Value '<the 91-character submitted string>' at 'selector.azure.subscriptions.managementGroupId' failed to satisfy constraint: Member must have length less than or equal to 90", echoing the whole over-long request value. Beyond the wording divergence this leaks the submitted selector value back to the caller where AWS does not. Why: identical to cause 1 — the message a client sees for an over-long management group id does not match AWS's. Fix: same message builder, applied to ListResourcesByConnector's selector validation; the value clause must be suppressed for this member. Traces: observabilityadmin-connector-resource-query-selector-bounds#task#2 (cluster also covers task#3, task#5, task#7, task#10 of the same fixture).

Cause 3 of 4: ListS3TableIntegrations, maxResults below range minimum — the INVERSE omission. AWS: Smithy ListS3TableIntegrations.MaxResults -> ListS3TableIntegrationsMaxResults, @range min 1 max 100; error ValidationException (400). For this scalar member AWS DOES echo the offending value: "1 validation error detected: Value '<submitted maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Fixed text is everything but the quoted value (taken from the request) and the limit 1 (taken from the model's @range min). Emulator: emits "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" — the value clause is missing entirely. Why: a client cannot tell from the emulator's message WHICH value it sent was rejected, which is precisely the information AWS's message carries for scalar range violations. Fix: same message builder — a scalar member whose @range is violated must render "Value '<value>' at ...". Traces: observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#5 (cluster also covers task#6 of the same fixture).

Cause 4 of 4: ListThirdPartyTelemetryEnrichments, enum value set is listed in the wrong order. AWS: Smithy ListThirdPartyTelemetryEnrichments.Status -> ThirdPartyTelemetryEnrichmentStatus, an enum whose members are declared Initializing, Running, Stopped, Impaired; error ValidationException (400). Recorded behavior only for the ordering: AWS renders the set as "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Stopped, Initializing, Impaired, Running]". The fixed text is the whole sentence; the variable parts are the member path 'status' and the bracketed value set, and AWS's set order is NOT the model's declaration order. Emulator: emits the same sentence with "[Initializing, Running, Stopped, Impaired]" — the model's declaration order. Why: a client comparing the full error message (the whole string is what SDK users see and what message-equality tests assert) gets a mismatch, and anyone parsing the bracketed list to drive a retry with a legal value sees a differently ordered set than AWS returns. Fix: the enum-constraint branch of the same ValidationException message builder must emit observabilityadmin's enum value set in AWS's order rather than the order shapes are declared in the Smithy model. Traces: observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#4.

None of the four is covered by an existing open issue: the open observabilityadmin issues concern unauthorized telemetry-pipeline writes (20261105T122721Z, 20261217T091144Z), aws:-prefixed tags (20261229T015010Z, 20261229T173535Z) and a CloudFormation resource type (20261209T124555Z).

## Evidence
All four clusters replayed with the EXPECTED status (400) and a diverging $.message body; verdict mismatch for each.

Cause 1 — PutConnectorTelemetryManifest (observabilityadmin-connector-manifest-flow-log-storage-account-bounds#task#3), status 400 -> 400:
  expected: "1 validation error detected: Value at 'manifest.infrastructure.azure.flowLogs.customerManaged.storageAccounts' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual:   "1 validation error detected: Value '[]' at 'manifest.infrastructure.azure.flowLogs.customerManaged.storageAccounts' failed to satisfy constraint: Member must have length greater than or equal to 1"
  (extra fixed-text fragment "Value '[]' " where AWS has "Value "; member path and limit 1 are correct)

Cause 2 — ListResourcesByConnector (observabilityadmin-connector-resource-query-selector-bounds#task#2; affected_count 5: task#2, task#3, task#5, task#7, task#10), status 400 -> 400:
  expected: "1 validation error detected: Value at 'selector.azure.subscriptions.managementGroupId' failed to satisfy constraint: Member must have length less than or equal to 90"
  actual:   "1 validation error detected: Value '<91-char request value>' at 'selector.azure.subscriptions.managementGroupId' failed to satisfy constraint: Member must have length less than or equal to 90"
  (the emulator echoes the submitted string; AWS emits no value clause for this member)

Cause 3 — ListS3TableIntegrations (observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#5; affected_count 2: task#5, task#6), status 400 -> 400:
  expected: "1 validation error detected: Value '<submitted maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  actual:   "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  (the value clause AWS emits is absent)

Cause 4 — ListThirdPartyTelemetryEnrichments (observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#4), status 400 -> 400:
  expected: "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Stopped, Initializing, Impaired, Running]"
  actual:   "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Initializing, Running, Stopped, Impaired]"
  (same sentence, enum set emitted in Smithy declaration order instead of AWS's order)

Model references used: smithy_query operation=PutConnectorTelemetryManifest / ListResourcesByConnector / ListS3TableIntegrations / ListThirdPartyTelemetryEnrichments (all list ValidationException, errorKind client, httpError 400); smithy_query shape=ThirdPartyTelemetryEnrichmentStatus (values Initializing, Running, Stopped, Impaired) and shape=ValidationException (members Message, Errors).

## Steps to Reproduce
Boot the emulator from this checkout and replay the observabilityadmin wire fixtures, then compare the ValidationException $.message of each step below.

1. Cause 1: POST /PutConnectorTelemetryManifest with a valid ConnectorIdentifier and a Manifest whose azure flow-log customer-managed storage-account list is EMPTY. Expect 400 with message "1 validation error detected: Value at 'manifest.infrastructure.azure.flowLogs.customerManaged.storageAccounts' failed to satisfy constraint: Member must have length greater than or equal to 1"; the emulator inserts "Value '[]' ". Fixture observabilityadmin-connector-manifest-flow-log-storage-account-bounds, step task#3.
2. Cause 2: POST /ListResourcesByConnector with a Selector whose azure subscriptions managementGroupId exceeds 90 characters. Expect 400 with NO value clause; the emulator echoes the submitted string. Fixture observabilityadmin-connector-resource-query-selector-bounds, step task#2 (also task#3, task#5, task#7, task#10).
3. Cause 3: POST /ListS3TableIntegrations with MaxResults below the @range min of 1 (e.g. 0). Expect 400 with "Value '<submitted value>' at 'maxResults' ..."; the emulator omits the value clause. Fixture observabilityadmin-third-party-enrichment-and-table-integration-refusals, step task#5 (also task#6).
4. Cause 4: POST /ListThirdPartyTelemetryEnrichments with a Status that is not a member of ThirdPartyTelemetryEnrichmentStatus. Expect 400 with the enum value set rendered "[Stopped, Initializing, Impaired, Running]"; the emulator renders it in model-declaration order "[Initializing, Running, Stopped, Impaired]". Fixture observabilityadmin-third-party-enrichment-and-table-integration-refusals, step task#4.

Each step returns the correct 400 status, so the check is on the message body only.
