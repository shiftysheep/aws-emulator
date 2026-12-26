Issue-Source: trace-sweep-divergence
Issue-Trace: appflow-catalog-list-connectors
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appflow-catalog-list-connectors appflow-discover-connectors
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow|ListConnectors|2xx->2xx|$.connectors[*]
Issue-Key: appflow|ListConnectors|2xx->2xx|$.connectors
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: d33cd96073941eca3a4b42e0e81457a29e7e22c4

# AppFlow ListConnectors does not publish the AWS-managed connector catalog

> _Note: this issue was identified against the code base at commit `d33cd96073941eca3a4b42e0e81457a29e7e22c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectors

## Description
ListConnectors answers 200 but its `connectors` list does not carry the catalog of AWS-managed (built-in) connectors that AWS returns for an account with no custom connectors registered. The shared fault is that the emulator has no seeded AWS connector catalog behind ListConnectors, so the response body is empty/degenerate where AWS enumerates every built-in connector. 2 causes.

Cause 1 of 2: ListConnectors with no paging arguments returns no connector entries at all.
AWS: Smithy: ListConnectors (POST /list-connectors, http code 200) returns ListConnectorsResponse { connectors: ConnectorList, nextToken }; each member is a ConnectorDetail with connectorDescription, connectorName, connectorOwner, connectorVersion, connectorType (enum ConnectorType), connectorLabel, connectorModes (ConnectorModeList), registeredAt, registeredBy, applicationType, connectorProvisioningType, supportedDataTransferTypes; modeled errors InternalServerException (500) and ValidationException (400). The model does not enumerate the catalog contents, so recorded behavior only for the entries: AWS answers 200 with one ConnectorDetail per AWS-managed connector (the recording shows the full built-in set — on the order of 80 entries — e.g. connectorLabel/connectorName/connectorType 'S3' with connectorModes ['SOURCE','DESTINATION'], 'SLACK' with ['SOURCE'], 'SNOWFLAKE' with ['DESTINATION'], 'ZENDESK' with ['SOURCE','DESTINATION']). The fixed shape of each AWS-managed entry is: connectorOwner 'AWS', registeredBy 'AWS', connectorVersion '1.0', connectorDescription the connector's human name (e.g. 'Amazon S3', 'Slack', 'Snowflake'), connectorLabel/connectorName/connectorType the connector's upper-case wire token, connectorModes the modes that connector supports, and applicationType/connectorProvisioningType/registeredAt/supportedDataTransferTypes absent for built-ins. Which connectors appear and their descriptions/modes are the requirement; the exact count in any one recording is not.
Emulator: 200 with the same status and shape, but every expected index of `$.connectors` is missing — the replay reports `$.connectors[0]` .. `$.connectors[80]` all 'missing (expected {...}, got None)', i.e. the array is empty.
Why: a client that discovers which connectors are available before building a flow — the console's connector picker, the SDK paginator, or any code that filters ListConnectors for a connectorType before calling DescribeConnector/CreateConnectorProfile — sees an account with zero connectors. It concludes no source or destination exists and cannot proceed, even though CreateConnectorProfile for those same connector types succeeds; the 200 makes the emptiness look like a legitimate answer rather than a failure.
Fix: the appflow ListConnectors handler and the state/seed that backs it — it must serve the built-in AWS connector catalog (merged with any custom connectors registered via RegisterConnector) instead of only account-registered connectors.
Traces: appflow-catalog-list-connectors#task#1.

Cause 2 of 2: the discovery-path ListConnectors call returns a `connectors` array that does not match the AWS catalog.
AWS: same operation and shape as Cause 1. Recorded behavior only: AWS answers 200 with the AWS-managed catalog, the recording's first entries being connectorType 'GOOGLEANALYTICS' (connectorDescription 'Google Analytics', connectorModes ['SOURCE']), 'REDSHIFT' ('Amazon Redshift', ['DESTINATION']), 'S3' ('Amazon S3', ['SOURCE','DESTINATION']), 'HONEYCODE' ('Amazon Honeycode', ['DESTINATION']), 'CUSTOMERPROFILES' ('Customer Profiles', ['DESTINATION']), 'TRENDMICRO' ... — again with connectorOwner/registeredBy 'AWS' and connectorVersion '1.0'. Note the wire token is the upper-case form ('GOOGLEANALYTICS', 'CUSTOMERPROFILES'), not the model's mixed-case enum spelling ('Googleanalytics', 'CustomerProfiles').
Emulator: 200, but `$.connectors` as a whole is reported value_mismatch against the expected catalog — the list the emulator serves is not the AWS catalog.
Why: discovery performed on this path yields a connector set that does not exist on AWS, so a client either finds nothing to connect to or keys off connector tokens that will not resolve in later calls; because the status is 200 the discrepancy is invisible until a downstream CreateConnectorProfile/CreateFlow fails.
Hypothesis: both causes are one defect — ListConnectors reads only registered custom connectors from state and never contributes the built-in catalog — so a single seeded catalog closes both; they are listed separately because they are separate recorded divergences and both must be re-replayed.
Fix: same component as Cause 1 — the appflow ListConnectors handler plus the connector-catalog seed; the catalog entries must use the upper-case connector wire tokens AWS emits (compare the open issue '20261224T102822Z-appflow-cloudformation-... DescribeConnector publishes connectorType CustomConnector instead of the CUSTOMCONNECTOR wire token', which is the same token-casing fault on a different operation and does not cover ListConnectors).
Traces: appflow-discover-connectors#task#1.

## Evidence
Cause 1 (appflow-catalog-list-connectors#task#1, ListConnectors): expected status 200, actual 200; detail '$.connectors[0]: missing (expected {connectorDescription: AWS Locke, connectorLabel: LOCKE, connectorModes: [DESTINATION], connectorName: LOCKE, connectorOwner: AWS, connectorType: LOCKE, connectorVersion: 1.0, registeredBy: AWS}, got None)' and the same 'missing' verdict for $.connectors[1] (SLACK), [2] (SNOWFLAKE), [3] (S3, modes [SOURCE, DESTINATION]), [4] (ZENDESK) through $.connectors[80] — the emulator's array is empty. divergence_key: service=appflow|ListConnectors|status=200->200|keys=$.connectors[0]..$.connectors[80].
Cause 2 (appflow-discover-connectors#task#1, ListConnectors): expected status 200, actual 200; detail '$.connectors: value_mismatch (expected [{connectorDescription: Google Analytics, connectorLabel: GOOGLEANALYTICS, connectorModes: [SOURCE], ...}, {connectorDescription: Amazon Redshift, connectorLabel: REDSHIFT, connectorModes: [DESTINATION], ...}, {connectorDescription: Amazon S3, connectorLabel: S3, connectorModes: [SOURCE, DESTINATION], ...}, {Amazon Honeycode / HONEYCODE / [DESTINATION]}, {Customer Profiles / CUSTOMERPROFILES / [DESTINATION]}, {Trend Micro / TRENDMICRO ...}])'. divergence_key: service=appflow|ListConnectors|status=200->200|keys=$.connectors.
Model basis: Smithy ListConnectors -> ListConnectorsResponse.connectors: ConnectorList of ConnectorDetail {connectorDescription, connectorName, connectorOwner, connectorVersion, applicationType, connectorType, connectorLabel, registeredAt, registeredBy, connectorProvisioningType, connectorModes, supportedDataTransferTypes}; errors InternalServerException(500), ValidationException(400); http POST /list-connectors code 200.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: POST /list-connectors with no maxResults/nextToken on a fresh account (no custom connectors registered). AWS answers 200 with one ConnectorDetail per AWS-managed connector (S3, SLACK, SNOWFLAKE, ZENDESK, ... with connectorOwner/registeredBy 'AWS' and connectorVersion '1.0'); the emulator answers 200 with an empty connectors array. Fixture appflow-catalog-list-connectors, step task#1.
3. Cause 2: POST /list-connectors on the connector-discovery path and compare the connectors array element-by-element against the AWS catalog (GOOGLEANALYTICS, REDSHIFT, S3, HONEYCODE, CUSTOMERPROFILES, TRENDMICRO, ...). The emulator's array does not match. Fixture appflow-discover-connectors, step task#1.
4. Confirm the fix by re-replaying both fixtures/steps listed above.
