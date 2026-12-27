Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-list-documents
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-list-documents ssm-automation-rate-control-target-forms ssm-session-resume-then-terminate-on-own-node
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].DocumentFormat
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].DocumentFormat
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].DocumentFormat
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].DocumentFormat
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].DocumentFormat
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].DocumentFormat
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAIMLSupportingInfrastructure"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAmazonBedrock"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAmazonSageMakerAI"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforSelfHostedAIML"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-Managed-Microsoft-AD"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-Managed-Microsoft-AD-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AmazonEKS"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AmazonEKS-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-Extend-OnPrem"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-Extend-OnPrem-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-SelfManaged"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-SelfManaged-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-Exchange"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-IIS"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-IIS-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway-Domain-Joined"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSRefactorSpaces-CreateResources"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSSupport-CollectEKSLinuxNodeStatistics"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSSupport-TroubleshootMSKClusterConnection"].DocumentVersion
Issue-Key: ssm|DescribeAutomationExecutions|2xx->2xx|$.AutomationExecutionMetadataList[*]
Issue-Key: ssm|StartSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ResumeSession|2xx->2xx|$.StreamUrl
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261220T005249Z-ssm-document-inventory-schema-and-automation-reads-serve.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: f0535ce8b0052b77db930e007edbd49fa3ca1d77

# ssm: 4 net-new wire divergences — ListDocuments catalog metadata is generated, session StreamUrl uses a non-AWS data-channel form, and a rate-control child execution id is unstable

> _Note: this issue was identified against the code base at commit `f0535ce8b0052b77db930e007edbd49fa3ca1d77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDocuments

## Description
Four net-new wire divergences of the ssm emulator, all replayed from the simparity-wire-aws-v1 corpus. Each must be closed before this issue is submitted.

Cause 1 of 4: ListDocuments serves a synthesised AWS-managed document catalog instead of the published one (fixture ssm-catalog-list-documents, step task#1, HTTP 200 vs 200).
  AWS: ListDocuments returns one DocumentIdentifier per AWS-published (Owner=Amazon) SSM document, and each row carries that document's real published metadata. Smithy: ListDocuments -> ListDocumentsResult.DocumentIdentifiers (list of com.amazonaws.ssm#DocumentIdentifier) with members CreatedDate (timestamp, "The date the SSM document was created"), DocumentFormat (enum JSON|YAML, "The document format, either JSON or YAML"), SchemaVersion (pattern ^([0-9]+)\.([0-9]+)$), TargetType (pattern ^\/[\w\.\-\:\/]*$, e.g. /AWS::EC2::Instance), PlatformTypes, DocumentType, ReviewStatus, Author, Description. The per-document values are recorded behavior (the published catalog), e.g. the recording shows AWS-ApplyPatchBaseline with SchemaVersion '1.2', AWS-ArchiveEBSVolumeSnapshots with DocumentFormat 'YAML', Categories ['InstanceManagement'] and TargetType '/AWS::EC2::Volume', and a distinct CreatedDate per document.
  Emulator: every row is generated from one template — CreatedDate is the same constant for every document (the recording's distinct per-document dates are all replaced by a single fixed epoch value), DocumentFormat is reported JSON for every document including the ones AWS publishes as YAML, Categories and TargetType are omitted entirely on documents that have them, and SchemaVersion/DocumentType/PlatformTypes/Author/Description/ReviewStatus are wrong on individual documents (e.g. AWS-ApplyPatchBaseline SchemaVersion '2.2' instead of '1.2', AWS-InstallAmazonECSAgent DocumentType and SchemaVersion wrong, AWS-HelloWorldChangeTemplate Author/Description/ReviewStatus wrong, PlatformTypes lists differing on AWS-ConfigureKernelLivePatching / AWS-RunAnsiblePlaybook / AWS-RunSaltState). One whole row diverges as an entry (AWS-ConfigureS3BucketPublicAccessBlock is reported both missing from the expected set and extra in the served set). The constant date is itself the giveaway: a real catalog cannot have one creation date.
  Why: a client that selects a runbook by catalog metadata picks wrong — filtering or branching on DocumentFormat sees JSON for YAML runbooks and parses the wrong format; a console or tool grouping runbooks by Categories or restricting them by TargetType sees neither, so no document can be scoped to a resource type; a schema-version gate reads 2.2 for a 1.2 document and sends parameters the document cannot accept; and sorting or change-detection on CreatedDate is meaningless when every row shares one date.
  Fix: the ssm crate's bundled AWS-managed document catalog (the seed data behind ListDocuments/DescribeDocument), not the ListDocuments handler's paging logic — the rows must reproduce the published per-document metadata rather than be filled from a template, including the optional Categories/TargetType members and the catalog's membership.
  Traces: ssm-catalog-list-documents#task#1. Related but NOT covering this: open issue 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator (parameter/patch/document-version catalogs) and 20261220T005249Z-ssm-document-inventory-schema-and-automation-reads-serve (DescribeDocument metadata); neither carries this step's replay key, so ListDocuments stays divergent after both are fixed.

Cause 2 of 4: StartSession returns a StreamUrl that is not the Session Manager data-channel URL form (fixture ssm-session-resume-then-terminate-on-own-node, step task#15, HTTP 200 vs 200).
  AWS: Smithy StartSessionResponse.StreamUrl documents the format exactly — "wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)", where session-id is "the ID of a Session Manager session", i.e. the SessionId this same response returns. The fixed parts of the requirement are the wss scheme, the /v1/data-channel/ path prefix and the stream=input|output query parameter; the variable parts are the endpoint host (environment-specific, not a requirement) and the session-id path segment, which must be the response's own SessionId.
  Emulator: the served StreamUrl ends in '?role=publish_subscribe' — a query parameter AWS never emits — and its data-channel path segment is an emulator-minted 'emulator-<uuid>' token rather than the SessionId returned alongside it. The recording asserts the URL's shape (the recorded value is held as '<shaped-not-asserted>'), and the shape does not match.
  Why: the session-manager-plugin and any client that speaks the data channel build their input and output channels by taking StreamUrl and reading/appending the stream parameter and the session id. A URL carrying role=publish_subscribe and a non-SessionId channel id cannot be used to open either channel, and the client cannot correlate the channel back to the session it just started, so an interactive session never attaches.
  Fix: the StartSession handler's response construction in the ssm crate (the data-channel URL builder) — it must emit the /v1/data-channel/<SessionId>?stream=... form, deriving the path segment from the session record's SessionId instead of a separate generated token, and must not invent a role parameter.
  Traces: ssm-session-resume-then-terminate-on-own-node#task#15.

Cause 3 of 4: ResumeSession returns the same malformed StreamUrl (same fixture, step task#16, HTTP 200 vs 200).
  AWS: ResumeSession's output carries the same SessionId/TokenValue/StreamUrl triple as StartSession (Smithy: ResumeSessionResponse.StreamUrl, same StreamUrl shape and documented format), so a resumed session hands the client a data-channel URL in the identical wss://.../v1/data-channel/<session-id>?stream=(input|output) form for the session being resumed.
  Emulator: ResumeSession serves a StreamUrl with the same two defects as Cause 2 — the '?role=publish_subscribe' query parameter in place of stream=input|output, and an 'emulator-<uuid>' data-channel segment that is not the resumed session's SessionId. It is filed separately from Cause 2 because it is a separate operation and a separate replay step: fixing only StartSession's builder leaves ResumeSession diverging.
  Why: resuming a disconnected session is the recovery path for Session Manager clients; a client that reconnects with this URL cannot reopen the data channel, so a session that dropped can never be resumed even though ResumeSession answered 200.
  Fix: the ResumeSession handler's response construction in the ssm crate — it should share the one data-channel URL builder with StartSession rather than keeping its own.
  Traces: ssm-session-resume-then-terminate-on-own-node#task#16.

Cause 4 of 4: DescribeAutomationExecutions reports a rate-control child execution under an AutomationExecutionId the emulator never issued for that child (fixture ssm-automation-rate-control-target-forms, step task#9, HTTP 200 vs 200).
  AWS: DescribeAutomationExecutions lists AutomationExecutionMetadata rows (Smithy: AutomationExecutionMetadata.AutomationExecutionId, @length min 36 max 36; ParentAutomationExecutionId likewise) and an execution's id is stable — the child executions a rate-control parent fans out keep the ids under which they were created, so every later read of the same child reports the same AutomationExecutionId.
  Emulator: at this step the first AutomationExecutionMetadataList entry does not pair with the expected one. Every other asserted member of that entry agrees (AutomationExecutionStatus 'Success', AutomationType 'Local', the same DocumentName and DocumentVersion '1', Mode 'Auto', Target 'PT1S', empty Targets/Outputs and the same ResolvedTargets) and the sibling ParentAutomationExecutionId resolves correctly to the parent the replay issued; the AutomationExecutionId alone differs, so the element is reported both missing and extra at index 0. The remaining list entries match, so this is one child row, not a wholesale reordering. Hypothesis: the rate-control child row is rebuilt with a freshly generated id on this read (or the entry at index 0 is a different child than the one AWS lists first) rather than being served from the stored child execution; the recording's own value for the id is a replay-resolved id, not a literal from the recording, which is why the parent id resolves and this one does not.
  Why: a client that starts a rate-control automation, lists the children, then polls GetAutomationExecution/DescribeAutomationStepExecutions with the id it read gets a not-found or a different execution, so progress of a fan-out run cannot be followed.
  Fix: the DescribeAutomationExecutions handler's child-execution projection and the automation state that stores rate-control children in the ssm crate — the row must be serialised from the stored child record's id, and the list must be ordered the way AWS orders it.
  Traces: ssm-automation-rate-control-target-forms#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 2874 steps, 2752 passed, score 95.8%). Four clusters carry no owning issue and no stub:

Cause 1 — ssm|ListDocuments|status=200->200, fixture ssm-catalog-list-documents step task#1:
  $.DocumentIdentifiers[Name="AWS-AddOpsItemDedupStringToEventBridgeRule"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-ApplyChefRecipes"].CreatedDate: expected 1583276574.685, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ApplyDSCMofs"].CreatedDate: expected 1540919130.126, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ApplyPatchBaseline"].SchemaVersion: expected '1.2', got '2.2'
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].Categories: expected ['InstanceManagement'], got None
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].TargetType: expected '/AWS::EC2::Volume', got None
  $.DocumentIdentifiers[Name="AWS-ConfigureS3BucketPublicAccessBlock"]: whole entry diverges
  ... the same CreatedDate constant 1451606400 and DocumentFormat 'JSON' recur on several hundred AWS-* documents, plus PlatformTypes / DocumentType / Author / Description / ReviewStatus divergences on individual documents (AWS-ConfigureKernelLivePatching, AWS-RunAnsiblePlaybook, AWS-RunSaltState, AWS-InstallAmazonECSAgent, AWS-HelloWorldChangeTemplate).

Cause 2 — ssm|StartSession|status=200->200, fixture ssm-session-resume-then-terminate-on-own-node step task#15:
  $.StreamUrl: expected '<shaped-not-asserted>' (AWS form wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)), got 'wss://<host>:<port>/v1/data-channel/emulator-<uuid>?role=publish_subscribe'

Cause 3 — ssm|ResumeSession|status=200->200, same fixture step task#16:
  $.StreamUrl: expected '<shaped-not-asserted>', got the same 'wss://<host>:<port>/v1/data-channel/emulator-<uuid>?role=publish_subscribe'

Cause 4 — ssm|DescribeAutomationExecutions|status=200->200, fixture ssm-automation-rate-control-target-forms step task#9:
  $.AutomationExecutionMetadataList[0]: missing+extra — expected {'AutomationExecutionId': <child id resolved from the replay>, 'AutomationExecutionStatus': 'Success', 'AutomationType': 'Local', 'DocumentVersion': '1', 'Mode': 'Auto', 'Outputs': {}, 'ParentAutomationExecutionId': <parent>, 'ResolvedTargets': {'ParameterValues': [], 'Truncated': False}, 'Target': 'PT1S', 'Targets': []}, got the same structure with a different AutomationExecutionId (all other asserted members, including ParentAutomationExecutionId, agree). Host, port, uuids and epoch values above are per-run and are not part of any requirement.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture ssm-catalog-list-documents and inspect step task#1 — call ListDocuments with no filters and compare each DocumentIdentifier's CreatedDate, DocumentFormat, SchemaVersion, Categories, TargetType, PlatformTypes, DocumentType, Author, Description and ReviewStatus against the recorded AWS catalog; note every CreatedDate is the same constant and every DocumentFormat is JSON.
4. Causes 2 and 3: replay fixture ssm-session-resume-then-terminate-on-own-node and inspect steps task#15 (StartSession) and task#16 (ResumeSession) — check that the returned StreamUrl path is /v1/data-channel/<the SessionId in the same response> and that the query string is stream=input or stream=output, not role=publish_subscribe.
5. Cause 4: replay fixture ssm-automation-rate-control-target-forms and inspect step task#9 — call DescribeAutomationExecutions and check that each rate-control child row reports the AutomationExecutionId the child was created with (the one earlier steps of the same fixture observed) and that the rows are in AWS's order.
