Issue-Source: trace-sweep-divergence
Issue-Trace: group-attribute-and-configuration-refusals
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: group-attribute-and-configuration-refusals resource-groups-create-group-owner-length-bound
Issue-Shape-Id: com.amazonaws.resourcegroups#Ardi
Issue-Key: resource-groups|GetGroupConfiguration|4xx->2xx|$.Message
Issue-Key: resource-groups|GetGroupConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|GetGroupConfiguration|4xx->2xx|status
Issue-Key: resource-groups|GetGroup|4xx->2xx|$.Message
Issue-Key: resource-groups|GetGroup|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|GetGroup|4xx->2xx|status
Issue-Related: 20261216T234900Z-resource-groups-accepts-requests-aws-refuses-creategroup-updategroup.md
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.resourcegroups#Ardi
Issue-Commit: 3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d

# resource-groups answers success for a group that does not exist instead of NotFoundException

> _Note: this issue was identified against the code base at commit `3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGroupConfiguration

## Description
Three net-new root causes: operations that must resolve a group against state answer their success status for a group that is not there, rather than the modeled NotFoundException. All three must be closed before submitting.

Cause 1 of 3 - PutGroupConfiguration on an unknown group is accepted.
AWS: Smithy - PutGroupConfiguration models NotFoundException (httpError 404) and its success code is 202. Addressed to a group identifier that resolves to no group, AWS answers HTTP 404 with x-amzn-errortype NotFoundException and Message "The specified group does not exist" - entirely fixed text, no variable parts - and stores nothing.
Emulator: HTTP 202 with an empty body, no Message and no x-amzn-errortype; the configuration is accepted for a group that does not exist.
Why: a client writing a configuration to a mistyped or deleted group believes the write landed; the error that would have surfaced the typo never arrives, and the emulator accumulates configuration state with no owning group.
Fix: PutGroupConfiguration's handler in resource-groups - resolve the Group member against state and raise NotFoundException before accepting the configuration.
Traces: group-attribute-and-configuration-refusals#task#15.

Cause 2 of 3 - GetGroupConfiguration on an unknown group answers 200.
AWS: Smithy - GetGroupConfiguration models NotFoundException (httpError 404); its output carries GroupConfiguration. For an identifier that resolves to no group, AWS answers HTTP 404, x-amzn-errortype NotFoundException and Message "The specified group does not exist" (fixed text).
Emulator: HTTP 200 with no error fields - a read of a non-existent group succeeds.
Why: a client cannot tell 'group absent' from 'group present with no configuration'; existence probes built on GetGroupConfiguration report every identifier as live.
Fix: GetGroupConfiguration's handler in resource-groups - resolve the group first and raise NotFoundException when it is absent.
Traces: group-attribute-and-configuration-refusals#task#16.

Cause 3 of 3 - GetGroup answers 200 for a group AWS never created.
AWS: Smithy - GetGroup models NotFoundException (httpError 404) and returns Group on success. After a CreateGroup that AWS refuses, the name holds no group, so GetGroup answers HTTP 404, x-amzn-errortype NotFoundException and Message "The specified group does not exist" (fixed text).
Emulator: HTTP 200 with a Group body for that name.
Why: the client's view of what exists diverges permanently from AWS's - a name AWS left free is occupied, so a later create of the same name collides and reads return a group that should not exist.
Fix: GetGroup's handler in resource-groups must raise NotFoundException for an unresolved identifier; note this step's 200 is also downstream of the accepted-but-invalid CreateGroup filed in the companion input-validation issue (group-attribute-and-configuration-refusals#task#3 / resource-groups-create-group-owner-length-bound#task#1), so verify both the not-found path and that no group is written by a refused create.
Traces: resource-groups-create-group-owner-length-bound#task#3.

## Evidence
Wire replay of simparity-wire-aws-v1.

Cause 1 - group-attribute-and-configuration-refusals#task#15 (PutGroupConfiguration): status expected 404, got 202; $.Message expected 'The specified group does not exist', got none; $headers.x-amzn-errortype expected (error shape), got none.

Cause 2 - group-attribute-and-configuration-refusals#task#16 (GetGroupConfiguration): status expected 404, got 200; $.Message expected 'The specified group does not exist', got none; x-amzn-errortype missing.

Cause 3 - resource-groups-create-group-owner-length-bound#task#3 (GetGroup): status expected 404, got 200; $.Message expected 'The specified group does not exist', got none; x-amzn-errortype missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Cause 1: POST /put-group-configuration (PutGroupConfiguration) naming a group identifier that was never created. Emulator answers 202; AWS answers 404 NotFoundException 'The specified group does not exist'. Replay group-attribute-and-configuration-refusals#task#15.
3. Cause 2: POST /get-group-configuration (GetGroupConfiguration) for the same unknown identifier. Emulator answers 200; AWS answers 404 NotFoundException. Replay group-attribute-and-configuration-refusals#task#16.
4. Cause 3: issue a CreateGroup that AWS refuses (e.g. missing ResourceQuery/Configuration), then POST /get-group (GetGroup) for that name. Emulator answers 200 with a Group; AWS answers 404 NotFoundException. Replay resource-groups-create-group-owner-length-bound#task#3.
