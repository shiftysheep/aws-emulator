Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-get-parameters-by-path-global-infrastructure
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-get-parameters-by-path-global-infrastructure ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name ssm-catalog-list-documents
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/airflow"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/applicationinsights"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/appstream2"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/autoscaling-plans"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/cassandra"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/ce"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/codeguru-profiler"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/elasticfilesystem"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/elasticloadbalancing"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/elasticmapreduce"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/elastictranscoder"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/email"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/evidently"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/healthlake"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/iotanalytics"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/iotevents"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/lex"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/lookoutmetrics"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/lookoutvision"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/macie2"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/monitoring"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/opensearch"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/opsworks"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/opsworks-cm"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/panorama"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/qldb"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/robomaker"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/s3-control"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/servicequotas"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/simspaceweaver"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/sso"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/states"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/voiceid"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/wafv2"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/global-infrastructure/services/wellarchitected"]
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.NextToken
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureCloudWatch"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureCloudWatch"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateImage"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateSnapshot"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateSnapshot"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-DeleteSnapshot"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-DeleteSnapshot"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-FindWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallApplication"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallApplication"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallPowerShellModule"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallPowerShellModule"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-JoinDirectoryServiceDomain"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-PatchInstanceWithRollback"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-PatchInstanceWithRollback"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ResizeInstance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunDocument"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunInspecChecks"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunPatchBaseline"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunRemoteScript"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartInteractiveCommand"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartNonInteractiveCommand"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartPortForwardingSessionToRemoteHost"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StopEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-TerminateEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-UpdateLinuxAmi"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-UpdateLinuxAmi"].CreatedDate
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261231T060040Z-ssm-3-causes-session-manager-streamurl-is-not.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 8502ebb989f74e6c73d1b48fcb0c466996e773b9

# ssm public parameter tree and document catalog metadata diverge from AWS

> _Note: this issue was identified against the code base at commit `8502ebb989f74e6c73d1b48fcb0c466996e773b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParametersByPath

## Description
The emulator's AWS-published reference trees — the /aws/service/* public parameter tree and the AWS-owned SSM document catalog — are generated rather than seeded from AWS's published contents, so a page of either carries entries and metadata AWS does not serve. 3 causes, all in the same reference-data component.

Cause 1 of 3 — GetParametersByPath over /aws/service/global-infrastructure/services returns parameter names AWS's page does not contain.
AWS: Smithy: GetParametersByPath (Path required, Recursive, ParameterFilters, MaxResults range 1..10, NextToken) -> Parameters + NextToken, paginated. AWS serves the public global-infrastructure tree as a fixed, published set of parameters; a page holds at most MaxResults of them in AWS's own order, and a client walks the tree with NextToken. Recorded behavior only for which names make up a given page.
Emulator: the page it serves for this path contains 35 parameter names the recorded page does not hold at all (each reported `extra`), e.g. /aws/service/global-infrastructure/services/airflow, .../monitoring, .../states, .../wafv2, every one shaped {Type: String, Value: <leaf name>, Version: 1, LastModifiedDate: 0, DataType: text}. Status 200 in both. Hypothesis: the tree is generated by projecting the emulator's own service list onto .../services/<name> and the page is cut from that generated list, so both its membership and its page boundaries drift from AWS's published tree.
Why: a client that enumerates the public parameter tree (a common way to discover endpoints/regions/service tokens) is handed names AWS does not publish, and because the extra names shift the page boundary, a NextToken walk over the tree visits a different set of parameters than it would against AWS.
Fix: the ssm crate's seeded public-parameter (/aws/service/*) tree data that GetParametersByPath reads, not the path/recursion filter itself.
Traces: ssm-catalog-get-parameters-by-path-global-infrastructure#task#2.

Cause 2 of 3 — the same public tree is under-populated for the Debian release path, so a full page and its NextToken are never produced.
AWS: as above. With MaxResults at its modeled maximum AWS fills the page up to MaxResults from the published tree and returns a NextToken whenever more parameters remain under the path; GetParametersByPath is modeled paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}, and each returned entry is a String parameter with Name, Type, Value, Version, LastModifiedDate, ARN and DataType.
Emulator: for the recorded Debian release path it returns only the first two parameters — Parameters[2..9] are all missing — and no NextToken at all, so the client is told the tree ends after two entries.
Why: a client paging the published tree sees it terminate early: the remaining parameters are unreachable and the pagination loop it would run against AWS never executes a second iteration, so any logic that depends on later pages (or on a specific published release parameter) silently gets nothing.
Fix: the seeded public-parameter tree for /aws/service/debian/release/* plus the GetParametersByPath handler's page-fill/NextToken emission (a page must be filled to MaxResults and carry a NextToken while entries remain).
Traces: ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name#task#1.

Cause 3 of 3 — ListDocuments reports template-generated metadata for AWS-owned documents.
AWS: Smithy: ListDocuments -> DocumentIdentifiers (DocumentIdentifier: Name, CreatedDate, Owner, PlatformTypes, DocumentVersion, DocumentType, SchemaVersion, DocumentFormat, TargetType, ReviewStatus, Author, Requires, ...). Each AWS-published document carries its own creation timestamp, its real authoring format (DocumentFormat is the enum JSON|YAML and many AWS-* runbooks are YAML), its real SchemaVersion, DocumentType, PlatformTypes and TargetType; AWS additionally returns a Categories list per document (not declared in the on-disk model — recorded behavior only).
Emulator: for most AWS-* documents CreatedDate is a single constant placeholder (the same epoch value for AWS-AttachEBSVolume, AWS-BulkDeleteAssociation, AWS-CloseSecurityGroup and dozens more, where AWS reports a distinct per-document date), DocumentFormat is reported JSON for documents AWS reports as YAML (AWS-BulkResolveOpsItems, AWS-ChangeDDBRWCapacityMode, AWS-ConfigureCloudTrailLogging and many others), Categories is absent entirely, and PlatformTypes, SchemaVersion, DocumentType, TargetType, Author, Description and ReviewStatus diverge on individual documents (e.g. AWS-InstallAmazonECSAgent's DocumentType/SchemaVersion, AWS-HelloWorldChangeTemplate's Author/Description/ReviewStatus); one document entry (AWS-ConfigureS3BucketPublicAccessBlock) differs wholesale. Status 200 in both.
Why: a client that filters or sorts the AWS-published catalog — by creation date, by DocumentFormat, by Category, by platform or by target type — gets answers that cannot be reproduced against AWS: every document looks created at the same instant, and a YAML runbook is advertised as JSON, so tooling that fetches and parses the document by its advertised format mis-parses it.
Fix: the ssm crate's seeded AWS-owned document catalog (per-document metadata) that the ListDocuments handler projects into DocumentIdentifier, and the projection's handling of Categories.
Traces: ssm-catalog-list-documents#task#1.

Related open issues that the replay does NOT credit with any of these three replay keys (so none of these clusters is owned, and each must be closed on its own fixture step): 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md and 20261231T060040Z-ssm-3-causes-session-manager-streamurl-is-not.md.

## Evidence
Replay of simparity-wire-aws-v1 (499 fixtures, 2926 steps, 30 mismatched). All three clusters are verdict=mismatch with expected_status 200 and actual_status 200 — body-only divergences.

Cause 1 (ssm-catalog-get-parameters-by-path-global-infrastructure#task#2, GetParametersByPath): 35 `extra` entries, e.g. $.Parameters[Name="/aws/service/global-infrastructure/services/airflow"] expected None, got {Name: '/aws/service/global-infrastructure/services/airflow', Type: 'String', Value: 'airflow', Version: 1, LastModifiedDate: 0, ARN: 'arn:aws:ssm:<region>::parameter/aws/service/global-infrastructure/services/airflow', DataType: 'text'}; same for applicationinsights, appstream2, autoscaling-plans, cassandra, ce, codeguru-profiler, elasticfilesystem, elasticloadbalancing, elasticmapreduce, elastictranscoder, email, evidently, healthlake, iotanalytics, iotevents, lex, lookoutmetrics, lookoutvision, macie2, monitoring, opensearch, opsworks, opsworks-cm, panorama, qldb, robomaker, s3-control, servicequotas, simspaceweaver, sso, states, voiceid, wafv2, wellarchitected.

Cause 2 (ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name#task#1, GetParametersByPath): $.NextToken expected present, got None; $.Parameters[2] through $.Parameters[9] expected a String parameter each (ARN/DataType/LastModifiedDate/Name/Value/Version), got None — only two of ten page entries served.

Cause 3 (ssm-catalog-list-documents#task#1, ListDocuments): $.DocumentIdentifiers[Name="AWS-AttachEBSVolume"].CreatedDate expected 1518822218.693, got 1451606400 (the same constant is returned for AWS-AttachExcludeConditionToS3DenyPolicies, AWS-AttachIAMToInstance, AWS-BulkDeleteAssociation, AWS-BulkEditOpsItems, AWS-BulkResolveOpsItems, AWS-CloseSecurityGroup and dozens more); $.DocumentIdentifiers[Name="AWS-BulkResolveOpsItems"].DocumentFormat expected 'YAML', got 'JSON' (likewise AWS-ChangeDDBRWCapacityMode, AWS-ConfigureCloudTrailLogging, AWS-ConfigureMaintenanceWindows, AWS-CreateRdsSnapshot, ...); $.DocumentIdentifiers[Name="AWS-ConfigureCloudTrailLogging"].Categories expected ['ResourceManagement'], got None; $.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].Categories[0] expected 'ApplicationManagement', got 'InstanceManagement'; $.DocumentIdentifiers[Name="AWS-ConfigureS3BucketPublicAccessBlock"] diverges as a whole entry; plus SchemaVersion, DocumentType, PlatformTypes, TargetType, Author, Description and ReviewStatus mismatches on individual documents (AWS-InstallAmazonECSAgent, AWS-HelloWorldChangeTemplate, AWS-ConfigureKernelLivePatching, AWS-RunAnsiblePlaybook, ...).

Smithy citations: GetParametersByPath (MaxResults @range 1..10, paginated inputToken/outputToken NextToken), ListDocuments (paginated, items DocumentIdentifiers), DocumentIdentifier (Name, CreatedDate, Owner, PlatformTypes, DocumentVersion, DocumentType, SchemaVersion, DocumentFormat enum JSON|YAML, TargetType, ReviewStatus, Author). Categories is not in the on-disk model — recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture ssm-catalog-get-parameters-by-path-global-infrastructure step task#2 — GetParametersByPath on /aws/service/global-infrastructure/services with the recorded MaxResults/NextToken, and diff the returned Names against the recorded page.
3. Cause 2: replay ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name step task#1 — GetParametersByPath on the recorded Debian release path; observe only 2 parameters and no NextToken where the recorded response holds a full page plus a NextToken.
4. Cause 3: replay ssm-catalog-list-documents step task#1 — ListDocuments over the AWS-owned catalog; compare CreatedDate, DocumentFormat, Categories, SchemaVersion, DocumentType, PlatformTypes and TargetType per document with the recorded identifiers.
All three steps return HTTP 200; the divergence is in the body only.
