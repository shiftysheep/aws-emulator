Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-create-and-migrate-workspace-to-new-bundle
Issue-Step: setup#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-and-migrate-workspace-to-new-bundle workspaces-create-and-rebuild-workspace workspaces-create-and-restore-workspace workspaces-create-primary-and-standby-workspace-dr workspaces-create-workspaces-batch-start-stop-reboot workspaces-operate-on-terminated-workspace-errors
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorCode
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.workspaces#WorkspacesService
Issue-Trace-Services: com.amazonaws.workspaces#WorkspacesService
Issue-Commit: 30de3eaf9692b1156d653bb738441d1c2e816799

# CreateWorkspaces reports ResourceNotFound.Bundle where AWS reports ResourceNotFound.Directory for an unregistered directory

> _Note: this issue was identified against the code base at commit `30de3eaf9692b1156d653bb738441d1c2e816799`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: CreateWorkspaces resolves the per-request references in the wrong order (or only resolves BundleId), so a request whose DirectoryId is not a registered WorkSpaces directory is rejected as an unknown bundle instead of an unknown directory. Fixture workspaces-create-and-migrate-workspace-to-new-bundle, step setup#3.

AWS: CreateWorkspaces never fails the whole call for a per-WorkSpace reference problem; it answers 200 and returns the offending element in FailedRequests with an ErrorCode/ErrorMessage pair naming the resource that could not be resolved (Smithy: CreateWorkspaces -> CreateWorkspacesResult.FailedRequests, FailedCreateWorkspaceRequest.{WorkspaceRequest,ErrorCode,ErrorMessage}; WorkspaceRequest.DirectoryId and WorkspaceRequest.BundleId are both @required, pattern ^((d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$))$ and ^wsb-[0-9a-z]{8,63}$ respectively; the operation's modelled errors are only InvalidParameterValuesException and ResourceLimitExceededException, so a missing resource is reported in-band). The ErrorCode/ErrorMessage text itself is not enumerated in the model, so it is recorded behavior only: for a WorkspaceRequest whose DirectoryId names a directory that is not registered in the region, AWS returns ErrorCode "ResourceNotFound.Directory" with ErrorMessage "The specified directory could not be found in the specified region." Both strings are entirely fixed text for this error class — AWS interpolates nothing from the request into them (the offending DirectoryId is conveyed by the echoed WorkspaceRequest member, not by the message). The parallel bundle error class is ErrorCode "ResourceNotFound.Bundle" with ErrorMessage "The specified bundle could not be found in the specified region.", again fixed text, and it applies only when the directory resolved and the BundleId did not. AWS therefore resolves the directory first and reports the bundle error only once the directory is known good.

Emulator: the call is answered 200 with a FailedRequests entry, but the entry carries ErrorCode "ResourceNotFound.Bundle" and ErrorMessage "The specified bundle could not be found in the specified region." for a request whose directory is the thing that does not exist. Replay reports, on $.FailedRequests[0].ErrorCode, expected 'ResourceNotFound.Directory', got 'ResourceNotFound.Bundle'; and on $.FailedRequests[0].ErrorMessage, expected 'The specified directory could not be found in the specified region.', got 'The specified bundle could not be found in the specified region.' The status (200), the FailedRequests shape and the echoed WorkspaceRequest all match — only the failure discriminator and its text are wrong. The same wrong pair is produced across six fixtures (five setup steps and one task step), so this is not one recording's quirk but the emulator's standing precedence for this operation.

Why: ErrorCode is the field a client branches on. A caller that distinguishes the two classes — register/repair the directory for ResourceNotFound.Directory versus pick a different bundle for ResourceNotFound.Bundle — is sent to remediate the wrong resource, retries with another bundle against a directory that will never accept it, and loops. Provisioning tooling that surfaces ErrorMessage to an operator reports a bundle catalog problem where the real fault is an unregistered directory. Because the failure is in-band (200, not an exception), nothing else in the response hints at the real cause, so the ErrorCode is the whole diagnosis. It also masks whatever directory-registration gap the emulator has, because every such request is reported as a bundle miss.

Fix: CreateWorkspaces' per-request validation in the workspaces service crate — the loop that builds FailedCreateWorkspaceRequest for each element of the input Workspaces list. It must resolve WorkspaceRequest.DirectoryId against the registered-directory state FIRST and emit ResourceNotFound.Directory with the fixed directory message when that lookup misses, and only fall through to the BundleId lookup (and ResourceNotFound.Bundle with the fixed bundle message) when the directory resolved. Both message strings belong in the operation's error-construction code as fixed text with no request values interpolated; the underlying directory-registration state the lookup consults may also need to be seeded so a legitimately registered directory resolves.

Traces: workspaces-create-and-migrate-workspace-to-new-bundle#setup#3 (representative); the cluster's other members are workspaces-create-and-rebuild-workspace#task#3, workspaces-create-and-restore-workspace#setup#3, workspaces-create-primary-and-standby-workspace-dr#setup#3, workspaces-create-workspaces-batch-start-stop-reboot#task#3 and workspaces-operate-on-terminated-workspace-errors#setup#3. No open issue covers this; the only other workspaces wire divergence in this sweep (DescribeWorkspaceBundles NextToken) is already owned by 20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md and is a distinct fault.

## Evidence
Replay of fixture workspaces-create-and-migrate-workspace-to-new-bundle, step setup#3, operation CreateWorkspaces (service workspaces), verdict mismatch.

Expected status 200, actual status 200 — the divergence is in the body:
  $.FailedRequests[0].ErrorCode: value_mismatch (expected 'ResourceNotFound.Directory', got 'ResourceNotFound.Bundle')
  $.FailedRequests[0].ErrorMessage: value_mismatch (expected 'The specified directory could not be found in the specified region.', got 'The specified bundle could not be found in the specified region.')

Fixed vs variable text: for this error class both the code and the message are wholly fixed text in AWS's response — 'ResourceNotFound.Directory' and 'The specified directory could not be found in the specified region.' contain no value taken from the request or from emulator state. The failing request's identity is carried by the echoed FailedRequests[0].WorkspaceRequest, which matched.

Divergence key: service=workspaces|CreateWorkspaces|status=200->200|keys=$.FailedRequests[0].ErrorCode,$.FailedRequests[0].ErrorMessage
Cluster size: 6 steps (affected_count 6). stub_path empty, owned_by empty — not blocked by an unimplemented operation and not owned by any open issue.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Fixture workspaces-create-and-migrate-workspace-to-new-bundle reaches step setup#3, which issues CreateWorkspaces with a Workspaces list whose element names a DirectoryId that is not a registered WorkSpaces directory in the region (and a BundleId the emulator also cannot resolve).
4. Observe the 200 response: FailedRequests[0].ErrorCode is 'ResourceNotFound.Bundle' and FailedRequests[0].ErrorMessage is 'The specified bundle could not be found in the specified region.', where the recording has 'ResourceNotFound.Directory' and 'The specified directory could not be found in the specified region.'
5. The same substitution reproduces at workspaces-create-and-rebuild-workspace#task#3, workspaces-create-and-restore-workspace#setup#3, workspaces-create-primary-and-standby-workspace-dr#setup#3, workspaces-create-workspaces-batch-start-stop-reboot#task#3 and workspaces-operate-on-terminated-workspace-errors#setup#3.
