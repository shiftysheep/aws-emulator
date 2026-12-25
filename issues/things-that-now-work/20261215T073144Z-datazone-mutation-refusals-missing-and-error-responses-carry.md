Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-subscription-approved-then-revoked
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-subscription-approved-then-revoked datazone-domain-unit-owner-add-list-remove datazone-domain-tags-added-overwritten-and-removed
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|DeleteProject|4xx->2xx|$headers.content-length
Issue-Key: datazone|RemoveEntityOwner|4xx->2xx|$headers.content-length
Issue-Key: datazone|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261209T121748Z-datazone-entity-owners-and-iam-user-profiles-are.md
Issue-Related: 20261212T223444Z-datazone-delete-and-update-guards-are-not-enforced.md
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 698525e16f016f0ceb01b62f713bfbc3886b4f1d

# datazone mutation refusals missing and error responses carry the wrong x-amzn-errortype

> _Note: this issue was identified against the code base at commit `698525e16f016f0ceb01b62f713bfbc3886b4f1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteProject

## Description
The emulator's datazone error path diverges from AWS in two ways: two mutations AWS refuses with a 400 ValidationException are instead performed and answered with their success status and an empty body, and the two TagResource error responses that DO carry the right status serve an x-amzn-errortype header whose value shape does not match the recorded one. 4 causes.

Cause 1 of 4: DeleteProject performs the deletion of a project that still owns subscriptions instead of refusing it.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models DeleteProject as DELETE /v2/domains/{domainIdentifier}/projects/{identifier} with HTTP 204 and an empty DeleteProjectOutput, and binds ValidationException (client, httpError 400) among its errors; the input's skipDeletionCheck query member exists precisely because the service runs a deletion check by default. The recording shows that with the check in force and a subscription still attached to the project, AWS refuses with HTTP 400 and body {"message": "Project could not be deleted. Subscriptions found"} plus the x-amzn-errortype header. That message is entirely fixed text for this error class - it interpolates nothing from the request.
  Emulator: answers 204 with an empty body and no x-amzn-errortype/content-length, i.e. it deletes the project and silently drops the deletion check.
  Why: a client relying on the deletion check to protect a project with live subscription grants loses the project and the grants with no signal; and because the refusal never happens, error-handling code that distinguishes 'must revoke subscriptions first' from 'deleted' never runs. The absence of the guard also corrupts later state in the same session (the teardown delete of the same project then answers 404 where AWS answers 204).
  Fix: the DeleteProject handler's pre-delete validation - it must run the subscription deletion check unless skipDeletionCheck is set and raise ValidationException (400) with that message before mutating state.
  Traces: datazone-subscription-approved-then-revoked#task#20 (representative).

Cause 2 of 4: RemoveEntityOwner accepts the removal of an owner that is not on the entity's owner list.
  AWS: Smithy models RemoveEntityOwner as POST /v2/domains/{domainIdentifier}/entities/{entityType}/{entityIdentifier}/removeOwner with HTTP 204 and an empty RemoveEntityOwnerOutput, binding ValidationException (client, httpError 400). The recording shows that removing an owner that is not currently an owner of the entity is refused with HTTP 400, body {"message": "The owner is not present in the list of owners associated with the domain unit."} and the x-amzn-errortype and content-length headers. The fixed text of that message is the whole sentence; the only variable part is the entity noun, which comes from the request's entityType path label (DOMAIN_UNIT -> 'domain unit').
  Emulator: answers 204 with an empty body and neither the x-amzn-errortype nor the content-length header, i.e. the removal is treated as a no-op success.
  Why: a client that removes owners idempotently cannot tell a real removal from a removal that matched nothing, so an ownership-handover workflow that must fail loudly when the owner list has drifted proceeds as if it had succeeded and leaves the entity owned by the wrong principal.
  Fix: the RemoveEntityOwner handler's validation - it must look the owner up in the entity's owner list and raise ValidationException (400) with that message when it is absent, before touching state.
  Traces: datazone-domain-unit-owner-add-list-remove#task#13.

Cause 3 of 4: the TagResource 400 response's x-amzn-errortype header has the wrong value shape.
  AWS: Smithy models TagResource as POST /tags/{resourceArn} binding ValidationException (client, httpError 400); recorded behavior only for the header's serialized form - the recording carries an x-amzn-errortype whose value shape differs from the bare exception name, and the replay asserts that shape rather than the literal text. The status (400) and the error class (ValidationException) are correct in the emulator.
  Emulator: answers 400 but writes the header as the bare token 'ValidationException', which the replay reports as a shape_mismatch against the recorded header value. Hypothesis: AWS serializes this header with the Coral namespace suffix appended to the exception name (the 'Name:uri' form), which the bare token does not match.
  Why: an SDK or proxy that parses x-amzn-errortype by the recorded form (splitting the name from its suffix) still resolves the error, but a client that matches the header value verbatim against what AWS sends - or logs/routes on it - sees a value it never sees from AWS.
  Fix: the shared datazone error serializer that writes the x-amzn-errortype response header.
  Traces: datazone-domain-tags-added-overwritten-and-removed#task#11.

Cause 4 of 4: the TagResource 404 response's x-amzn-errortype header has the same wrong shape.
  AWS: same TagResource binding, ResourceNotFoundException (client, httpError 404); recorded behavior only for the header form, as in Cause 3. Status 404 and the error class are correct in the emulator.
  Emulator: answers 404 with the bare token 'ResourceNotFoundException' in x-amzn-errortype, reported as shape_mismatch against the recorded value. That this reproduces on a second status with a second error class confirms it is the one shared header serializer, not a per-error mistake.
  Why: same as Cause 3 - the header a client reads to classify the failure is not in the form AWS emits.
  Fix: the same shared error-serializer header path (one fix closes Causes 3 and 4, but both clusters must be replayed).
  Traces: datazone-domain-tags-added-overwritten-and-removed#task#12.

Related open issues, neither of which covers any of these four (the replay reports all four clusters with an empty owned_by): 'datazone delete and update guards are not enforced and a cancelled subscription never leaves ListSubscriptions' (20261212T223444Z-datazone-delete-and-update-guards-are-not-enforced.md) owns the UpdateAssetFilter immutability guard and the cancelled-subscription listing, not the DeleteProject subscription check; 'datazone entity owners and IAM user profiles are stored unresolved and owner guards are missing' (20261209T121748Z-datazone-entity-owners-and-iam-user-profiles-are.md) owns the AddEntityOwner duplicate-owner guard and the user-profile projection, not RemoveEntityOwner.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 541 passed, 168 mismatched, score 69.1%, 46 divergence clusters. All four clusters below have an empty owned_by and an empty stub_path.

Cause 1 - DeleteProject, expected 400, actual 204 (cluster of 1 step):
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Project could not be deleted. Subscriptions found'}, got {})
  $headers.content-length: missing
  $headers.x-amzn-errortype: missing
  Member: datazone-subscription-approved-then-revoked#task#20.

Cause 2 - RemoveEntityOwner, expected 400, actual 204 (cluster of 1 step):
  status: expected 400, got 204
  $: empty_body (expected {'message': 'The owner is not present in the list of owners associated with the domain unit.'}, got {})
  $headers.content-length: missing
  $headers.x-amzn-errortype: missing
  Member: datazone-domain-unit-owner-add-list-remove#task#13.

Cause 3 - TagResource, expected 400, actual 400 (cluster of 1 step):
  $headers.x-amzn-errortype: shape_mismatch (recorded value shape not matched; emulator sent the bare token 'ValidationException')
  Member: datazone-domain-tags-added-overwritten-and-removed#task#11.

Cause 4 - TagResource, expected 404, actual 404 (cluster of 1 step):
  $headers.x-amzn-errortype: shape_mismatch (recorded value shape not matched; emulator sent the bare token 'ResourceNotFoundException')
  Member: datazone-domain-tags-added-overwritten-and-removed#task#12.

Smithy cited (services/service-com-amazonaws-datazone-datazone): DeleteProject -> DELETE /v2/domains/{domainIdentifier}/projects/{identifier}, http code 204, empty DeleteProjectOutput, errors include ValidationException (400), input member skipDeletionCheck (httpQuery); RemoveEntityOwner -> POST /v2/domains/{domainIdentifier}/entities/{entityType}/{entityIdentifier}/removeOwner, http code 204, empty RemoveEntityOwnerOutput, errors include ValidationException (400); TagResource -> POST /tags/{resourceArn}, errors include ValidationException (400) and ResourceNotFoundException (404).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-subscription-approved-then-revoked, step task#20 (DeleteProject). The fixture creates a domain, producer and consumer projects, publishes a listing, requests and approves a subscription, then deletes the consumer project WITHOUT skipDeletionCheck. The emulator answers 204 and deletes it; AWS answers 400 with {"message": "Project could not be deleted. Subscriptions found"}.
4. Cause 2: fixture datazone-domain-unit-owner-add-list-remove, step task#13 (RemoveEntityOwner). After adding and then removing an owner, remove an owner that is not on the domain unit's owner list: the emulator answers 204 with an empty body; AWS answers 400 with {"message": "The owner is not present in the list of owners associated with the domain unit."}.
5. Cause 3: fixture datazone-domain-tags-added-overwritten-and-removed, step task#11 (TagResource with an invalid tag input). Status 400 is right; inspect the x-amzn-errortype response header - the emulator sends the bare 'ValidationException', not the recorded form.
6. Cause 4: same fixture, step task#12 (TagResource against a resource ARN that does not exist). Status 404 is right; the x-amzn-errortype header is the bare 'ResourceNotFoundException', not the recorded form.
