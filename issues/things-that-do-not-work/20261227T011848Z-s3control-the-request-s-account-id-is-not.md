Issue-Source: trace-sweep-divergence
Issue-Trace: s3c-access-point-name-validation-splits-into-two-identities
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3c-access-point-name-validation-splits-into-two-identities s3c-account-id-host-prefix-is-authorized-before-the-request
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|CreateAccessPoint|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Key: s3control|GetAccessPoint|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|GetAccessPoint|4xx->2xx|status
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.AccountId
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|GetAccessPoint|4xx->4xx|status
Issue-Key: s3control|ListAccessPoints|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|ListAccessPoints|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 6179efad4120d2c2fa94415f561beb3434ec989e

# s3control: the request's account id is not authorized before dispatch and the ErrorResponse URI echo drops the request path (4 causes)

> _Note: this issue was identified against the code base at commit `6179efad4120d2c2fa94415f561beb3434ec989e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
Four net-new divergence clusters found by replaying the wire corpus simparity-wire-aws-v1 against the emulator (546 steps, 535 passed, 11 mismatched). All four are s3control-attributed; none carries a stub_path and none is marked owned_by an open issue. They share one surface - the s3control error path on account-scoped access-point operations - but split into two root causes: the account id carried by every request is not authorized before the operation is dispatched (causes 2-4), and the XML ErrorResponse's URI echo is built from a route-relative remainder instead of the request path (cause 1). There are FOUR causes to close; all four must be closed before submitting.

--- Cause 1 of 4: ErrorResponse.Error.URI echoes a route-relative path instead of the request URI ---
AWS: CreateAccessPoint is PUT /v20180820/accesspoint/{Name} with Name bound to an @httpLabel (Smithy: CreateAccessPoint http {method: PUT, uri: /v20180820/accesspoint/{Name}}; CreateAccessPointRequest.Name @required @httpLabel @length min 3 max 255; AccountId @required @hostLabel @httpHeader x-amz-account-id @pattern ^\d{12}$). When the supplied name is not a valid access point identity the request is refused with HTTP 400 and an S3-style XML body <ErrorResponse><Error><Code/><Message/><URI/></Error><RequestId/><HostId/></ErrorResponse>. For this error class the <URI> element echoes the FULL request URI path exactly as received: its fixed shape is a leading '/', the '/v20180820' API-version segment and the '/accesspoint/<name>' route, with <name> being the variable part taken verbatim from the request target. The status and the error Code the emulator returns already match the recording; only this element diverges.
Emulator: emits the URI with the leading slash and the '/v20180820' version segment stripped - a bare 'accesspoint/<name>' - i.e. the route-relative remainder left after path matching rather than the path the client sent.
Why: a client or operator reading the URI echo is handed a path it never sent and cannot re-issue; tooling that correlates an error to the request it made by matching the echoed URI against its own request target never matches, and an SDK that resolves the echo relative to the endpoint reconstructs the wrong resource.
Fix: the s3control error serializer - the component that populates ErrorResponse/Error/URI must copy the request's full URI path, not the post-routing remainder.
Traces: s3c-access-point-name-validation-splits-into-two-identities#task#4 (CreateAccessPoint, 400 -> 400, $.ErrorResponse.Error.URI value_mismatch).

--- Cause 2 of 4: a GetAccessPoint addressed to an account the caller is not authorized for is served 200 instead of refused 403 AccessDenied ---
AWS: every account-scoped s3control operation carries the account id twice - as the modeled '{AccountId}.' host prefix and as the x-amz-account-id header (Smithy: GetAccessPointRequest.AccountId @required @hostLabel @httpHeader x-amz-account-id @pattern ^\d{12}$, endpoint hostPrefix '{AccountId}.'; GetAccessPoint http GET /v20180820/accesspoint/{Name}). That account id is AUTHORIZED BEFORE the operation is dispatched: a request addressed to an account the caller is not authorized for is refused with HTTP 403, Code 'AccessDenied' and the message 'Access Denied' - fixed text with nothing interpolated - and the Error element additionally carries an <AccountId> element whose value is the account id taken from the request (the recording shows the 12-digit account the request was addressed to). The ErrorResponse's sibling RequestId and HostId are per-run values and are not requirements. Because authorization precedes dispatch, no operation input beyond the account id is examined and the access point's own state is never consulted.
Emulator: performs no such check. It dispatches the operation and answers HTTP 200 with a GetAccessPointResult, so an unauthorized account id reads an access point successfully; the whole $.ErrorResponse body expected by the recording is absent.
Why: a client that relies on the 403 refusal - cross-account guardrails, permission probes, negative tests of account isolation - sees success instead, and the emulator confirms the existence and attributes of an access point to a caller AWS would refuse outright. Account isolation is not observable at all on this emulator.
Fix: pre-dispatch authorization of the host-prefix / x-amz-account-id account id in the s3control request pipeline, ahead of every operation handler rather than inside individual handlers, together with the error serializer emitting the AccountId element inside Error for this class.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#4 (GetAccessPoint, expected 403, got 200).

--- Cause 3 of 4: the same unauthorized GetAccessPoint, for a name that does not exist, is answered 404 NoSuchAccessPoint instead of 403 AccessDenied ---
AWS: because the account id is authorized before dispatch (see cause 2), the refusal does not depend on whether the named access point exists: an unauthorized account id yields the IDENTICAL HTTP 403 / Code 'AccessDenied' / Message 'Access Denied' with the request's account id in <AccountId>, whether the name resolves or not. A resource-level not-found answer is reachable only once the account id is authorized.
Emulator: dispatches the operation and answers the resource-level HTTP 404 with Code 'NoSuchAccessPoint' and Message 'The specified accesspoint does not exist', and emits no AccountId element. The code, the message and the status are all the wrong error class for this request, and the AccountId element is missing.
Why: the emulator turns an authorization failure into an existence answer, so a caller can distinguish 'this access point exists in that account' from 'it does not' purely by the error class - exactly the cross-account enumeration AWS's authorize-before-dispatch ordering prevents. A client branching on AccessDenied versus NoSuchAccessPoint takes the wrong branch.
Fix: same component as cause 2 - the account-id authorization must run before the access-point lookup, so the lookup's NoSuchAccessPoint answer is never reached for an unauthorized account id.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#5 (GetAccessPoint, expected 403 AccessDenied, got 404 NoSuchAccessPoint).

--- Cause 4 of 4: a collection read (ListAccessPoints) addressed to an unauthorized account id is served 200 with a listing instead of refused 403 AccessDenied ---
AWS: ListAccessPoints is account-scoped exactly like the single-resource reads (Smithy: ListAccessPointsRequest.AccountId @required @hostLabel @httpHeader x-amz-account-id @pattern ^\d{12}$, endpoint hostPrefix '{AccountId}.'; http GET /v20180820/accesspoint, paginated). An unauthorized account id is refused with HTTP 403, Code 'AccessDenied', Message 'Access Denied' and the request's account id in the Error's <AccountId> element - the listing is never produced, and the refusal is indistinguishable from the single-resource one.
Emulator: answers HTTP 200 with a ListAccessPointsResult, so the account's access-point inventory is disclosed to a caller AWS would refuse; the expected $.ErrorResponse body is absent entirely.
Why: an inventory read is the broadest disclosure of the three - a client enumerating another account's access points succeeds, and any code path that expects the 403 (and backs off or re-assumes a role) is never taken.
Fix: same component as causes 2 and 3 - the pre-dispatch account-id authorization must cover collection operations, not only resource-addressed ones.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#8 (ListAccessPoints, expected 403, got 200).

Related open issues: a long family of open s3control issues (for example 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md and 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md) reports the '{AccountId}.' host prefix as UNSERVED. That is a different defect and is now partly past: in this replay the prefixed host is reached and answered (200/404 from real handlers). What is missing is the AUTHORIZATION of the account id that prefix carries. None of those issues carries any of the four replay keys above.

## Evidence
Wire corpus replay (trace_set_id simparity-wire-aws-v1): 66 fixtures replayed, 546 steps, 535 passed, 11 mismatched, 4 divergence clusters, score 98.0%. emulator_up=true (/__admin/health answered 200 and the :38677 data listener accepts), bootstrap_signal=false.

Cause 1 - fixture s3c-access-point-name-validation-splits-into-two-identities, step task#4, operation CreateAccessPoint, verdict mismatch, divergence_key service=s3control|CreateAccessPoint|status=400->400|keys=$.ErrorResponse.Error.URI:
  status: expected 400, got 400 (matches)
  $.ErrorResponse.Error.URI: value_mismatch - expected '/v20180820/accesspoint/<name>' (the full request path, leading slash + version segment + route; <name> is the access point name from the request target), got 'accesspoint/<name>' (leading slash and '/v20180820' stripped).

Cause 2 - fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#4, operation GetAccessPoint, verdict mismatch, divergence_key service=s3control|GetAccessPoint|status=403->200|keys=$.ErrorResponse,status:
  status: expected 403, got 200
  $.ErrorResponse: missing - expected an Error with Code 'AccessDenied', Message 'Access Denied' and AccountId set to the 12-digit account id the request was addressed to (plus per-run RequestId/HostId, which are not requirements); got None - the emulator returned a successful GetAccessPointResult instead.

Cause 3 - fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#5, operation GetAccessPoint, verdict mismatch, divergence_key service=s3control|GetAccessPoint|status=403->404|keys=$.ErrorResponse.Error.AccountId,$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message,status:
  status: expected 403, got 404
  $.ErrorResponse.Error.Code: value_mismatch - expected 'AccessDenied', got 'NoSuchAccessPoint'
  $.ErrorResponse.Error.Message: value_mismatch - expected 'Access Denied', got 'The specified accesspoint does not exist'
  $.ErrorResponse.Error.AccountId: missing - expected the request's account id, got None.

Cause 4 - fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#8, operation ListAccessPoints, verdict mismatch, divergence_key service=s3control|ListAccessPoints|status=403->200|keys=$.ErrorResponse,status:
  status: expected 403, got 200
  $.ErrorResponse: missing - expected Error Code 'AccessDenied' / Message 'Access Denied' / AccountId = the request's account id; got None - a ListAccessPointsResult was returned.

Model evidence (Smithy, com.amazonaws.s3control#AWSS3ControlServiceV20180820): CreateAccessPoint PUT /v20180820/accesspoint/{Name}, GetAccessPoint GET /v20180820/accesspoint/{Name}, ListAccessPoints GET /v20180820/accesspoint; all three take AccountId @required, hostLabel=true, httpHeader x-amz-account-id, @pattern ^\d{12}$, and all three declare endpoint hostPrefix '{AccountId}.'.

## Steps to Reproduce
1. Replay the wire corpus against the emulator: git_clone(), then replay_wire_corpus(). Four s3control divergence clusters are reported.
2. Cause 1: replay fixture 's3c-access-point-name-validation-splits-into-two-identities' and stop at step task#4 - a CreateAccessPoint (PUT /v20180820/accesspoint/<name> on the {AccountId}.-prefixed host) whose Name is not a valid access point identity. The emulator refuses 400 with the right Code but serializes <URI>accesspoint/<name></URI>; AWS serializes <URI>/v20180820/accesspoint/<name></URI>, the full request path.
3. Cause 2: replay fixture 's3c-account-id-host-prefix-is-authorized-before-the-request' to step task#4 - GetAccessPoint for an EXISTING access point, addressed (host prefix + x-amz-account-id) to an account the signing identity is not authorized for. The emulator answers 200 with the access point; AWS answers 403 with Code AccessDenied, Message 'Access Denied' and the request's account id in Error/AccountId.
4. Cause 3: continue to step task#5 - the same unauthorized account id, this time for an access point NAME THAT DOES NOT EXIST. The emulator answers 404 NoSuchAccessPoint / 'The specified accesspoint does not exist' with no AccountId element; AWS answers the identical 403 AccessDenied / 'Access Denied' as step task#4, because the account id is authorized before the access point is looked up.
5. Cause 4: continue to step task#8 - ListAccessPoints (GET /v20180820/accesspoint) under the same unauthorized account id. The emulator answers 200 with the account's access-point listing; AWS answers 403 AccessDenied / 'Access Denied' with Error/AccountId set and no listing.
6. After fixing, re-replay both fixtures: s3c-access-point-name-validation-splits-into-two-identities#task#4 and s3c-account-id-host-prefix-is-authorized-before-the-request#task#4, #task#5 and #task#8 must all pass.
