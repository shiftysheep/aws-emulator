Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-list-documents
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-list-documents ssm-catalog-list-document-versions ssm-catalog-get-inventory-schema ssm-automation-rate-control-target-forms
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureCloudWatch"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureCloudWatch"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateImage"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateSnapshot"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateSnapshot"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-DeleteSnapshot"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-DeleteSnapshot"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-FindWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallApplication"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallApplication"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallPowerShellModule"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallPowerShellModule"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-JoinDirectoryServiceDomain"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-JoinDirectoryServiceDomain"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-PatchInstanceWithRollback"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-PatchInstanceWithRollback"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].SchemaVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ResizeInstance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunDocument"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunInspecChecks"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunPatchBaseline"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunRemoteScript"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartEC2Instance"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartInteractiveCommand"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartNonInteractiveCommand"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartPortForwardingSessionToRemoteHost"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StopEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-TerminateEC2Instance"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-TerminateEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-UpdateLinuxAmi"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-UpdateLinuxAmi"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-ApplyAnsiblePlaybooks"].CreatedDate
Issue-Key: ssm|GetInventorySchema|2xx->2xx|$.Schemas[*]
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.TargetsSummary
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261219T154530Z-ssm-maintenance-window-executions-and-the-aws-managed.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d44720c5af9d9a4ee9f206949266519725e3c676

# ssm document, inventory-schema and automation reads serve generated metadata and omit modeled members

> _Note: this issue was identified against the code base at commit `d44720c5af9d9a4ee9f206949266519725e3c676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDocuments

## Description
SHARED FAULT: four 200 responses whose bodies are built from generated placeholders instead of the AWS-managed data the recording carries, or which drop a modeled output member outright. 4 causes.

Related open issues: 20261219T154530Z-ssm-maintenance-window-executions-and-the-aws-managed.md and 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md both discuss the AWS-owned document catalog, but neither carries a step-bound replay key for the steps below, so neither re-replays them; the GetInventorySchema and GetAutomationExecution causes are named by no open issue.

Cause 1 of 4: ListDocuments reports placeholder metadata for every AWS-owned document.
AWS: 200; each DocumentIdentifier carries the document's published CreatedDate, its real DocumentFormat (YAML for the YAML-authored documents), its real SchemaVersion (e.g. '1.2' for AWS-ApplyPatchBaseline), and - where the document declares them - Categories, TargetType (e.g. '/AWS::EC2::Volume'), CloudProviders and PlatformTypes. Smithy: ListDocuments -> DocumentIdentifiers -> DocumentIdentifier{CreatedDate, DocumentFormat (enum JSON|YAML|TEXT), SchemaVersion @pattern ^([0-9]+)\\.([0-9]+)$, TargetType @pattern ^\\/[\\w\\.\\-\\:\\/]*$, Categories, CloudProviders, PlatformTypes, ReviewStatus, Author, Description}.
Emulator: every AWS-owned row carries the same constant CreatedDate (1451606400, i.e. 2016-01-01T00:00:00Z) instead of the document's own creation date; DocumentFormat is reported JSON for documents the recording reports as YAML; SchemaVersion is reported '2.2' where the recording has '1.2'; Categories and TargetType are omitted (missing, expected a value); PlatformTypes entries and some Author/Description/ReviewStatus values differ; and some documents are present on only one side (e.g. the AWS-InstallSSMAgentOnGCP family, AWS-ConfigureS3BucketPublicAccessBlock, AWS-InstallDistributorPackageOnGcp).
Why: a client that filters or displays the document catalog by format, schema version, category or target type - the normal way a console or automation picks a runbook - gets the wrong answer for nearly every AWS-owned document, and a document picked by TargetType cannot be found at all because the member is absent.
Fix: the ListDocuments handler's projection of the seeded AWS-owned document catalog (the catalog state must carry each document's real created date, format, schema version, categories, target type and cloud providers rather than defaults filled in per row).
Traces: ssm-catalog-list-documents#task#1.

Cause 2 of 4: ListDocumentVersions reports a generated CreatedDate for an AWS-owned document.
AWS: 200; the DocumentVersion entry for an AWS-owned document carries that document version's published creation date.
Emulator: a different timestamp (a value unrelated to the recorded publication date) for AWS-ApplyAnsiblePlaybooks.
Why: a client that pins or compares document versions by creation date orders versions wrongly, and a check that a known AWS document version predates a change sees the wrong epoch.
Fix: the ListDocumentVersions handler / the seeded document-version state.
Traces: ssm-catalog-list-document-versions#task#9.

Cause 3 of 4: GetInventorySchema returns the wrong set of AWS inventory schemas.
AWS: 200; Schemas[] lists the AWS: inventory item types in the recorded order, each with its full Attributes list - including AWS:PatchSummary with its PatchGroup/BaselineId/SnapshotId/Installed*Count/.../OperatingSystemEndOfLife attributes. Smithy: GetInventorySchema -> Schemas -> InventoryItemSchema{TypeName @pattern ^(AWS|Custom):.*$ (required), Version, Attributes (required, 1..50), DisplayName}.
Emulator: the schema at that position is a different type (AWS:PatchCompliance with a six-attribute list) and several further positions diverge, so AWS:PatchSummary and other recorded types are not served with their recorded attribute sets.
Why: a client that reads the inventory schema to build a query or validate an inventory item against its type's attributes cannot find the type it needs, or validates against the wrong attribute list and sends items AWS rejects.
Fix: the GetInventorySchema handler's seeded inventory-type catalog (type set, order and per-type attribute lists).
Traces: ssm-catalog-get-inventory-schema#task#1.

Cause 4 of 4: GetAutomationExecution omits TargetsSummary for a rate-control execution.
AWS: 200; AutomationExecution.TargetsSummary is present for a rate control execution - Smithy documents the member as "A summary of the child executions that a rate control execution started for its targets. This field is returned only for rate control executions." - and the recording carries it with its counters (TotalCount, StartedCount, CompletedCount, SuccessfulCount, FailedCount), zero-valued while no child execution has progressed.
Emulator: the member is absent from the body.
Why: a client polling a rate-control automation for target progress has no counters to read, so a wait-for-completion loop over targets never observes progress and must treat the execution as having no targets.
Fix: the GetAutomationExecution handler's serialization of AutomationExecution (the rate-control branch must emit TargetsSummary), backed by the automation execution state's per-target counters.
Traces: ssm-automation-rate-control-target-forms#task#6.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator.

Cause 1 - ssm-catalog-list-documents#task#1, ListDocuments, expected 200 / actual 200:
  $.DocumentIdentifiers[Name="AWS-AddOpsItemDedupStringToEventBridgeRule"].DocumentFormat: value_mismatch (expected 'YAML', got 'JSON')
  $.DocumentIdentifiers[Name="AWS-ApplyChefRecipes"].CreatedDate: value_mismatch (expected 1583276574.685, got 1451606400)
  $.DocumentIdentifiers[Name="AWS-ApplyPatchBaseline"].SchemaVersion: value_mismatch (expected '1.2', got '2.2')
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].Categories: missing (expected ['InstanceManagement'], got None)
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].TargetType: missing (expected '/AWS::EC2::Volume', got None)
  ... the divergence key list repeats CreatedDate=1451606400, DocumentFormat, Categories, TargetType, SchemaVersion, PlatformTypes[n] and CloudProviders[0] mismatches across several hundred AWS-* documents, plus whole-row keys for AWS-InstallSSMAgentOnGCP*, AWS-InstallDistributorPackageOnGcp* and AWS-ConfigureS3BucketPublicAccessBlock.

Cause 2 - ssm-catalog-list-document-versions#task#9, ListDocumentVersions, 200/200:
  $.DocumentVersions[Name="AWS-ApplyAnsiblePlaybooks"].CreatedDate: value_mismatch (expected 1758834443.39, got 1568312907.315)

Cause 3 - ssm-catalog-get-inventory-schema#task#1, GetInventorySchema, 200/200:
  $.Schemas[8]: missing (expected {'TypeName': 'AWS:PatchSummary', 'Version': '1.0', 'Attributes': [PatchGroup, BaselineId, SnapshotId, OwnerInformation, InstalledCount, ... OperatingSystemEndOfLife]}, got {'TypeName': 'AWS:PatchCompliance', 'Version': '1.0', 'Attributes': [Title, KBId, Classification, Severity, State, InstalledTime]})
  $.Schemas[3], $.Schemas[9], $.Schemas[13], $.Schemas[14] diverge likewise.

Cause 4 - ssm-automation-rate-control-target-forms#task#6, GetAutomationExecution, 200/200:
  $.AutomationExecution.TargetsSummary: missing (expected {'CompletedCount': 0, 'FailedCount': 0, 'StartedCount': 0, 'SuccessfulCount': 0, 'TotalCount': 0}, got None)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ssm-catalog-list-documents, step task#1 (ListDocuments over the AWS-owned catalog) and diff each DocumentIdentifier's CreatedDate, DocumentFormat, SchemaVersion, Categories, TargetType, PlatformTypes and CloudProviders against the recording; every row's CreatedDate comes back as the constant 1451606400.
3. Replay ssm-catalog-list-document-versions step task#9 (ListDocumentVersions for AWS-ApplyAnsiblePlaybooks) and compare CreatedDate.
4. Replay ssm-catalog-get-inventory-schema step task#1 (GetInventorySchema) and compare the Schemas[] type list and per-type Attributes against the recording - AWS:PatchSummary is not served where the recording has it.
5. Replay ssm-automation-rate-control-target-forms step task#6 (GetAutomationExecution for the rate-control execution started earlier in the fixture) and check that AutomationExecution.TargetsSummary is present.
