Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.pending-appliance-rename-tags-and-delete-lifecycle backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.pending-appliance-rename-tags-and-delete-lifecycle|run#27|AssertionError|assert code == "ResourceNotFoundException", f"reading a node the appliance never had gave {code!r}"
Issue-Key: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns|run#28|AssertionError|assert got[:2] == (404, "ResourceNotFoundException"), (
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 2b1bf97709e5d7cf7851b639230e2cb9f16e746a

# backup-external node reads are 501 NotImplemented stubs: GetNode and VerifyNodes never refuse an unknown node with ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `2b1bf97709e5d7cf7851b639230e2cb9f16e746a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNode

## Description
Two net-new root causes in backup-external, both in the node-read surface of an appliance. Neither was marked ALREADY FILED or OWNED by the replay report, and no open issue names either operation (the only stub issue open for this service is 20261221T011455Z-backup-external-untagresource-stub.md, which covers UntagResource only). Both handlers still carry the generated `//! SCAFFOLDED, NOT IMPLEMENTED:` marker, so every call to them is answered HTTP 501 `NotImplemented` regardless of request or state.

Cause 1 of 2: GetNode answers 501 NotImplemented instead of a modelled refusal for a node the appliance never had.
Failing check id: backup-external.pending-appliance-rename-tags-and-delete-lifecycle
AWS: Smithy GetNode — GET /appliances/appliance/{ApplianceArn}/node/{NodeArn}, both labels @required with ApplianceArn pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}$ and NodeArn pattern ...:appliance-node:[a-zA-Z0-9-]{36}$; modelled errors include ResourceNotFoundException (httpError 404), ConflictException (409), ValidationException (400). Reading a node ARN that the named appliance has never discovered is a not-found condition: AWS answers 404 ResourceNotFoundException whose message is the fixed text "Node not found: " followed by the node ARN taken verbatim from the request (so the message ends in the node id the caller sent). Fixed text: "Node not found: "; variable part: the NodeArn from the request. Recorded behavior only for the message wording (the model does not document it); the check asserts exactly that shape.
Emulator: the call is answered with error code 'NotImplemented' (HTTP 501) — the replay reports `reading a node the appliance never had gave 'NotImplemented'`. No 404, no ResourceNotFoundException, no message.
Why: a client that reads a node to decide whether it exists cannot distinguish "absent" from "broken service". botocore does not classify 501/NotImplemented as a modelled error, so the retry and existence logic every appliance-deployment workflow is built on (read node -> if ResourceNotFoundException, deploy/wait) raises an unexpected error instead of taking the not-found branch, and the whole appliance lifecycle is unreachable past node enumeration.
Fix: implement the GetNode handler — look the node up on the appliance's node collection in this service's state, return the modelled GetNodeOutput for a known node, and raise the modelled ResourceNotFoundException (404) with the "Node not found: <NodeArn>" message for an unknown one. Remove the SCAFFOLDED marker from the handler module once implemented.

Cause 2 of 2: VerifyNodes answers 501 NotImplemented instead of a modelled refusal for an unknown node, an unknown appliance, or an empty NodeArns list.
Failing check id: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns
AWS: Smithy VerifyNodes — POST /appliances/node/verify-nodes, input ApplianceArn (@required, appliance ARN pattern) and NodeArns (@required list); modelled errors include ResourceNotFoundException (404), ConflictException (409), ValidationException (400). AWS refuses each negative class distinctly: a node the appliance never discovered -> 404 ResourceNotFoundException, message fixed text "Node " + the requested node id + " not found."; an appliance that does not exist -> 404 ResourceNotFoundException, message fixed text "Appliance not found: " + the requested appliance id; an empty NodeArns list -> 400 ValidationException with the fixed message "NodeArns must not be null or empty"; and VerifyNodes against an appliance already in state DELETED -> 409 ConflictException, message fixed text "Cannot verify nodes for appliance " + the appliance id + ": appliance is in state DELETED." In every one of these the only variable parts are the appliance/node ids taken from the request and the appliance's state value; the surrounding text is fixed. Recorded behavior only for the message wording; statuses and error codes are from the model.
Emulator: the first such call is answered (501, 'NotImplemented') — the replay reports `VerifyNodes of a node the appliance never discovered answered (501, 'NotImplemented')`. Because the operation is a stub, none of the four refusal classes above is produced, and a refused VerifyNodes also cannot be shown to leave the appliance PENDING with no nodes attached.
Why: VerifyNodes is the gate that promotes discovered nodes onto an appliance. A 501 means a client can neither verify nodes nor rely on the service to reject bad input: validation that AWS performs server-side (empty list, unknown appliance, deleted appliance) silently never happens, and callers that branch on ResourceNotFoundException/ConflictException see an unmodelled 501 instead.
Fix: implement the VerifyNodes handler — validate NodeArns is non-empty, resolve the appliance from this service's state (404 for an unknown appliance, 409 when its management status is not one that permits verification), resolve each node ARN against that appliance's nodes (404 for an unknown node), return the modelled VerifiedNodes list on success, and leave appliance state unchanged on every refusal. Remove the SCAFFOLDED marker from the handler module once implemented.

Traces: see trace_ids — backup-external.pending-appliance-rename-tags-and-delete-lifecycle (Cause 1) and backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns (Cause 2). Handler files: services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_node.rs:3-12 and services/service-com-amazonaws-backupexternal-backupexternal/src/ops/verify_nodes.rs:3-12 (both still carry the SCAFFOLDED, NOT IMPLEMENTED marker).

## Evidence
Cause 1 — GetNode on a node ARN the appliance never had.
Expected (AWS): HTTP 404, Error.Code = "ResourceNotFoundException", Error.Message = "Node not found: <NodeArn from the request>" (fixed text "Node not found: ", variable part the request's NodeArn, so the message ends in the node id sent).
Actual (emulator): Error.Code = "NotImplemented", HTTP 501. Replay assertion: `AssertionError: reading a node the appliance never had gave 'NotImplemented'` (check_backup_external_pending_appliance_rename_tags_and_delete_lifecycle.py line 170, from `bx.get_node(ApplianceArn=arn, NodeArn=ghost_node)`).

Cause 2 — VerifyNodes on a node the appliance never discovered.
Expected (AWS): (404, "ResourceNotFoundException", "Node <requested node id> not found."). Sibling classes recorded by the same check: unknown appliance -> (404, "ResourceNotFoundException", "Appliance not found: <requested appliance id>"); empty list -> (400, "ValidationException", "NodeArns must not be null or empty"); deleted appliance -> (409, "ConflictException", "Cannot verify nodes for appliance <appliance id>: appliance is in state DELETED.").
Actual (emulator): (501, 'NotImplemented'). Replay assertion: `AssertionError: VerifyNodes of a node the appliance never discovered answered (501, 'NotImplemented')` (check_backup_external_pending_appliance_refuses_unknown_nodes_and_unissued_provider_arns.py line 224, from `bx.verify_nodes(ApplianceArn=app_arn, NodeArns=[node_arn])`).

Smithy evidence (services/service-com-amazonaws-backupexternal-backupexternal/smithy-model/com-amazonaws-backupexternal-backupexternal.json): GetNode errors = [AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400]; VerifyNodes errors = the same set. Neither models a 501 or a NotImplemented error shape, so the emulator's answer is off-model entirely.

Source evidence: both handlers open with `//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented and asserts NOTHING about <op>'s real behaviour.`

## Steps to Reproduce
1. Create an appliance that stays PENDING with no nodes: CreateAppliance with an appliance IAM role, EnvironmentType EC2 or VMWARE, NodeFaultTolerance 1 and a network configuration; take its ApplianceArn.
2. Confirm ListNodes(ApplianceArn=<arn>) returns an empty Nodes list.
3. Cause 1: build a node ARN the appliance never had — arn:<partition>:backup-external:<region>:<account>:appliance-node:<fresh uuid4> — and call GetNode(ApplianceArn=<arn>, NodeArn=<ghost node arn>). Observe HTTP 501 with Error.Code "NotImplemented" instead of HTTP 404 ResourceNotFoundException with message "Node not found: <ghost node arn>".
4. Cause 2: call VerifyNodes(ApplianceArn=<arn>, NodeArns=[<ghost node arn>]). Observe (501, "NotImplemented") instead of (404, "ResourceNotFoundException", "Node <ghost node id> not found.").
5. Also exercise VerifyNodes' other refusal classes against the same stub: VerifyNodes on an appliance ARN with a fresh uuid id (expect 404 "Appliance not found: <id>"), VerifyNodes(ApplianceArn=<arn>, NodeArns=[]) (expect 400 "NodeArns must not be null or empty"), and VerifyNodes after DeleteAppliance has settled (expect 409 "Cannot verify nodes for appliance <id>: appliance is in state DELETED."). All are answered 501 NotImplemented.
6. Re-replay to confirm a fix: backup-external.pending-appliance-rename-tags-and-delete-lifecycle and backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns.
