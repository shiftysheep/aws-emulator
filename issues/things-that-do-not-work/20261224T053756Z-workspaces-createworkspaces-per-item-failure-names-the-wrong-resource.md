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
Issue-Commit: cd755e98566eccb17827911fd7018bcedbba4db5

# CreateWorkspaces per-item failure names the wrong resource: ResourceNotFound.Directory instead of ResourceNotFound.Bundle

> _Note: this issue was identified against the code base at commit `cd755e98566eccb17827911fd7018bcedbba4db5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: CreateWorkspaces answers 200 with the batch element at FailedRequests[1] classified against the wrong resource.

AWS: CreateWorkspaces models no missing-resource error (Smithy: CreateWorkspaces -> CreateWorkspacesResult{FailedRequests: FailedCreateWorkspaceRequests, PendingRequests}; errors InvalidParameterValuesException, ResourceLimitExceededException only), so an element that cannot be satisfied is reported in place in FailedRequests with FailedCreateWorkspaceRequest.ErrorCode (target ErrorType, "the error code that is returned if the WorkSpace cannot be created") and .ErrorMessage. The model does not publish the per-item code vocabulary, so this is recorded behavior only: for the element at index 1 of this batch the recorded AWS response carries ErrorCode 'ResourceNotFound.Bundle' and ErrorMessage 'The specified bundle could not be found in the specified region.' — the element is reported against the BUNDLE its BundleId names. The message's text is fixed for this error class (no request- or state-derived parts); the load-bearing requirement is the pairing of that code with that sentence, and that the element is judged against the bundle rather than the directory.

Emulator: the same element comes back with ErrorCode 'ResourceNotFound.Directory' and ErrorMessage 'The specified directory could not be found in the specified region.' (HTTP 200 either way; every other member of the response, including the echoed WorkspaceRequest and the other FailedRequests/PendingRequests entries, matches). Hypothesis: the per-element judgement in services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs resolves the directory BEFORE the bundle and returns on the first failure, so an element whose DirectoryId does not resolve is always reported as ResourceNotFound.Directory "whatever its other members resolve to" — the comment there asserts that is what AWS answers when neither resolves, and this recording contradicts that assertion: AWS reports the bundle.

Why: a client branches on FailedCreateWorkspaceRequest.ErrorCode to decide what to repair before retrying the element — re-register/look up a directory vs. pick a valid bundle from DescribeWorkspaceBundles. Against the emulator it is told the directory is missing when AWS says the bundle is, so an automated remediation loop repairs the wrong input, retries the identical BundleId, and fails forever; a human reading the ErrorMessage is sent to the wrong console page.

Fix: the per-item classification in the CreateWorkspaces state transition (state.rs create_workspace, the ordered resolve of DirectoryId then BundleId) — the precedence of the bundle check versus the directory check for an element where both fail to resolve, not the handler's serialization, which echoes whatever code the transition returns.

Traces: workspaces-create-workspaces-batch-start-stop-reboot#task#3 (CreateWorkspaces, $.FailedRequests[1].ErrorCode and $.FailedRequests[1].ErrorMessage).

## Evidence
Fixture workspaces-create-workspaces-batch-start-stop-reboot, step task#3, operation CreateWorkspaces. Expected status 200, actual status 200.

Expected (recorded AWS):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Bundle"
  $.FailedRequests[1].ErrorMessage = "The specified bundle could not be found in the specified region."

Actual (emulator):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Directory"
  $.FailedRequests[1].ErrorMessage = "The specified directory could not be found in the specified region."

Replay detail: "$.FailedRequests[1].ErrorCode: value_mismatch (expected 'ResourceNotFound.Bundle', got 'ResourceNotFound.Directory')\n$.FailedRequests[1].ErrorMessage: value_mismatch (expected 'The specified bundle could not be found in the specified region.', got 'The specified directory could not be found in the specified region.')". Verdict: mismatch; affected_count 1.

Source of the emulator behavior: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs lines 1812-1875 (create_workspace: directory lookup returns ERROR_CODE_DIRECTORY_NOT_FOUND before the bundle lookup can return ERROR_CODE_BUNDLE_NOT_FOUND); the code constants are defined at lines 203-227 of the same file.

## Steps to Reproduce
1. Boot the emulator and replay fixture workspaces-create-workspaces-batch-start-stop-reboot, step task#3 (CreateWorkspaces with a batch whose element at index 1 cannot be satisfied).
2. Compare $.FailedRequests[1].ErrorCode / .ErrorMessage against the recorded response: the recording carries ResourceNotFound.Bundle / "The specified bundle could not be found in the specified region.", the emulator answers ResourceNotFound.Directory / "The specified directory could not be found in the specified region.".
3. Equivalently, submit a CreateWorkspaces batch containing one element whose DirectoryId is not registered with WorkSpaces and whose BundleId names no stored bundle: the element must be reported against the bundle.
