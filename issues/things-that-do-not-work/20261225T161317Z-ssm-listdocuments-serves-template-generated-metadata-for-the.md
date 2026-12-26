Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-list-documents
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-list-documents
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
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261222T170731Z-ssm-4-net-new-wire-divergences-listdocuments-catalog.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: f33968744055f439071d896a95ee5426bac11aa5

# ssm ListDocuments serves template-generated metadata for the AWS-managed document catalog

> _Note: this issue was identified against the code base at commit `f33968744055f439071d896a95ee5426bac11aa5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDocuments

## Description
One net-new wire divergence of the ssm emulator, replayed from the simparity-wire-aws-v1 corpus (divergence cluster ssm|ListDocuments|status=200->200, affected_count 1, no owning issue and no stub).

Cause 1 of 1: ListDocuments projects every AWS-published document row from one template instead of from the published catalog (fixture ssm-catalog-list-documents, step task#1, HTTP 200 vs 200).

  AWS: ListDocuments returns ListDocumentsResult.DocumentIdentifiers, one com.amazonaws.ssm#DocumentIdentifier per document visible to the caller; with no filters that includes the AWS-published (Owner=Amazon) catalog. Smithy (com.amazonaws.ssm#AmazonSSM, shape DocumentIdentifier): CreatedDate -> DateTime timestamp, doc "The date the SSM document was created"; DocumentFormat -> enum DocumentFormat with values YAML|JSON|TEXT, doc "The document format, either JSON or YAML"; SchemaVersion -> DocumentSchemaVersion, pattern ^([0-9]+)\.([0-9]+)$, doc "The schema version"; DocumentType -> enum DocumentType (Command|Policy|Automation|Session|Package|ApplicationConfiguration|ApplicationConfigurationSchema|DeploymentStrategy|ChangeCalendar|Automation.ChangeTemplate|ProblemAnalysis|ProblemAnalysisTemplate|CloudFormation|ConformancePackTemplate|QuickSetup|ManualApprovalPolicy|AutoApprovalPolicy); TargetType -> length 0..200, pattern ^\/[\w\.\-\:\/]*$, doc "The target type which defines the kinds of resources the document can run on. For example, /AWS::EC2::Instance"; PlatformTypes -> PlatformTypeList; Author, ReviewStatus (enum) and DisplayName/Description likewise per document. The member `Categories` is not present in the on-disk model, so for that member this is recorded behavior only: the recording shows AWS emitting Categories on the documents that carry them (e.g. ['InstanceManagement']). The requirement is per-document: each row's metadata is that document's own published metadata, so the catalog holds many distinct CreatedDate values, a mix of JSON and YAML DocumentFormat values, and the optional Categories/TargetType members only on the documents that have them. The specific values in the recording (individual epochs, individual document names) fill the template; they are not themselves the requirement.

  Emulator: all rows are filled from a single template. Every CreatedDate is the same constant (the recording's distinct per-document dates are all replaced by one fixed epoch, 1451606400 in this run), DocumentFormat is reported JSON for every document including those AWS publishes as YAML, the optional Categories and TargetType members are omitted entirely on documents that have them, and per-document SchemaVersion / DocumentType / PlatformTypes / Author / Description / ReviewStatus are wrong on individual documents (AWS-ApplyPatchBaseline SchemaVersion 'JSON'-era default '2.2' instead of the published '1.2'; AWS-InstallAmazonECSAgent DocumentType and SchemaVersion; AWS-PasswordReset DocumentType and SchemaVersion; AWS-HelloWorldChangeTemplate Author, Description and ReviewStatus; PlatformTypes element lists on AWS-ConfigureKernelLivePatching, AWS-CreateDSManagementInstance, AWS-InstallSpecificWindowsUpdates, AWS-RunAnsiblePlaybook, AWS-RunSaltState, AWS-RunDockerAction, AWS-RunPatchBaselineWithHooks, AWS-InstanceRebootWithHooks, AWS-JoinDirectoryServiceDomain-V2). Catalog membership also diverges: AWS-ConfigureS3BucketPublicAccessBlock is reported as a whole entry both missing from the served set and extra, so the served catalog is not the published membership. One constant creation date across hundreds of documents is the giveaway that the rows are synthesised rather than served.

  Why: a client that chooses or gates a runbook on catalog metadata chooses wrong. Filtering or branching on DocumentFormat sees JSON for YAML runbooks and parses with the wrong parser; a console or tool that groups runbooks by Categories or restricts them by TargetType sees neither member, so no document can be scoped to a resource type; a schema-version gate reads 2.2 for a 1.2 document and submits parameters the document cannot accept; a platform gate reads the wrong PlatformTypes and dispatches a Windows runbook to Linux nodes; and ordering, 'what changed since' and cache-invalidation logic built on CreatedDate is meaningless when every row shares one date.

  Fix: the ssm crate's bundled AWS-managed document catalog -- the seed data behind ListDocuments (and shared with DescribeDocument) -- not the ListDocuments handler's filtering/paging logic. The rows must be served from per-document published metadata, including the optional Categories and TargetType members and the catalog's membership, instead of being filled from one default template.

  Traces: ssm-catalog-list-documents#task#1.

  Related but NOT covering this cause: open issue 20261222T170731Z-ssm-4-net-new-wire-divergences-listdocuments-catalog.md describes the same ListDocuments symptom but its recorded Issue-Key set covers a different set of document rows (AWS-InstallSSMAgentOnGCP*, AWSQuickStarts-*, AWSConformancePacks-*) and the replay does not report this cluster as owned by it; open issues 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md and 20261225T040131Z-ssm-aws-reference-catalogs-served-from-synthesised-seed.md own the patch/inventory-schema/parameter catalogs, not this one. This step's replay key is carried by no open issue, so ListDocuments stays divergent after all three are fixed.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 2874 steps total, 2834 passed, 31 mismatched, score 98.6%, 25 divergence clusters. Exactly one cluster carries neither an owning issue nor a stub:

service=ssm | ListDocuments | status=400? no -- status: expected 200, got 200 | fixture ssm-catalog-list-documents, step task#1 (affected: ssm-catalog-list-documents#task#1)

Reported field divergences (expected = recorded AWS response, got = emulator):
  $.DocumentIdentifiers[Name="AWS-AddOpsItemDedupStringToEventBridgeRule"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-ApplyChefRecipes"].CreatedDate: expected 1583276574.685, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ApplyDSCMofs"].CreatedDate: expected 1540919130.126, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ApplyPatchBaseline"].CreatedDate: expected 1528505278.429, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ApplyPatchBaseline"].SchemaVersion: expected '1.2', got '2.2'
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].Categories: expected ['InstanceManagement'], got None
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].TargetType: expected '/AWS::EC2::Volume', got None
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-AttachEBSVolume"].Categories: expected ['InstanceManagement'], got None
  $.DocumentIdentifiers[Name="AWS-AttachEBSVolume"].TargetType: expected '/AWS::EC2::Volume', got None
  $.DocumentIdentifiers[Name="AWS-ConfigureS3BucketPublicAccessBlock"]: whole entry reported both missing and extra (catalog membership)
  ... the same constant CreatedDate and the same DocumentFormat 'JSON' recur across several hundred AWS-* rows, together with Categories/TargetType omissions and per-document SchemaVersion, DocumentType, PlatformTypes[n], Author, Description and ReviewStatus divergences (AWS-HelloWorldChangeTemplate, AWS-InstallAmazonECSAgent, AWS-PasswordReset, AWS-ConfigureKernelLivePatching, AWS-RunAnsiblePlaybook, AWS-RunSaltState, AWS-RunDockerAction, AWS-CreateDSManagementInstance, AWS-InstallSpecificWindowsUpdates, AWS-JoinDirectoryServiceDomain-V2, AWS-RefreshAssociation, AWS-ListWindowsInventory, AWS-InstallMissingWindowsUpdates, AWS-ConfigureWindowsUpdate).

The individual epoch values, document counts and the particular constant 1451606400 above are this run's data; the requirement is that each row carries its own published metadata rather than a shared default.

Model evidence: smithy_query shape=DocumentIdentifier on services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json -- CreatedDate (DateTime), DocumentFormat (enum YAML|JSON|TEXT), SchemaVersion (pattern ^([0-9]+)\.([0-9]+)$), DocumentType (enum), TargetType (pattern ^\/[\w\.\-\:\/]*$), PlatformTypes, Author, ReviewStatus. `Categories` is absent from the on-disk model, so its presence/values are taken from the recording only.

## Steps to Reproduce
1. git_clone() the repository and build/boot the emulator from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Inspect fixture ssm-catalog-list-documents, step task#1: call ListDocuments with no filters (Owner defaulting to the full visible catalog) and page through DocumentIdentifiers.
4. Compare each row against the recorded AWS catalog for CreatedDate, DocumentFormat, SchemaVersion, DocumentType, Categories, TargetType, PlatformTypes, Author, Description and ReviewStatus.
5. Observe that every CreatedDate is one constant, every DocumentFormat is 'JSON' (including documents AWS publishes as YAML), Categories and TargetType are absent on documents that carry them, and AWS-ConfigureS3BucketPublicAccessBlock's row does not match the published entry -- i.e. the catalog is generated from a template rather than served from published per-document metadata.
