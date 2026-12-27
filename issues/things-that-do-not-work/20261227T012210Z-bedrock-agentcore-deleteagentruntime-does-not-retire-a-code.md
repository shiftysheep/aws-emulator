Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.session-storage-filename-over-255-bytes-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.session-storage-filename-over-255-bytes-rejected|_retire#14|AssertionError|assert _runtime_gone(control, runtime_id, budget), (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 7d9e8e2b89a2c8f6015261f27449d8f03ad15607

# bedrock-agentcore: DeleteAgentRuntime does not retire a code-package agent runtime — GetAgentRuntime keeps serving it after the 202, and the runtime lifecycle consumes the caller's whole budget

> _Note: this issue was identified against the code base at commit `7d9e8e2b89a2c8f6015261f27449d8f03ad15607`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAgentRuntime

## Description
Cause 1 of 1: a code-package (agentRuntimeArtifact.codeConfiguration) agent runtime is never retired by DeleteAgentRuntime: after the delete is accepted, GetAgentRuntime on the same agentRuntimeId keeps answering 200 with the runtime instead of converging to a 404 ResourceNotFoundException, and the runtime's own lifecycle (CREATING -> READY, then DELETING -> gone) does not converge inside the window a client budgets for it. Failing check id for this cause: bedrock-agentcore.session-storage-filename-over-255-bytes-rejected.

AWS: Smithy (bedrock-agentcore-control) — DeleteAgentRuntime is @http(code: 202, method: DELETE, uri: "/runtimes/{agentRuntimeId}/") and @idempotent; its output carries a required `status` targeting the enum AgentRuntimeStatus (CREATING | CREATE_FAILED | UPDATING | UPDATE_FAILED | READY | DELETING | DELETE_FAILED). GetAgentRuntime is @http(code: 200, method: GET, uri: "/runtimes/{agentRuntimeId}/") @readonly and models ResourceNotFoundException (httpError 404) among its errors. The 202 plus the DELETING member exist because deletion is asynchronous and then CONVERGES: in AWS a caller that polls GetAgentRuntime after a DELETE sees status 'DELETING' for a bounded period and then gets ResourceNotFoundException (404, code `ResourceNotFoundException`) — the fixed text of that error class, with the resource identifier from the request supplying its variable part — at which point the id is free and the runtime's dependencies (its package bucket, its execution role, its log group) can be torn down. DELETING is a transient state, never a resting one. The same bound applies to creation: CreateAgentRuntime (202, status 'CREATING') must leave CREATING for READY or CREATE_FAILED with a populated `failureReason`.

Emulator: the functional part of the check passes against the emulator — a 255-byte file name is created under the session-storage mount, a 256-byte name is refused with 'File name too long' and a non-zero exit, and the mount lists only the 255-byte name — so the runtime does reach READY and InvokeAgentRuntimeCommand does serve the transcript. What never settles is the lifecycle around it: by the time the check reaches teardown its whole time budget has been spent inside the runtime's create/settle and command phases (the remaining teardown budget computes to 0 s), and the read taken right after `delete_agent_runtime(agentRuntimeId=...)` still returns the runtime rather than ResourceNotFoundException, so the check fails with `AssertionError: the runtime was still readable 0 s after its delete` (check_bedrock_agentcore_session_storage_filename_over_255_bytes_rejected.py line 207, in _retire, via _runtime_gone -> control.get_agent_runtime). Hypothesis: the stored runtime record is not advanced to a terminal DELETING -> removed transition by DeleteAgentRuntime (the open issue 20261226T044405Z-bedrock-agentcore-a-code-package-codeconfiguration-agent-runtime.md reports the mirror-image problem on the creation side — a code-package runtime that never leaves CREATING — which is consistent with a lifecycle that is not driven to any terminal state, and whose slowness is what exhausts the budget here). Neither that issue nor 20261225T011729Z-bedrock-agentcore-2-net-new-invokeagentruntimecommand-causes-a.md carries this check's replay key or covers the delete side.

Why: a client that follows the documented lifecycle — DELETE, then poll GetAgentRuntime until it answers ResourceNotFoundException before deleting the role/bucket/log group the runtime used — never terminates. Orchestration that reclaims a runtime name or tears down its dependencies (CloudFormation/CDK custom resources, CI cleanup scripts) hangs or leaks instead of completing, and a caller can never distinguish 'still deleting' from 'deletion stuck', because no terminal status and no 404 ever arrives. The leak is compounding: every runtime a test or deploy creates stays readable forever.

Fix: the agent-runtime lifecycle state machine behind DeleteAgentRuntime in the bedrock-agentcore-control service and the state GetAgentRuntime reads. DeleteAgentRuntime must mark the stored runtime DELETING, answer 202 with that status, and drive the record to removal in bounded time (or to DELETE_FAILED with a `failureReason`); GetAgentRuntime must then serve 404 ResourceNotFoundException for the removed id. The same bound belongs on the creation transition so a runtime reaches READY promptly rather than consuming a caller's entire window.

Traces: bedrock-agentcore.session-storage-filename-over-255-bytes-rejected (all storage assertions pass; the failure is the post-delete read in _retire).

## Evidence
Expected (AWS): DeleteAgentRuntime answers 202 with status 'DELETING'; a caller polling GetAgentRuntime(agentRuntimeId=<id>) sees 'DELETING' for a bounded window and then receives HTTP 404 with error code `ResourceNotFoundException` for that id. Creation likewise leaves CREATING for READY (or CREATE_FAILED + failureReason) within the provisioning window.

Actual (emulator): after delete_agent_runtime(agentRuntimeId=<id>) the very next GetAgentRuntime still answers 200 with the runtime — no ResourceNotFoundException is ever served — and the create/settle phase has already consumed the check's entire run budget, leaving 0 s to poll for convergence.
  - bedrock-agentcore.session-storage-filename-over-255-bytes-rejected:
      AssertionError: the runtime was still readable 0 s after its delete
      (check_bedrock_agentcore_session_storage_filename_over_255_bytes_rejected.py line 258, in run -> line 207, in _retire -> _runtime_gone -> control.get_agent_runtime)
      The preceding data-plane assertions all pass: mkdir of a 255-byte (128-character) name returns exitCode 0/COMPLETED, mkdir of a 256-byte name returns a non-zero exit with 'File name too long' on stderr, and `ls -1A /mnt/ws` lists only the 255-byte name.

## Steps to Reproduce
1. Create an S3 bucket and put a zip containing a single-file HTTP agent (200 on GET /ping, 200 JSON on POST) at key code/agent.zip.
2. Create an IAM role trusted by bedrock-agentcore.amazonaws.com with s3:GetObject on that key and logs:CreateLogGroup/CreateLogStream/PutLogEvents on /aws/bedrock-agentcore/*.
3. bedrock-agentcore-control CreateAgentRuntime with agentRuntimeArtifact={"codeConfiguration":{"code":{"s3":{"bucket":<bucket>,"prefix":"code/agent.zip"}},"runtime":"PYTHON_3_13","entryPoint":["main.py"]}}, networkConfiguration={"networkMode":"PUBLIC"}, protocolConfiguration={"serverProtocol":"HTTP"}, filesystemConfigurations=[{"sessionStorage":{"mountPath":"/mnt/ws"}}]; poll GetAgentRuntime until READY (note how long this takes).
4. Run any InvokeAgentRuntimeCommand in a session against the mount (e.g. mkdir of a 255-byte name), then StopRuntimeSession.
5. Call DeleteAgentRuntime(agentRuntimeId=<id>) and immediately poll GetAgentRuntime(agentRuntimeId=<id>).
   Expected: the delete answers 202 with status 'DELETING'; within the deletion window GetAgentRuntime answers HTTP 404 ResourceNotFoundException and the runtime's dependencies can be deleted.
   Actual: GetAgentRuntime keeps answering 200 with the runtime; no 404 ResourceNotFoundException ever arrives, so dependency cleanup guarded on the runtime being gone never runs.
