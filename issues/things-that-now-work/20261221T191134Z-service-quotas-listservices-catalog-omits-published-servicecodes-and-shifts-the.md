Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-services
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-services
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListServices|2xx->2xx|$.Services[*]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 8a36f247744e85a16e325ba920d064f53ba4fff4

# ListServices catalog omits published ServiceCodes and shifts the Services list

> _Note: this issue was identified against the code base at commit `8a36f247744e85a16e325ba920d064f53ba4fff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServices

## Description
Cause 1 of 1: the emulator's Service Quotas service catalog served by ListServices is not the catalog AWS publishes — it drops service codes that AWS lists, so every entry after a dropped code shifts up and the returned list no longer matches AWS's at any position past the first gap. Fixture service-quotas-catalog-list-services, step task#1.

AWS: ListServices returns the full catalog of service codes registered with Service Quotas, one ServiceInfo {ServiceCode, ServiceName} per registered service, ordered by ServiceCode, paginated by NextToken/MaxResults. Smithy: ListServices -> ListServicesResponse.Services : ServiceInfoListDefinition, paginated {inputToken: NextToken, outputToken: NextToken, items: Services, pageSize: MaxResults}; MaxResults @range 1..100; errors AccessDeniedException(403), IllegalArgumentException(400), InvalidPaginationTokenException(400), TooManyRequestsException(429), ServiceException(500). The model does not enumerate the catalog's membership, so the membership requirement is recorded behavior only: the recorded response lists each of the codes below exactly once, and a code that ListAWSDefaultServiceQuotas accepts is a code ListServices enumerates — the two views of the catalog have the same membership.

Emulator: status matches (200 expected, 200 actual) but the Services list diverges at 35 positions. Six ServiceCodes the recording lists are never returned at all: 'amplifygen3' (ServiceName 'AWS Amplify Gen3'), 'assurance' ('AWS Assurance'), 'cloudwatchprofiles' ('Amazon CloudWatch Profiles'), 'end-user-messaging' ('AWS End User Messaging'), 'network-security-manager' ('AWS Network Security Manager') and 'osm' ('Amazon OpenSearch Memory'); at each of those slots the emulator serves the next code instead (e.g. $.Services[12] expected {ServiceCode 'amplifygen3'}, got {ServiceCode 'amplifyuibuilder'}; $.Services[27] expected 'assurance', got 'auditmanager'; $.Services[54] expected 'cloudwatchprofiles', got 'cloudwatchpredictions'; $.Services[107] expected 'end-user-messaging', got 'elemental-inference'; $.Services[185] expected 'network-security-manager', got 'mgn'; $.Services[192] expected 'osm', got 'network-firewall'). The remaining positions are reported as extra/mismatched rows produced by the same shift (e.g. $.Services[40] expected 'bedrock-websearch', got 'budgets'; $.Services[48] expected 'cloudformation', got 'cloudfront'; $.Services[50] expected 'cloudshell', got 'cloudsearch'; $.Services[79] expected 'devicefarm', got 'deepracer'; $.Services[80] expected 'directconnect', got 'detective'), with divergent keys at $.Services[12,27,40,48,50,54,79,80,106,107,127,135,142,169,170,173,185,192,194,196,197,202,203,212,219,234,237,256,262,279,281,284,300,306,307].

These six omitted codes are exactly the six for which ListAWSDefaultServiceQuotas answers 400 in this same corpus, so the two symptoms share one missing-catalog-entry root cause; that operation's side is already tracked by the open issue 20261217T091354Z-service-quotas-listawsdefaultservicequotas-answers-400-or-an-empty-quotas-list.md, which covers ListAWSDefaultServiceQuotas only and does not carry this ListServices step's replay key. No open issue covers ListServices.

Why: a client that enumerates the Service Quotas catalog to discover which services it can query cannot find these services at all — a subsequent ListAWSDefaultServiceQuotas/GetServiceQuota for 'amplifygen3', 'assurance', 'cloudwatchprofiles', 'end-user-messaging', 'network-security-manager' or 'osm' is never attempted, or is attempted and rejected. Clients that page the catalog and index or diff it positionally (NextToken paging, snapshot comparison, 'is code X registered' checks) also read the wrong ServiceName for every row after the first omission, because each gap shifts the tail of the list by one.

Fix: the seeded service catalog backing ListServices in the service-quotas crate (the catalog/state the ListServices handler enumerates and pages) — the six missing ServiceCode/ServiceName entries must be added so the catalog's membership matches the one ListAWSDefaultServiceQuotas serves, and the list must stay ordered by ServiceCode so paging offsets line up. No change to status, errors or envelope is needed.

Traces: service-quotas-catalog-list-services#task#1.

## Evidence
Fixture service-quotas-catalog-list-services, step task#1, operation ListServices.
Expected status 200, actual status 200 — the divergence is in the body.
Diff (35 keys): $.Services[12]: expected {'ServiceCode': 'amplifygen3', 'ServiceName': 'AWS Amplify Gen3'}, got {'ServiceCode': 'amplifyuibuilder', 'ServiceName': 'Amplify UI Builder'}; $.Services[27]: expected {'ServiceCode': 'assurance', 'ServiceName': 'AWS Assurance'}, got {'ServiceCode': 'auditmanager', 'ServiceName': 'AWS Audit Manager'}; $.Services[54]: expected {'ServiceCode': 'cloudwatchprofiles', 'ServiceName': 'Amazon CloudWatch Profiles'}, got {'ServiceCode': 'cloudwatchpredictions', 'ServiceName': 'Amazon CloudWatch Anomaly Detection'}; $.Services[107]: expected {'ServiceCode': 'end-user-messaging', 'ServiceName': 'AWS End User Messaging'}, got {'ServiceCode': 'elemental-inference', 'ServiceName': 'AWS Elemental Inference'}; $.Services[185]: expected {'ServiceCode': 'network-security-manager', 'ServiceName': 'AWS Network Security Manager'}, got {'ServiceCode': 'mgn', 'ServiceName': 'Application Migration'}; $.Services[192]: expected {'ServiceCode': 'osm', 'ServiceName': 'Amazon OpenSearch Memory'}, got {'ServiceCode': 'network-firewall', 'ServiceName': 'AWS Network Firewall'}; plus shifted rows $.Services[40] expected 'bedrock-websearch' got 'budgets', [48] expected 'cloudformation' got 'cloudfront', [50] expected 'cloudshell' got 'cloudsearch', [79] expected 'devicefarm' got 'deepracer', [80] expected 'directconnect' got 'detective', and the same pattern at [106,127,135,142,169,170,173,194,196,197,202,203,212,219,234,237,256,262,279,281,284,300,306,307].
Corroborating signal in the same corpus: ListAWSDefaultServiceQuotas returns 400 for ServiceCode amplifygen3, assurance, cloudwatchprofiles, end-user-messaging, network-security-manager and osm — the identical six codes ListServices omits.
Smithy (services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json): ListServices output member Services -> ServiceInfoListDefinition; paginated items=Services, pageSize=MaxResults (@range 1..100), token NextToken (@length 0..2048, @pattern ^[a-zA-Z0-9/+]*={0,2}$).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture service-quotas-catalog-list-services, step task#1.
2. Call service-quotas ListServices with no ServiceCode filter and page through every NextToken, collecting the ServiceCode of each returned ServiceInfo.
3. Compare the collected set with the recorded response: 'amplifygen3', 'assurance', 'cloudwatchprofiles', 'end-user-messaging', 'network-security-manager' and 'osm' are absent, and every entry after each absent code appears one position earlier than recorded.
4. For confirmation, call ListAWSDefaultServiceQuotas with ServiceCode 'amplifygen3' (or any of the other five): it is rejected with 400 instead of returning that service's default quotas, showing the same catalog entries are missing from both views.
