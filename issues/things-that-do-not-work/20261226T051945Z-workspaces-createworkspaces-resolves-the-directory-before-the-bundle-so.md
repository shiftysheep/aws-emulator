Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorCode
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.workspaces#WorkspacesService
Issue-Trace-Services: com.amazonaws.workspaces#WorkspacesService
Issue-Commit: c4747729435403025269518325bc4a7847244c28

# CreateWorkspaces resolves the directory before the bundle, so an element AWS refuses as ResourceNotFound.Bundle is refused as ResourceNotFound.Directory

> _Note: this issue was identified against the code base at commit `c4747729435403025269518325bc4a7847244c28`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: the per-item resource-resolution ORDER inside a CreateWorkspaces batch element is wrong, so a refused element is attributed to the wrong resource and carries the wrong per-item ErrorCode/ErrorMessage pair.

AWS: CreateWorkspaces judges every WorkspaceRequest in the batch on its own and reports a refused element inside a 200 response as a FailedRequests entry (Smithy: CreateWorkspaces -> CreateWorkspacesResult$FailedRequests : FailedCreateWorkspaceRequests; the operation models only InvalidParameterValuesException and ResourceLimitExceededException as top-level errors, neither of which is a missing-resource error). FailedCreateWorkspaceRequest$ErrorCode targets com.amazonaws.workspaces#ErrorType ("The error code that is returned if the WorkSpace cannot be created"), a free-form per-item code with no enum, and ErrorMessage targets Description ("The text of the error message that is returned if the WorkSpace cannot be created"). The model does not state which of the element's named resources is resolved first, so this is recorded behavior only: for the element at FailedRequests[1] of this batch, the recorded AWS response reports ErrorCode 'ResourceNotFound.Bundle' with ErrorMessage 'The specified bundle could not be found in the specified region.' — i.e. AWS attributes the element to its unresolvable BUNDLE (WorkspaceRequest$BundleId, pattern ^wsb-[0-9a-z]{8,63}$) rather than to its directory (WorkspaceRequest$DirectoryId, pattern ^((d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$))$). Both members of that pair are fixed text for the error class: the sentence 'The specified bundle could not be found in the specified region.' carries no value from the request or from state, and the code 'ResourceNotFound.Bundle' is the dotted <Condition>.<Resource> per-item spelling for an unresolvable bundle. Nothing in either string is request- or run-derived.

Emulator: the same step answers 200 with the element present at the same position in FailedRequests, but with ErrorCode 'ResourceNotFound.Directory' and ErrorMessage 'The specified directory could not be found in the specified region.'. The handler's state transition resolves the CONTAINER first by design: crate::state::WorkspacesState::create_workspace checks `self.directories.contains_key(&request.directory_id)` and returns ERROR_CODE_DIRECTORY_NOT_FOUND / MESSAGE_DIRECTORY_NOT_FOUND before it ever consults `self.bundle_ids`, with an explicit comment asserting that this is what AWS answers for an element where neither resource resolves. The replayed recording contradicts that assertion: the bundle must be resolved (and reported) first for this element, so the directory check must not pre-empt the bundle check.

Why: FailedRequests is the ONLY channel this operation has for a per-element refusal (the response is a 200 either way), so a client branches on the per-item ErrorCode to decide what to repair. A client told 'ResourceNotFound.Directory' re-runs directory discovery (DescribeWorkspaceDirectories / RegisterWorkspaceDirectory) and resubmits the same unusable BundleId, looping forever, while the element AWS told it to repair with DescribeWorkspaceBundles is never corrected. Any client that keys retry or remediation off the code — or surfaces ErrorMessage to an operator — is sent at the wrong resource.

Fix: the per-item resolution order in the CreateWorkspaces state transition — `create_workspace` in the WorkSpaces service state (the function that returns the (ErrorCode, ErrorMessage) pair the handler copies into FailedCreateWorkspaceRequest). The bundle must be resolved before the directory so that an element whose bundle does not resolve is reported as ResourceNotFound.Bundle / 'The specified bundle could not be found in the specified region.' regardless of whether its DirectoryId also resolves; the directory refusal stays ResourceNotFound.Directory / 'The specified directory could not be found in the specified region.' for an element whose bundle resolved and whose directory did not. The handler itself (ops/create_workspaces.rs) needs no change — it already echoes whatever pair the state returns, at the submitted position, inside a 200.

Traces: workspaces-create-workspaces-batch-start-stop-reboot#task#3 (CreateWorkspaces, expected 200 / actual 200, diverging at $.FailedRequests[1].ErrorCode and $.FailedRequests[1].ErrorMessage). Code citations: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs lines 1812-1875 (check order, directory check at 1857-1862, bundle check at 1870-1875) and lines 190-227 (the ERROR_CODE_*/MESSAGE_* constants); services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs lines 176-217 (the echo of the returned pair). Related but NOT covering this: the open issue 20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md concerns DescribeWorkspaceBundles pagination tokens only.

## Evidence
Step workspaces-create-workspaces-batch-start-stop-reboot#task#3, operation CreateWorkspaces, verdict mismatch, expected HTTP 200 / actual HTTP 200.

Expected (recorded AWS):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Bundle"
  $.FailedRequests[1].ErrorMessage = "The specified bundle could not be found in the specified region."

Actual (emulator):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Directory"
  $.FailedRequests[1].ErrorMessage = "The specified directory could not be found in the specified region."

Both strings are wholly fixed text for their error class — neither interpolates any id, name, limit, timestamp or request id — so the divergence is entirely in which resource the element was attributed to, not in a per-run value. Every other member of the response, including the echoed WorkspaceRequest at that position and the entries in PendingRequests, matched.

## Steps to Reproduce
1. Replay fixture `workspaces-create-workspaces-batch-start-stop-reboot` against the emulator and stop at step `task#3`.
2. That step issues CreateWorkspaces with a multi-element Workspaces batch; the element reported at FailedRequests[1] names a BundleId the service holds no bundle for.
3. Read $.FailedRequests[1].ErrorCode and $.FailedRequests[1].ErrorMessage from the 200 response.
4. Observe 'ResourceNotFound.Directory' / 'The specified directory could not be found in the specified region.' where the recording carries 'ResourceNotFound.Bundle' / 'The specified bundle could not be found in the specified region.'.
5. Equivalently, call CreateWorkspaces with a single element whose BundleId resolves to no stored bundle: the emulator reports the directory refusal whenever the DirectoryId check fails first, instead of reporting the bundle refusal.
