Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-portal-create-read-list-delete
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-portal-create-read-list-delete apiportal-unpublished-portal-lifecycle
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|CreatePortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Key: apiportal|CreatePortal|2xx->2xx|$.publishStatus
Issue-Key: apiportal|GetPortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Key: apiportal|GetPortal|2xx->2xx|$.preview
Issue-Key: apiportal|GetPortal|2xx->2xx|$.publishStatus
Issue-Key: apiportal|ListPortals|2xx->2xx|$.items[*]
Issue-Key: apiportal|ListPortals|2xx->2xx|$.items[*].endpointConfiguration.portalDefaultDomainName
Issue-Key: apiportal|GetPortal|2xx->2xx|$.portalContent.description
Issue-Key: apiportal|GetPortal|2xx->2xx|$.portalContent.displayName
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: d33cd96073941eca3a4b42e0e81457a29e7e22c4

# apiportal portal reads omit publishStatus and preview, serve a non-own default domain, and drop UpdatePortal content edits

> _Note: this issue was identified against the code base at commit `d33cd96073941eca3a4b42e0e81457a29e7e22c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPortal

## Description
The emulator's portal resource is modelled and serialized incompletely: the publish state is never materialized, the preview member is never emitted, the default domain it advertises is not a name the emulator itself answers on, and UpdatePortal does not persist portalContent edits. SIX causes, all on service apiportal, all reached through the portal lifecycle (CreatePortal -> GetPortal -> ListPortals -> UpdatePortal -> GetPortal). Every cause must be closed before this issue is submitted.

Cause 1 of 6: CreatePortal response omits publishStatus.
AWS: Smithy: CreatePortal -> CreatePortalResponse.publishStatus, target PublishStatus (enum: PUBLISHED, PUBLISH_IN_PROGRESS, PUBLISH_FAILED, DISABLE_IN_PROGRESS, DISABLE_FAILED, DISABLED); HTTP 201 POST /portals. The recording shows a freshly created, never-published portal carrying publishStatus = "DISABLED" in the 201 body.
Emulator: 201 with the correct status code, but $.publishStatus is absent from the body entirely (expected 'DISABLED', got None).
Why: a client that branches on the publish state of the portal it just created (console flows, CDK/CFN-style converge loops, any "publish when DISABLED" automation) sees an absent member, reads it as "unknown/never set", and either skips the publish step or loops waiting for a value that never arrives.
Fix: the CreatePortal handler's portal state record (the portal must be created with a publish state, DISABLED, rather than leaving it unset) and the portal serializer shared by Create/Get/List/Update.
Traces: apiportal-portal-create-read-list-delete#task#1; apiportal-unpublished-portal-lifecycle#task#4.

Cause 2 of 6: GetPortal omits publishStatus and preview.
AWS: Smithy: GetPortal -> GetPortalResponse has both publishStatus (PublishStatus enum) and preview (structure Preview {previewStatus required, statusException, previewUrl}); HTTP 200 GET /portals/{portalId}. Recorded behavior for a created, unpublished portal: publishStatus = "DISABLED" and preview present as an object (its interior is shape-normalized in the fixture, so only its presence is asserted).
Emulator: 200 with $.publishStatus missing (expected 'DISABLED', got None) and $.preview missing (expected an object, got None).
Why: a reader of a portal cannot tell whether it is published, disabled or mid-transition, and cannot find the preview sub-resource (previewStatus/previewUrl) at all — so preview-then-publish workflows have no state to poll and treat the portal as having no preview capability.
Fix: the GetPortal handler's response assembly plus the shared portal serializer; preview must be projected from portal state, not dropped.
Traces: apiportal-portal-create-read-list-delete#task#2; apiportal-unpublished-portal-lifecycle#task#5.

Cause 3 of 6: ListPortals summaries omit publishStatus and preview.
AWS: Smithy: ListPortals -> ListPortalsResponse.items: PortalList of PortalSummary, which declares publishStatus (PublishStatus) and preview (Preview) alongside the required portalId/portalArn/endpointConfiguration/authorization/portalContent/includedProductArns/updatedAt. A list entry is expected to be the same projection of the portal that GetPortal returns.
Emulator: 200, and items[0] is returned with portalId, portalArn, endpointConfiguration, authorization, portalContent, includedProductArns and updatedAt but WITHOUT publishStatus ('DISABLED' expected) and WITHOUT preview; the fixture reports the whole items[0] object as diverging for exactly those members.
Why: a client that lists portals to pick the ones needing publication gets summaries with no publish state, so it must issue a GetPortal per portal — and GetPortal (cause 2) does not carry it either, so the information is unreachable by any call.
Fix: the ListPortals handler's summary projection — it should reuse the same portal serializer as GetPortal rather than building a reduced struct.
Traces: apiportal-portal-create-read-list-delete#task#3.

Cause 4 of 6: endpointConfiguration.portalDefaultDomainName advertises a host the emulator does not answer on.
AWS: Smithy: EndpointConfigurationResponse.portalDefaultDomainName is REQUIRED, target PortalDomainName, @length 3..256, @pattern ^(([a-z0-9-]+\.)+[a-z0-9-]+)$, documented as "The default domain name assigned to the portal" — i.e. the name on which the portal is actually served, resolvable and reachable by the caller.
Emulator: it returns a default domain in the private ".localhost" namespace rooted at a host that is not the address the request reached the emulator on (replay verdict host_not_own on $.endpointConfiguration.portalDefaultDomainName, and on $.items[0].endpointConfiguration.portalDefaultDomainName for the list form). The shape of the value is not the complaint — the fixture does not assert the literal string — the complaint is that the announced address is not one the emulator serves.
Why: a client takes portalDefaultDomainName and dials it (or uses it to build a Route 53 alias together with portalDomainHostedZoneId). Against the emulator that name does not resolve to the listener that answered, so every follow-on request to the portal's own domain fails even though the control-plane call succeeded.
Fix: the portal endpoint-configuration builder must derive the default domain from the host/authority the emulator is actually reached on (the inbound request's Host header / configured external endpoint), not from a hard-coded suffix.
Traces: apiportal-portal-create-read-list-delete#task#1, #task#2 and #task#3 (all three carry host_not_own on the same member).

Cause 5 of 6: UpdatePortal does not persist portalContent, so the read-back is stale.
AWS: Smithy: UpdatePortal (PATCH /portals/{portalId}, 200) accepts portalContent and returns the updated portal; a subsequent GetPortal must reflect the new portalContent.displayName and portalContent.description. Recorded behavior: after an UpdatePortal that renames the portal, GetPortal returns the NEW displayName and description.
Emulator: GetPortal after the update still returns the pre-update values — $.portalContent.displayName (expected the renamed value, got the original) and $.portalContent.description (expected the renamed description, got the original). The update was accepted but nothing was written to state.
Why: a silent lost update. The caller's PATCH returns success, so it believes the rename landed; every later read, list and publish uses the old content, and the divergence is invisible until a human looks at the portal.
Fix: the UpdatePortal handler's state mutation — merge the supplied portalContent (and the other optional members it accepts) into the stored portal record and bump updatedAt, instead of returning a response derived from the unmodified record.
Traces: apiportal-unpublished-portal-lifecycle#task#7.

Cause 6 of 6: the post-update GetPortal also omits publishStatus and preview.
AWS: as cause 2 — GetPortalResponse carries publishStatus (expected 'DISABLED' for this never-published portal) and preview.
Emulator: the same two members are missing on the read-back after UpdatePortal, confirming the omission is in the shared portal projection and not specific to the create path.
Why: same as cause 2; it is listed separately because it is a distinct replayed step and a fixer must re-run it to confirm the serializer fix covers the update path too.
Fix: same shared portal serializer; verify it is used by the Update/Get path as well.
Traces: apiportal-unpublished-portal-lifecycle#task#7.

Related open issues (none of which cover these causes): 20261219T133847Z-apiportal-product-page-not-found-refusals-name-the.md and 20261219T214748Z-apiportal-listtagsforresource-not-found-refusal-returns-a-product.md own the product-page / ListTagsForResource not-found refusals; 20261220T033618Z-apiportal-getproductsharingpolicy-read-back-diverges-re-serialized-policy.md covers product sharing policy read-back. All are product-scoped; nothing open addresses the portal resource's publish state, preview, default domain or update persistence.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (19 fixtures, 185 steps, 142 passed, 43 mismatched, score 76.8%).

Cause 1 — apiportal-portal-create-read-list-delete#task#1, CreatePortal, expected 201 / actual 201:
  $.publishStatus: missing (expected 'DISABLED', got None)
  $.endpointConfiguration.portalDefaultDomainName: host_not_own (expected '<shaped-not-asserted>', got a '.localhost' name the emulator is not reached on)
Also apiportal-unpublished-portal-lifecycle#task#4, CreatePortal, 201 -> 201:
  $.publishStatus: missing (expected 'DISABLED', got None)

Cause 2 — apiportal-portal-create-read-list-delete#task#2, GetPortal, expected 200 / actual 200:
  $.preview: missing (expected {}, got None)
  $.publishStatus: missing (expected 'DISABLED', got None)
  $.endpointConfiguration.portalDefaultDomainName: host_not_own
Also apiportal-unpublished-portal-lifecycle#task#5, GetPortal, 200 -> 200:
  $.preview: missing (expected {}, got None)
  $.publishStatus: missing (expected 'DISABLED', got None)

Cause 3 — apiportal-portal-create-read-list-delete#task#3, ListPortals, expected 200 / actual 200:
  $.items[0]: missing — expected summary carried 'publishStatus': 'DISABLED' and 'preview': {} in addition to the members returned; actual items[0] carried portalId, portalArn, endpointConfiguration, authorization, portalContent, includedProductArns, updatedAt and neither publishStatus nor preview
  $.items[0].endpointConfiguration.portalDefaultDomainName: host_not_own

Cause 4 — host_not_own on $.endpointConfiguration.portalDefaultDomainName in task#1 and task#2 and on $.items[0].endpointConfiguration.portalDefaultDomainName in task#3 of apiportal-portal-create-read-list-delete. Expected value is shape-normalized ('<shaped-not-asserted>'); the verdict is that the advertised domain is not an address the emulator answers on.

Causes 5 and 6 — apiportal-unpublished-portal-lifecycle#task#7, GetPortal after UpdatePortal, expected 200 / actual 200:
  $.portalContent.description: value_mismatch (expected the renamed description, got the pre-update description)
  $.portalContent.displayName: value_mismatch (expected the renamed display name, got the pre-update display name)
  $.preview: missing (expected {}, got None)
  $.publishStatus: missing (expected 'DISABLED', got None)

Model evidence (Smithy, com-amazonaws-apiportal-apiportalcontrolservice):
  CreatePortalResponse / GetPortalResponse / UpdatePortalResponse / PortalSummary all declare publishStatus: PublishStatus (enum PUBLISHED | PUBLISH_IN_PROGRESS | PUBLISH_FAILED | DISABLE_IN_PROGRESS | DISABLE_FAILED | DISABLED).
  GetPortalResponse / UpdatePortalResponse / PortalSummary declare preview: Preview {previewStatus (required), statusException, previewUrl}.
  EndpointConfigurationResponse.portalDefaultDomainName: required, @length 3..256, @pattern ^(([a-z0-9-]+\.)+[a-z0-9-]+)$, "The default domain name assigned to the portal."
  UpdatePortal: PATCH /portals/{portalId}, 200, input member portalContent: PortalContent.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the apiportal wire fixtures (replay_wire_corpus on trace set simparity-wire-aws-v1).
2. Cause 1: POST /portals with portalContent, endpointConfiguration and authorization (fixture apiportal-portal-create-read-list-delete, task#1; also apiportal-unpublished-portal-lifecycle, task#4). Observe 201 whose body has no publishStatus member.
3. Cause 4: in that same 201 body, read endpointConfiguration.portalDefaultDomainName and try to reach the portal on it. It is a '.localhost'-suffixed name rooted on a host other than the one the request was served from.
4. Cause 2: GET /portals/{portalId} for the portal just created (task#2; apiportal-unpublished-portal-lifecycle task#5). Observe 200 with neither publishStatus nor preview.
5. Cause 3: GET /portals (task#3). Observe 200 whose items[0] summary likewise lacks publishStatus and preview, and whose endpointConfiguration.portalDefaultDomainName is the same non-own host.
6. Causes 5 and 6: PATCH /portals/{portalId} with a new portalContent.displayName and portalContent.description, then GET /portals/{portalId} (apiportal-unpublished-portal-lifecycle, task#7). Observe 200 still carrying the pre-update displayName and description, and still missing publishStatus and preview.
