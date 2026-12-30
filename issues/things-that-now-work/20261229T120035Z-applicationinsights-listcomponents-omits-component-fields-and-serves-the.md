Issue-Source: trace-sweep-divergence
Issue-Trace: application-insights-list-components-next-token-length
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-insights-list-components-next-token-length application-insights-list-components-page-size-bounds
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: applicationinsights|ListComponents|2xx->2xx|$.ApplicationComponentList[*]
Issue-Key: applicationinsights|ListComponents|2xx->2xx|$.ApplicationComponentList[*].MultiWorkload
Issue-Key: applicationinsights|ListComponents|2xx->2xx|$.ApplicationComponentList[*].ResourceARN
Issue-Key: applicationinsights|ListComponents|2xx->2xx|$.ApplicationComponentList[*].ResourceList
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# applicationinsights ListComponents omits component fields and serves the wrong nextToken page

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComponents

## Description
ListComponents answers 200 but both the element shape and the paging are wrong.

AWS: each ApplicationComponentList element carries ComponentName, ResourceType, Tier, Monitor AND MultiWorkload (false when no workload is attached), ResourceARN (the component's resource ARN — equal to ComponentName for ARN-named components) and ResourceList (the empty list when the component wraps a single resource). Smithy: ApplicationComponent declares ComponentName, ComponentRemarks, ResourceType, OsType, Tier, Monitor and DetectedWorkload; MultiWorkload, ResourceARN and ResourceList are not in the on-disk model, so for those three this is recorded behavior only. ListComponents is @paginated (inputToken NextToken, outputToken NextToken, pageSize MaxResults, MaxResults @range 1..40), so a request carrying the NextToken returned by the previous page must return the NEXT components in order, never repeat the components already served.

Emulator: every element is serialized with only {ComponentName, ResourceType, Tier, Monitor}, dropping MultiWorkload, ResourceARN and ResourceList; and a follow-up request bearing the returned NextToken re-serves the first page's component instead of advancing the cursor.

Why: a client that resolves a component to its underlying resource through ResourceARN gets null and cannot act on it, and a paginating client either loops forever or silently processes the same component twice while never seeing the rest — the listing is unusable for any enumeration that depends on the token.

Fix: the applicationinsights ListComponents handler — its ApplicationComponent response projection (must emit MultiWorkload, ResourceARN and ResourceList) and its pagination cursor decoding in state (the NextToken must resume after the last component already returned, honouring MaxResults).

Cause 1 of 3: the second page of a MaxResults=1 walk returns the FIRST component again. Expected ApplicationComponentList[0] to be the next component (the 'b' bucket); the emulator returned the 'a' bucket already served by page 1, and with only four of the seven members. Trace: application-insights-list-components-next-token-length#task#9.

Cause 2 of 3: a full (untokenized) listing returns both components but every element is the truncated four-member form, so each element diverges wholesale (reported as both missing and extra at index 0 and index 1). Trace: application-insights-list-components-next-token-length#task#10 (also application-insights-list-components-page-size-bounds#task#8, #task#10).

Cause 3 of 3: a page-size-bounded listing returns the right single component but drops MultiWorkload, ResourceARN and ResourceList from it. Trace: application-insights-list-components-page-size-bounds#task#9.

## Evidence
Cause 1 — fixture application-insights-list-components-next-token-length step task#9, expected 200 / actual 200: $.ApplicationComponentList[0] value_mismatch — expected {'ComponentName': '<arn of bucket b>', 'Monitor': False, 'MultiWorkload': False, 'ResourceARN': '<arn of bucket b>', 'ResourceList': [], 'ResourceType': 'AWS::S3::Bucket', 'Tier': 'DEFAULT'}, got {'ComponentName': '<arn of bucket a>', 'ResourceType': 'AWS::S3::Bucket', 'Tier': 'DEFAULT', 'Monitor': False} — the component the previous page already returned, minus three members.

Cause 2 — same fixture step task#10, expected 200 / actual 200: $.ApplicationComponentList[0] and [1] each reported missing and extra — expected elements carry MultiWorkload=False, ResourceARN=<the component's ARN> and ResourceList=[]; actual elements carry only ComponentName, ResourceType, Tier, Monitor.

Cause 3 — fixture application-insights-list-components-page-size-bounds step task#9, expected 200 / actual 200: $.ApplicationComponentList[0].MultiWorkload missing (expected False, got None); $.ApplicationComponentList[0].ResourceARN missing (expected the component's bucket ARN, got None); $.ApplicationComponentList[0].ResourceList missing (expected [], got None).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative: fixture application-insights-list-components-next-token-length, step task#9 — create an application with two components, ListComponents with MaxResults=1, then ListComponents again with the returned NextToken: the second call re-serves the first component instead of the second.
3. Same fixture step task#10 — ListComponents with no token and diff each element: MultiWorkload, ResourceARN and ResourceList are absent from every element.
4. Fixture application-insights-list-components-page-size-bounds, step task#9 — ListComponents within the MaxResults range and diff ApplicationComponentList[0]: the same three members are absent.
