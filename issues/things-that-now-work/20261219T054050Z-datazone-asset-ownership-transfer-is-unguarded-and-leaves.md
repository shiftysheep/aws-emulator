Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-owner-transfer-preconditions-rejected
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-owner-transfer-preconditions-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|UpdateAssetOwner|4xx->2xx|$.message
Issue-Key: datazone|UpdateAssetOwner|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|UpdateAssetOwner|4xx->2xx|status
Issue-Key: datazone|GetAsset|2xx->2xx|$.ownershipTransfer
Issue-Key: datazone|GetAsset|2xx->2xx|$.revision
Issue-Key: datazone|DeleteAsset|2xx->4xx|status
Issue-Key: datazone|DeleteAssetType|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2384fcc4c9e5bd89ef8a103d0b5a4301de8009be

# datazone asset ownership transfer is unguarded and leaves the asset undeletable

> _Note: this issue was identified against the code base at commit `2384fcc4c9e5bd89ef8a103d0b5a4301de8009be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAssetOwner

## Description
This bundle carries 4 net-new causes, all rooted in UpdateAssetOwner: the emulator accepts an ownership transfer that AWS refuses, then records transfer state on the asset and uses that state to block teardown. No open issue carries any of these replay keys.

Cause 1 of 4: UpdateAssetOwner accepts a transfer AWS rejects on a precondition.
AWS: Smithy datazone UpdateAssetOwner — PATCH /v2/domains/{domainIdentifier}/assets/{identifier}, success code 202, modeled errors include ValidationException (httpError 400). Ownership transfer is only supported for assets backed by a Glue table; an asset of any other type is refused. Recorded response: HTTP 400 with body {"message": "Ownership transfer is only supported for Glue table assets."} and an x-amzn-errortype header naming the error class. The message is entirely fixed text for this error class — it has no variable parts taken from the request or state.
Emulator: answers HTTP 202 with a success payload; no body member $.message and no $headers.x-amzn-errortype are emitted at all.
Why: a client calling UpdateAssetOwner on an asset that cannot be transferred is told the transfer was accepted. It sees no ValidationException to branch on, so it reports success for an operation AWS never performed and proceeds as if the asset had changed owning project.
Fix: UpdateAssetOwner's validation — the precondition check on the asset's backing type must run before any state change and must raise ValidationException (400) with that message.
Traces: datazone-asset-owner-transfer-preconditions-rejected#task#11 (also task#12).

Cause 2 of 4: GetAsset reports a bumped revision and an ownershipTransfer block after the refused transfer.
AWS: Smithy datazone GetAsset — GET /v2/domains/{domainIdentifier}/assets/{identifier}, 200; output members include revision (required) and the optional ownershipTransfer (target AssetOwnershipTransfer). Because AWS refuses the transfer (Cause 1), the asset is unchanged: the recording reads back the asset's original revision and NO ownershipTransfer member at all.
Emulator: returns revision incremented by one relative to the recorded value, and an ownershipTransfer object with status IN_PROGRESS plus sourceProjectId/targetProjectId/startedAt/updatedAt. (The recorded ids and epoch values are per-run; the requirement is that the member is absent and the revision is not bumped.)
Why: a client that reads the asset back after the rejected call sees a transfer in progress that AWS never started, and an optimistic-concurrency client keyed on revision computes the wrong revision for its next write.
Fix: UpdateAssetOwner's state mutation — a refused transfer must not write ownershipTransfer nor bump the asset revision; GetAsset's serializer must omit ownershipTransfer when no transfer exists.
Traces: datazone-asset-owner-transfer-preconditions-rejected#task#13 (also task#14).

Cause 3 of 4: DeleteAsset refuses with ConflictException instead of deleting the asset.
AWS: Smithy datazone DeleteAsset — DELETE /v2/domains/{domainIdentifier}/assets/{identifier}, success code 204 (empty output); ConflictException (409) is modeled but AWS does not raise it here, because no transfer is outstanding. Recorded response: HTTP 204.
Emulator: answers HTTP 409.
Why: the asset cannot be deleted, so a client's cleanup path fails permanently and the domain accumulates assets that can never be removed — a teardown that AWS completes blocks forever against the emulator.
Fix: DeleteAsset's handler — the conflict guard is keyed on the spurious ownershipTransfer state written by Cause 2; once that state is not written, the delete must succeed with 204.
Traces: datazone-asset-owner-transfer-preconditions-rejected#teardown#15 (also teardown#16).

Cause 4 of 4: DeleteAssetType refuses with ConflictException instead of deleting the asset type.
AWS: Smithy datazone DeleteAssetType — DELETE /v2/domains/{domainIdentifier}/asset-types/{identifier}, success code 204 (empty output); ConflictException (409) is modeled for an asset type still in use. Recorded response: HTTP 204, because the asset using that type was deleted first.
Emulator: answers HTTP 409.
Why: the custom asset type is undeletable, so a client can never finish tearing down a domain it provisioned; the 409 also misleads a client into believing some other resource still references the type.
Fix: DeleteAssetType's handler — the in-use guard must reflect the asset actually having been deleted (Cause 3), and must stop counting assets held only by the stale transfer state.
Traces: datazone-asset-owner-transfer-preconditions-rejected#teardown#17.

## Evidence
Replay of fixture datazone-asset-owner-transfer-preconditions-rejected (service datazone, all 4 clusters verdict=mismatch, owned_by empty):

1) step task#11, UpdateAssetOwner: expected status 400, got 202. $.message: missing (expected 'Ownership transfer is only supported for Glue table assets.', got None). $headers.x-amzn-errortype: missing (expected an error-type header, got None). Cluster also covers task#12.

2) step task#13, GetAsset: status 200->200. $.revision: value_mismatch (expected '1', got '2'). $.ownershipTransfer: unexpected_present (expected absent, got {'status': 'IN_PROGRESS', 'sourceProjectId': ..., 'targetProjectId': ..., 'startedAt': ..., 'updatedAt': ...}). Cluster also covers task#14.

3) step teardown#15, DeleteAsset: status: expected 204, got 409. Cluster also covers teardown#16.

4) step teardown#17, DeleteAssetType: status: expected 204, got 409.

Smithy citations: UpdateAssetOwner http {method: PATCH, uri: /v2/domains/{domainIdentifier}/assets/{identifier}, code: 202}, errors include ValidationException/400; GetAsset output member ownershipTransfer -> AssetOwnershipTransfer (optional), revision required; DeleteAsset http code 204, errors include ConflictException/409; DeleteAssetType http code 204, errors include ConflictException/409.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture datazone-asset-owner-transfer-preconditions-rejected.
3. Step task#11 calls UpdateAssetOwner on an asset of a custom (non-Glue-table) asset type: observe 202 instead of 400 ValidationException with message 'Ownership transfer is only supported for Glue table assets.'
4. Step task#13 calls GetAsset for the same asset: observe revision bumped by one and an ownershipTransfer block with status IN_PROGRESS, where the recording has the original revision and no ownershipTransfer member.
5. Step teardown#15 calls DeleteAsset for that asset: observe 409 instead of 204.
6. Step teardown#17 calls DeleteAssetType for the custom asset type: observe 409 instead of 204.
