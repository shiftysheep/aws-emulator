Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-list-connection-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-list-connection-types glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|ListConnectionTypes|2xx->2xx|$.ConnectionTypes[*]
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 94907178d8846cbda3430f2aea219eb31d4d14c0

# glue ListConnectionTypes serves a synthesized connection-type catalog with wrong briefs and ordering

> _Note: this issue was identified against the code base at commit `94907178d8846cbda3430f2aea219eb31d4d14c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectionTypes

## Description
ListConnectionTypes answers HTTP 200 but the ConnectionTypes list it returns is generated from the same placeholder template the DescribeConnectionType catalog uses, so both the contents of each brief and the membership/ordering of the list diverge from the recorded service. Two causes.

Cause 1 of 2 - every ConnectionTypeBrief is synthesized (fixture glue-catalog-list-connection-types, step task#1):
AWS: Smithy ConnectionTypeBrief members are ConnectionType, DisplayName, Vendor, Description, Categories, Capabilities, LogoUrl and ConnectionTypeVariants; the values are recorded behavior only. The recording shows, per entry, a connector-authored Description (for ADYEN 'Connects to the Adyen payment platform.', for AIRSHIP 'Airship REST API (v3) connector for audience and messaging configuration objects: lists, segments, named users, schedules, and channels.'), Categories naming the connector's real category (['REST'] for those two), a LogoUrl under the Glue connector logo CDN whose last path segment is the connection type itself (<TYPE>.svg), and no Vendor member where the service does not publish one.
Emulator: emits a formulaic Description 'Connection Type for <DisplayName>', Categories ['SAAS'] for connectors AWS categorizes as REST, a Vendor member echoing the ConnectionType, and a LogoUrl that points at the emulator's own listener with the fixed path '/connection-types/DEFAULTLOGO.svg' for every entry (the host:port there is environment-specific and not the requirement; serving one shared DEFAULTLOGO path instead of the per-connector logo is).
Why: ListConnectionTypes is the discovery call a console uses to render the connector picker - every tile gets the same logo, a stub sentence and the wrong category filter, so category filtering returns the wrong connectors.
Fix: the glue ListConnectionTypes handler and the connection-type catalog data it projects the briefs from.
Traces: glue-catalog-list-connection-types#task#1.

Cause 2 of 2 - the list's membership and order do not match the service (fixture glue-connection-type-catalog, step task#1):
AWS: recorded behavior only - the catalog is a fixed, ordered list; the recorded first page has BIGQUERY at index 4 and runs to index 202, and ListConnectionTypes is paginated (NextToken/MaxResults 1..100 per the model).
Emulator: returns a differently ordered and differently populated list - index 4 is AMPLITUDE-EXPERIMENT instead of BIGQUERY, and the full-list comparison in the other fixture diverges at every index from 1 through 202.
Why: a client that pages the catalog and indexes or diffs it (or that checks a specific connector is offered before calling CreateConnection) sees a different connector at every position, and a connector AWS offers can be absent.
Fix: the connection-type catalog's ordering and membership in the glue service state/data table that ListConnectionTypes reads.
Traces: glue-connection-type-catalog#task#1.

Neither cause is covered by the open issue 20261216T225108Z-glue-accepts-unissued-pagination-tokens-never-resolves-resource.md, which concerns pagination tokens and resource links and does not carry these replay keys.

## Evidence
glue-catalog-list-connection-types#task#1 - expected 200, got 200; $.ConnectionTypes[1] expected {'ConnectionType': 'ADYEN', 'Description': 'Connects to the Adyen payment platform.', 'Categories': ['REST'], 'LogoUrl': '<connector-logo-CDN>/ADYEN.svg', ...} got {'ConnectionType': 'ADYEN', 'Vendor': 'ADYEN', 'Description': 'Connection Type for Adyen', 'Categories': ['SAAS'], 'LogoUrl': 'https://<emulator-host>/connection-types/DEFAULTLOGO.svg', ...}; the divergence key lists $.ConnectionTypes[1] through $.ConnectionTypes[202].
glue-connection-type-catalog#task#1 - expected 200, got 200; $.ConnectionTypes[4] expected the BIGQUERY brief ('Google BigQuery', Categories ['DATABASE'], SupportedComputeEnvironments ['SPARK','ATHENA'], SupportsCatalogFederation true), got the AMPLITUDE-EXPERIMENT brief.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-list-connection-types, step task#1: call glue ListConnectionTypes and compare each ConnectionTypes entry with the recorded brief - Description, Categories, LogoUrl and the extra Vendor member all diverge. 2. Replay fixture glue-connection-type-catalog, step task#1 and read ConnectionTypes[4]: the emulator returns AMPLITUDE-EXPERIMENT where the recording has BIGQUERY.
