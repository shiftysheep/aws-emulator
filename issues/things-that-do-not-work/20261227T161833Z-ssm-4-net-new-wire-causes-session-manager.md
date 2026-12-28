Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-session-resume-then-terminate-on-own-node
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-session-resume-then-terminate-on-own-node ssm-maintenance-window-one-time-automation-run ssm-catalog-list-documents
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|StartSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ResumeSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*]
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].Status
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].CreatedDate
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
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261225T161317Z-ssm-listdocuments-serves-template-generated-metadata-for-the.md
Issue-Related: 20261226T113008Z-ssm-aws-published-reference-catalogs-are-synthesised-rather.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 13c2fa0f07fe56fbbb09d4b262065ac714355bb4

# ssm: 4 net-new wire causes — Session Manager StreamUrl is not an AWS data-channel URL, a one-time maintenance window never records an execution, and the AWS-published document catalog is template-generated

> _Note: this issue was identified against the code base at commit `13c2fa0f07fe56fbbb09d4b262065ac714355bb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
Four net-new root causes in the ssm emulator, replayed from the simparity-wire-aws-v1 wire corpus. The replay reports 23 divergence clusters for ssm; 19 are already owned by open issues and are not repeated here. These four carry no owning issue and no stub, so each must be closed before this issue is submitted. Each cause is numbered and names its own fixture and step.

---

Cause 1 of 4: StartSession hands back a StreamUrl that is not in AWS's Session Manager data-channel format (fixture ssm-session-resume-then-terminate-on-own-node, step task#15, HTTP 200 vs 200).

  AWS: StartSession returns StartSessionResponse{SessionId, TokenValue, StreamUrl}. Smithy (com.amazonaws.ssm#AmazonSSM, StartSessionResponse$StreamUrl documentation) states the required shape verbatim: "A URL back to SSM Agent on the managed node that the Session Manager client uses to send commands and receive output from the node. Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)", where "<region> represents the Region identifier" and "<session-id> represents the ID of a Session Manager session, such as 1a2b3c4dEXAMPLE". So the fixed parts of the template are the wss:// scheme, the ssmmessages.<region>.amazonaws.com authority form, the /v1/data-channel/ path prefix and the ?stream=(input|output) query; the variable parts are the Region (from the request's endpoint) and the session-id path segment, which is the SessionId this same response returns (Smithy: SessionId @length 1..96). Any specific host, port, region or session id in a recording only fills that template.

  Emulator: StreamUrl is served as wss://<emulator-host>:<port>/v1/data-channel/<internal-token>?stream=input — in this run wss://127.0.0.1:39203/v1/data-channel/emulator-f830dbf2-38d8-4ef0-a6cf-572dea470d8c?stream=input. The authority is the emulator's own loopback host rather than the ssmmessages.<region>.amazonaws.com form, and the path segment where the SessionId belongs carries an emulator-internal 'emulator-<uuid>' token. Only the wss:// scheme, the /v1/data-channel/ prefix and the ?stream=input query survive. The corpus reached this emulator on its data listener port 43931 (replay emulator_detail: "/__admin/health answered 200 and the :43931 data listener accepts") while the URL announces port 39203, i.e. the response advertises an address other than the one the emulator is reached on. Hypothesis: the session handler composes the URL from a separately-bound websocket listener's address and from its own internal session handle rather than from the request's resolved endpoint and the SessionId it is about to return.

  Why: the Session Manager plugin/client takes StreamUrl verbatim and dials it to open the data channel. A client given an authority that is not the one it reaches the service on cannot connect at all, and a client that derives the session id from the URL path (or cross-checks it against the SessionId it was handed) gets a token that matches no session, so no interactive session, port forward or SSH-over-SSM tunnel can be established against the emulator even though StartSession answered 200.

  Fix: the StartSession handler's response serializer in the ssm crate — the component that composes StreamUrl. It must build the URL from the request's resolved endpoint/Region and from the SessionId being returned, not from an internal listener address and an internal session handle.

  Traces: ssm-session-resume-then-terminate-on-own-node#task#15.

---

Cause 2 of 4: ResumeSession hands back the same non-AWS-shaped StreamUrl (fixture ssm-session-resume-then-terminate-on-own-node, step task#16, HTTP 200 vs 200).

  AWS: ResumeSession returns ResumeSessionResponse{SessionId, TokenValue, StreamUrl}. Smithy (ResumeSessionResponse$StreamUrl documentation) states the identical template: "Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output).", with <region> the Region identifier and <session-id> "the ID of a Session Manager session". ResumeSession's input is SessionId (required, @length 1..96), so the session-id segment of the resumed URL is that same SessionId.

  Emulator: the resumed session's StreamUrl is served in the same emulator-local form as Cause 1 — wss://<emulator-host>:<port>/v1/data-channel/emulator-<uuid>?stream=input (this run: wss://127.0.0.1:39203/v1/data-channel/emulator-f830dbf2-38d8-4ef0-a6cf-572dea470d8c?stream=input) — so a resumed session is as undialable as a newly started one.

  Why: resuming a disconnected session is the whole point of ResumeSession; a client that reconnects with the returned StreamUrl is pointed at an authority it does not reach the service on and at a path segment that is not the SessionId it passed in, so the reconnect fails and the session is unrecoverable from the client's side.

  Fix: the ResumeSession handler's response serializer in the ssm crate — it must share the StreamUrl composition with StartSession (endpoint/Region + the request's SessionId) rather than re-emitting the internal handle and listener address. Open issue 20261216T215252Z-ssm-8-net-new-divergences-run-command-invocations.md (Cause 5) concerns StartSession portNumber validation, a different defect, and does not carry either of these steps' replay keys.

  Traces: ssm-session-resume-then-terminate-on-own-node#task#16.

---

Cause 3 of 4: a maintenance window scheduled to run once never records a WindowExecution, so DescribeMaintenanceWindowExecutions stays empty (fixture ssm-maintenance-window-one-time-automation-run, step task#6, HTTP 200 vs 200).

  AWS: recorded behavior only for the scheduling semantics. The recording shows that after a maintenance window with a one-time schedule and a registered AUTOMATION task has had its scheduled instant pass, DescribeMaintenanceWindowExecutions(WindowId=<the window>) returns WindowExecutions with one entry for that run. Smithy (com.amazonaws.ssm#AmazonSSM): DescribeMaintenanceWindowExecutions requires WindowId (pattern ^mw-[0-9a-f]{17}$) and returns MaintenanceWindowExecutionList of MaintenanceWindowExecution{WindowId, WindowExecutionId (@length 36, UUID pattern ^[0-9a-fA-F]{8}-...-[0-9a-fA-F]{12}$), Status -> MaintenanceWindowExecutionStatus (PENDING|IN_PROGRESS|SUCCESS|FAILED|TIMED_OUT|CANCELLING|CANCELLED|SKIPPED_OVERLAPPING), StatusDetails, StartTime, EndTime}. The requirement is that a window whose scheduled instant has passed has exactly one execution row per run, whose WindowId is the window's id, whose WindowExecutionId is a fresh UUID and whose Status settles on a terminal value (SUCCESS for a task that succeeds) with StartTime and EndTime populated. The particular window id and timestamps in the recording are values of this run, not part of the requirement.

  Emulator: DescribeMaintenanceWindowExecutions answers HTTP 200 with {"WindowExecutions": []} for the entire polling budget — the replay reports "poll capped at 60s" and "$.WindowExecutions[0].Status: poll: not in ['SUCCESS'] after 7 attempt(s) (expected 'SUCCESS', got None)". The window is created and the task registered (those steps pass), but the window never opens, or its run is never written to state, so no execution row ever appears.

  Why: everything downstream of a window actually opening is unobservable. A client that waits for the run to appear (the SSM console, an operator script, a CloudFormation/Terraform convergence loop) blocks until its own timeout; DescribeMaintenanceWindowExecutionTasks and DescribeMaintenanceWindowExecutionTaskInvocations have no execution to be asked about; and a scheduled-automation workflow silently never runs while the control-plane calls that set it up all report success.

  Fix: the maintenance-window scheduler/state in the ssm crate — the component that fires a window at its scheduled instant, runs its registered tasks and records a MaintenanceWindowExecution. Open issue 20261216T215252Z-ssm-8-net-new-divergences-run-command-invocations.md (Cause 6) records the same symptom from the BEHAVIORAL suite (check ids ssm.maintenance-window-executions-non-iso-executed-after-rejected / ...-unsupported-filter-key-rejected) and open issue 20261227T070036Z-cloudformation-ssm-2-net-new-causes-state-manager.md records Maintenance Window stacks never settling; neither carries this wire step's replay key, so this fixture stays divergent after both are closed.

  Traces: ssm-maintenance-window-one-time-automation-run#task#6.

---

Cause 4 of 4: ListDocuments projects the AWS-published (Owner=Amazon) document catalog from one template instead of from per-document published metadata (fixture ssm-catalog-list-documents, step task#1, HTTP 200 vs 200).

  AWS: ListDocuments returns DocumentIdentifiers, one com.amazonaws.ssm#DocumentIdentifier per visible document, and with no owner filter that set includes the AWS-published catalog. Smithy (shape DocumentIdentifier): CreatedDate -> DateTime timestamp ("The date the SSM document was created"); DocumentFormat -> enum DocumentFormat with values YAML|JSON|TEXT; SchemaVersion -> DocumentSchemaVersion, pattern ^([0-9]+)\.([0-9]+)$; DocumentType -> enum DocumentType; TargetType -> @length 0..200, pattern ^\/[\w\.\-\:\/]*$; PlatformTypes -> PlatformTypeList; plus Author, Description and ReviewStatus. The member Categories is not in the on-disk model, so for that member this is recorded behavior only: the recording shows AWS emitting Categories on the documents that carry them (e.g. ['InstanceManagement']). The requirement is per-document: every row carries that document's own published metadata, so the catalog holds many distinct CreatedDate values, a mix of JSON and YAML DocumentFormat values, and the optional Categories/TargetType members only on the documents that have them. The individual epochs and document names in the recording fill that template; they are not the requirement.

  Emulator: every row is filled from one default template. CreatedDate is a single constant across several hundred AWS-* rows (1451606400 in this run, with a handful instead carrying the emulator's own seed instant, e.g. AWS-ApplyAnsiblePlaybooks at 1758834443.39, against a published 1568312907.315); DocumentFormat is reported 'JSON' for every document including the many AWS publishes as 'YAML' (AWS-ArchiveS3BucketToIntelligentTiering, AWS-AttachExcludeConditionToS3DenyPolicies, AWS-BulkDeleteAssociation, AWS-BulkEditOpsItems, AWS-CloseSecurityGroup, ... hundreds of rows); the optional Categories and TargetType members are omitted on documents that carry them (e.g. AWS-AttachIAMToInstance Categories ['InstanceManagement']); and per-document SchemaVersion, DocumentType, PlatformTypes[n], Author, Description and ReviewStatus are wrong on individual documents (AWS-ConfigureWindowsUpdate and AWS-RefreshAssociation SchemaVersion; AWS-InstallAmazonECSAgent and AWS-PasswordReset DocumentType and SchemaVersion; AWS-HelloWorldChangeTemplate Author/Description/ReviewStatus; PlatformTypes element lists on AWS-ConfigureKernelLivePatching, AWS-CreateDSManagementInstance, AWS-InstallSpecificWindowsUpdates, AWS-RunAnsiblePlaybook, AWS-RunSaltState, AWS-RunDockerAction, AWS-RunPatchBaselineWithHooks, AWS-InstanceRebootWithHooks, AWS-JoinDirectoryServiceDomain-V2). Catalog membership also diverges: AWS-ConfigureS3BucketPublicAccessBlock is reported as a whole entry that does not match the published one. One constant creation date across hundreds of documents is the giveaway that the rows are synthesised rather than served.

  Why: a client that selects or gates a runbook on catalog metadata selects wrong. Branching on DocumentFormat parses a YAML runbook as JSON; a console or tool that groups runbooks by Categories or scopes them by TargetType sees neither member, so no document can be restricted to a resource type; a schema-version gate reads the wrong SchemaVersion and submits parameters the document cannot accept; a platform gate reads the wrong PlatformTypes and dispatches a Windows runbook to a Linux node; and any ordering, 'what changed since' or cache-invalidation logic built on CreatedDate is meaningless when every row shares one date.

  Fix: the bundled AWS-managed document catalog seed data in the ssm crate — the data behind ListDocuments (shared with DescribeDocument) — not the ListDocuments handler's filtering/paging logic. Rows must be served from per-document published metadata, including the optional Categories and TargetType members and the catalog's membership, rather than filled from one default template. Related but NOT covering this cause: open issues 20261225T161317Z-ssm-listdocuments-serves-template-generated-metadata-for-the.md and 20261222T170731Z-ssm-4-net-new-wire-divergences-listdocuments-catalog.md describe the same ListDocuments symptom over different document-row key sets, and 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md / 20261226T113008Z-ssm-aws-published-reference-catalogs-are-synthesised-rather.md own the patch and other reference catalogs (they own this run's DescribeAvailablePatches cluster, not this one). The replay reports this cluster with no owning issue, so ListDocuments stays divergent after all four are fixed.

  Traces: ssm-catalog-list-documents#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 493 fixtures replayed, 2874 steps total, 2829 passed, 29 mismatched, 1 errored, 15 blocked, score 98.4%, 23 divergence clusters. Exactly four clusters carry neither an owning issue (owned_by: []) nor a stub (stub_path: ""); the other 19 are owned by open issues and are not re-filed.

Cause 1 — service=ssm | StartSession | status=200->200 | fixture ssm-session-resume-then-terminate-on-own-node, step task#15 (affected: ssm-session-resume-then-terminate-on-own-node#task#15)
  $.StreamUrl: value_mismatch (expected '<shaped-not-asserted>' — i.e. the recorded value's AWS shape, got 'wss://127.0.0.1:39203/v1/data-channel/emulator-f830dbf2-38d8-4ef0-a6cf-572dea470d8c?stream=input')
  The replay's own emulator probe reports "/__admin/health answered 200 and the :43931 data listener accepts", so the announced authority (port 39203) is not the address the emulator is reached on. The particular host, port and uuid above are this run's values; the requirement is the documented template wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output) with <session-id> equal to the response's SessionId.

Cause 2 — service=ssm | ResumeSession | status=200->200 | fixture ssm-session-resume-then-terminate-on-own-node, step task#16 (affected: ssm-session-resume-then-terminate-on-own-node#task#16)
  $.StreamUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:39203/v1/data-channel/emulator-f830dbf2-38d8-4ef0-a6cf-572dea470d8c?stream=input')

Cause 3 — service=ssm | DescribeMaintenanceWindowExecutions | status=200->200 | fixture ssm-maintenance-window-one-time-automation-run, step task#6 (affected: ssm-maintenance-window-one-time-automation-run#task#6)
  $: poll capped at 60s (expected {'WindowExecutions': [{'EndTime': '<shaped-not-asserted>', 'StartTime': '<shaped-not-asserted>', 'Status': 'SUCCESS', 'WindowExecutionId': '<shaped-not-asserted>', 'WindowId': '<the window created earlier in the fixture>'}]}, got {'WindowExecutions': []})
  $.WindowExecutions[0]: missing (expected the execution row above, got None)
  $.WindowExecutions[0].Status: poll: not in ['SUCCESS'] after 7 attempt(s) (expected 'SUCCESS', got None)

Cause 4 — service=ssm | ListDocuments | status=200->200 | fixture ssm-catalog-list-documents, step task#1 (affected: ssm-catalog-list-documents#task#1)
  $.DocumentIdentifiers[Name="AWS-ApplyAnsiblePlaybooks"].CreatedDate: expected 1568312907.315, got 1758834443.39
  $.DocumentIdentifiers[Name="AWS-ApplyPatchBaseline"].CreatedDate: expected 1528505278.429, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].CreatedDate: expected 1678809869.689, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ArchiveS3BucketToIntelligentTiering"].CreatedDate: expected 1701968842.777, got 1451606400
  $.DocumentIdentifiers[Name="AWS-ArchiveS3BucketToIntelligentTiering"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-AttachIAMToInstance"].Categories: expected ['InstanceManagement'], got None
  $.DocumentIdentifiers[Name="AWS-AttachIAMToInstance"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-ConfigureS3BucketPublicAccessBlock"]: whole entry reported divergent (catalog membership)
  $.DocumentIdentifiers[Name="AWS-ConfigureWindowsUpdate"].SchemaVersion, ...["AWS-HelloWorldChangeTemplate"].Author/.Description/.ReviewStatus, ...["AWS-InstallAmazonECSAgent"].DocumentType/.SchemaVersion, ...["AWS-PasswordReset"].DocumentType/.SchemaVersion, ...["AWS-ConfigureKernelLivePatching"].PlatformTypes[0..2], ...["AWS-RunAnsiblePlaybook"].PlatformTypes[0..2]/.SchemaVersion, ...["AWS-RunSaltState"].PlatformTypes[0..2]/.SchemaVersion, ...["AWS-CreateDSManagementInstance"].PlatformTypes[1..2]/.TargetType, ...["AWS-CopySnapshot"].TargetType, ... and the same constant CreatedDate / DocumentFormat 'JSON' / omitted Categories and TargetType recur across several hundred AWS-* rows.
  The individual epochs, document names and the particular constant 1451606400 are this run's data; the requirement is that each row carries its own published metadata.

Model evidence (smithy_query on services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json):
  - StartSessionResponse$StreamUrl / ResumeSessionResponse$StreamUrl documentation: "Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)"; SessionId @length 1..96.
  - DescribeMaintenanceWindowExecutions: input WindowId required (pattern ^mw-[0-9a-f]{17}$); output WindowExecutions -> MaintenanceWindowExecutionList; MaintenanceWindowExecution{WindowId, WindowExecutionId @length 36 UUID pattern, Status -> MaintenanceWindowExecutionStatus [PENDING, IN_PROGRESS, SUCCESS, FAILED, TIMED_OUT, CANCELLING, CANCELLED, SKIPPED_OVERLAPPING], StatusDetails @length 0..250, StartTime, EndTime}.
  - DocumentIdentifier: CreatedDate (DateTime), DocumentFormat (enum YAML|JSON|TEXT), SchemaVersion (pattern ^([0-9]+)\.([0-9]+)$), DocumentType (enum), TargetType (@length 0..200, pattern ^\/[\w\.\-\:\/]*$), PlatformTypes, Author, Description, ReviewStatus. `Categories` is absent from the on-disk model, so its presence and values are taken from the recording only.

## Steps to Reproduce
1. git_clone() the repository and build/boot the emulator from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1 and look at the four clusters whose owned_by is [] and whose stub_path is "".

Cause 1 (ssm-session-resume-then-terminate-on-own-node#task#15):
3. Register an SSM managed node, then call StartSession(Target=<node>).
4. Read StreamUrl and compare it to the documented template wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output). Observe the authority is the emulator's own host:port and the path segment is an 'emulator-<uuid>' token rather than the SessionId returned alongside it, and that the announced port is not the data listener the client reached the emulator on.

Cause 2 (ssm-session-resume-then-terminate-on-own-node#task#16):
5. Call ResumeSession(SessionId=<the id from step 3>) and read StreamUrl; observe the same emulator-local URL.

Cause 3 (ssm-maintenance-window-one-time-automation-run#task#6):
6. CreateMaintenanceWindow with a one-time schedule, RegisterTargetWithMaintenanceWindow and RegisterTaskWithMaintenanceWindow with an AUTOMATION task, then let the scheduled instant pass.
7. Poll DescribeMaintenanceWindowExecutions(WindowId=<the window>). Observe WindowExecutions stays [] for the whole budget (7 poll attempts / 60 s here) instead of listing one execution that settles on Status 'SUCCESS' with StartTime/EndTime and a UUID WindowExecutionId.

Cause 4 (ssm-catalog-list-documents#task#1):
8. Call ListDocuments with no filters and page through DocumentIdentifiers.
9. Compare each row against the published AWS-managed catalog for CreatedDate, DocumentFormat, SchemaVersion, DocumentType, Categories, TargetType, PlatformTypes, Author, Description and ReviewStatus. Observe one constant CreatedDate across hundreds of rows, DocumentFormat 'JSON' on documents AWS publishes as 'YAML', Categories and TargetType absent on documents that carry them, and AWS-ConfigureS3BucketPublicAccessBlock's entry not matching the published one.
