Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-data.mqtt-connect-with-revoked-certificate-rejected iot-data.offline-persistent-session-subscriptions-stay-listed-until-session-cleaned iot-data.list-subscriptions-rejects-unissued-next-token iot-data.publish-with-altered-session-token-rejected
Issue-Shape-Id: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Key: iot-data.mqtt-connect-with-revoked-certificate-rejected|run#25|AssertionError|assert outcome == (None, _CONNECTION_LOST), (
Issue-Key: iot-data.offline-persistent-session-subscriptions-stay-listed-until-session-cleaned|_until#43|AssertionError|raise AssertionError(f"{what} never held within {budget_s:.0f}s; last read {value!r}")
Issue-Key: iot-data.list-subscriptions-rejects-unissued-next-token|run#52|AssertionError|assert ISSUED_TOKEN_SHAPE.fullmatch(token), (
Issue-Key: iot-data.publish-with-altered-session-token-rejected|run#19|AssertionError|assert (code, message, status) == ("ForbiddenException", "Forbidden", 403), (
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# iot-data: 4 net-new causes — a REVOKED certificate still opens an MQTT session, a clean session's record survives its disconnect, ListSubscriptions issues a bare index as nextToken, and an altered session token is refused InvalidClientTokenId instead of ForbiddenException/Forbidden

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: causes 2, 3 and 4 are implemented and replay their recorded units green. CAUSE 1 IS NOT IMPLEMENTED and the broker's admission decision was left exactly as it was: the handshake cannot resolve the certificate a device presents, because the core terminates every TLS handshake with a server configuration built with no client authentication and never exposes a presented chain (`vendor/server/src/tls_certificate_authority.rs`, `vendor/server/src/listeners.rs`), which is the read-only vendor tree. That cause stays tracked by the two open records for the same blocker: `20261122T200530Z-iot-the-iot-data-ats-mqtt-broker-never.md` (certificate status and IoT policy evaluation at the broker) and `20261114T082236Z-iot-credential-provider-mtls-exchange-is-vendor-blocked.md` (the required core change, stated for a maintainer)._

## Operation
ListSubscriptions / Publish / MQTT CONNECT on iot:Data-ATS

## Description
Four independent defects in the emulator's IoT data plane, all grounded in failing checks the suite report lists under `### iot-data`. None is marked ALREADY FILED or OWNED. Related open issues exist but do not cover these: 20261122T200530Z-iot-the-iot-data-ats-mqtt-broker-never.md (filed under service `iot`) covers the INACTIVE certificate status and the policy-evaluation gaps at the broker, not the REVOKED terminal state exercised here; 20261120T101744Z-iot-data-getconnection-with-includesocketinformation-true-omits-sourceport.md covers only GetConnection's sourcePort.

Cause 1 of 4 — a certificate moved to REVOKED still authenticates at the iot:Data-ATS MQTT broker.
AWS: recorded behavior only for the handshake; the control-plane transition is modeled (Smithy, com.amazonaws.iot: UpdateCertificate(certificateId, newStatus: CertificateStatus), error CertificateStateException). REVOKED is a terminal state: after UpdateCertificate sets it, that certificate can no longer authenticate — the broker closes the TCP/TLS socket and sends NO CONNACK at all (paho observes a connection-lost drop, reason 7, with connack=None), the refused attempt opens no session (GetConnection keeps connected=false and does not move disconnectedSince), and UpdateCertificate back to ACTIVE is refused with CertificateStateException and the fixed sentence "Not allowed to update from REVOKED status using UpdateCertificate call". A different ACTIVE certificate carrying the same policy still connects as the same client id. The certificate id, client id and timestamps are per-run values; the requirement is the refusal rule and that fixed sentence.
Emulator: after UpdateCertificate(newStatus="REVOKED") — which DescribeCertificate correctly reports back as REVOKED — reconnecting with the revoked key material was answered with a normal successful CONNACK: `AssertionError: connecting with the revoked certificate gave (connack, drop)=(0, None), expected the broker to close the socket with no CONNACK: (None, 7)`. The broker's authenticator does not consult the certificate's registry status, so revocation changes only the control-plane read.
Why: revocation is the emergency control for a compromised device. A client validating its revocation runbook against the emulator sees a revoked credential keep publishing and subscribing exactly as before, so an incident-response regression is invisible, and the emulator vacuously passes every negative test of credential revocation.
Fix: the iot:Data-ATS broker's mTLS authentication step must resolve the presented certificate in the iot service state and refuse the handshake unless its status is ACTIVE (REVOKED, like INACTIVE, must be refused), closing the transport with no CONNACK and registering no connection; propagation to new CONNECTs must be prompt.
Traces: iot-data.mqtt-connect-with-revoked-certificate-rejected.

Cause 2 of 4 — a clean session's client record survives its disconnect: ListSubscriptions answers 200 with an empty list instead of 404 ResourceNotFoundException.
AWS: Smithy (com.amazonaws.iotdataplane): ListSubscriptions GET /connections/{clientId}/subscriptions, errors ResourceNotFoundException (404, "The specified resource does not exist"), InvalidRequestException (400), ForbiddenException (403). Recorded behavior for the lifecycle rule: a session opened with the MQTT cleanSession flag set is destroyed when its client disconnects, so the client id is no longer known to the data plane and ListSubscriptions for it is refused 404 ResourceNotFoundException with the fixed message "The client ID is not found. Verify that the client is connected and try again" (the message is entirely fixed text; the clientId is not interpolated into it). A persistent session (cleanSession not set) keeps its topic filters and QoS listed after the same disconnect, until DeleteConnection(cleanSession=true) clears it.
Emulator: the persistent half behaves; the clean half does not. After the clean-session client disconnected, ListSubscriptions for its client id kept answering HTTP 200 with an empty subscriptions list for the whole 45 s window: `AssertionError: the clean session's subscriptions ending with its disconnect never held within 45s; last read {}`. The subscriptions are dropped but the connection record is retained, so the client id stays resolvable forever.
Why: a client cannot tell "this device's session was cleaned up" from "this device is connected and subscribed to nothing" — the two are the same response. Fleet-reconciliation and session-cleanup logic that keys on the 404 never fires against the emulator, and stale client records accumulate without bound.
Fix: the iot-data connection state must honour the CONNECT cleanSession flag — on DISCONNECT of a clean session, remove the connection record itself, not just its subscriptions, so ListSubscriptions/GetConnection-style lookups for that client id take the service's ResourceNotFoundException path with AWS's fixed client-ID-not-found sentence.
Traces: iot-data.offline-persistent-session-subscriptions-stay-listed-until-session-cleaned.

Cause 3 of 4 — ListSubscriptions issues a bare page index ("1") as nextToken instead of an opaque, unforgeable continuation value.
AWS: Smithy: ListSubscriptions is @paginated (inputToken/outputToken nextToken, items subscriptions, pageSize maxResults, maxResults @range 1..200); nextToken targets com.amazonaws.iotdataplane#NextToken (string), and the model places no further constraint on its content. Recorded behavior: the continuation value AWS issues is opaque padded-base64 text of substantial length, and a value AWS never issued — a forged one, or an issued one with a single character changed — is refused 400 InvalidRequestException with the fixed message "This nextToken isn't valid". The requirement is that the token is opaque and server-verified, not any one recorded string.
Emulator: with two subscriptions held and maxResults=1, the emulator returned the first page with `nextToken` = `'1'`: `AssertionError: the issued nextToken is not padded base64 of at least 16 characters: '1'`. The token is a plain positional index into the result set.
Why: an index token is both self-describing and trivially forgeable — a client (or a test) can synthesize "2", "3", … and page into results it was never handed a cursor for, and the emulator has no way to distinguish an issued token from an invented one, so AWS's 400 InvalidRequestException "This nextToken isn't valid" for an unissued or tampered token cannot be served at all. Clients that persist or log the token also see service-internal positions leak into their data.
Fix: ListSubscriptions' handler/serializer must mint an opaque continuation value (base64-encoded, server-side-verifiable cursor) and its input validation must refuse any nextToken the service did not issue — or whose contents were altered — with 400 InvalidRequestException and AWS's fixed sentence "This nextToken isn't valid". Note the later forged-token and altered-token assertions in this check were never reached, so only the token's shape is directly observed here; the refusal behavior follows from the same cursor change.
Traces: iot-data.list-subscriptions-rejects-unissued-next-token.

Cause 4 of 4 — a Publish signed with a tampered STS session token is refused with the wrong error class and message.
AWS: Smithy: Publish POST /topics/{topic}; the iot-data error set includes ForbiddenException (403, "The caller isn't authorized to make the request"). Recorded behavior: when a request to the IoT data plane carries credentials whose session token has been altered, AWS IoT refuses it with HTTP 403, error code `ForbiddenException` and message `Forbidden` — the message is entirely fixed text, with nothing taken from the request. The refused publish stores nothing (GetRetainedMessage still returns the previously retained payload), and the identical publish re-signed with the issued token is accepted.
Emulator: the refusal is 403, but with the STS-style code and message instead of the IoT data-plane one: `AssertionError: a publish with an altered session token was refused with ('InvalidClientTokenId', 'The security token included in the request is invalid', 403), expected ('ForbiddenException', 'Forbidden', 403)`. Here `InvalidClientTokenId` and `The security token included in the request is invalid` are the emulator's fixed text; AWS's fixed text for this class on iot-data is the code `ForbiddenException` and the message `Forbidden`. The status (403) matches.
Why: clients branch on the error code, not the status. Code that retries or re-assumes a role on `ForbiddenException` from the IoT data plane never fires, and the surfaced message is a credentials-service sentence a real iot-data caller never sees, so auth-failure handling validated against the emulator is wrong in production.
Fix: the iot-data front door's signature/credential-verification failure path must render this service's own error envelope — code `ForbiddenException`, message `Forbidden`, HTTP 403 — rather than propagating the shared sigv4/STS `InvalidClientTokenId` refusal.
Traces: iot-data.publish-with-altered-session-token-rejected.

## Evidence
Suite: 123/134 passed (91.8%). Of the 11 failures, 7 are marked OWNED by existing issues and skipped; the 4 below are the surviving, net-new ones, all under the report heading `### iot-data`, none marked ALREADY FILED or OWNED.

1) [mismatch] iot-data.mqtt-connect-with-revoked-certificate-rejected (check line 181)
   Setup (all succeeded): CreatePolicy allowing iot:Connect on client/<clientId>, CreateKeysAndCertificate(setAsActive=true), AttachPolicy; an initial mTLS MQTT session opened with CONNACK 0; GetConnection reported connected=true then connected=false with disconnectedSince > 0; UpdateCertificate(newStatus="REVOKED") and DescribeCertificate confirmed status == "REVOKED".
   Expected: reconnect with the revoked material gives (connack, drop) == (None, 7) — socket closed, no CONNACK.
   Actual: `AssertionError: connecting with the revoked certificate gave (connack, drop)=(0, None), expected the broker to close the socket with no CONNACK: (None, 7)` — CONNACK rc=0, session admitted.

2) [mismatch] iot-data.offline-persistent-session-subscriptions-stay-listed-until-session-cleaned (check lines 223 / 73)
   Setup (all succeeded): one persistent (clean_session=False) and one clean (clean_session=True) mTLS MQTT session for two client ids, each SUBSCRIBEd to {<root>/orders: 1, <root>/+/state: 0} with matching SUBACKs; ListSubscriptions listed exactly those filters for both while connected; after both disconnected, GetConnection reported the persistent client offline and its filters stayed listed (correct).
   Expected: ListSubscriptions for the CLEAN client id refused ('ResourceNotFoundException', 'The client ID is not found. Verify that the client is connected and try again').
   Actual: `AssertionError: the clean session's subscriptions ending with its disconnect never held within 45s; last read {}` — HTTP 200 with an empty subscriptions list, repeatedly, for 45 s.

3) [mismatch] iot-data.list-subscriptions-rejects-unissued-next-token (check line 189)
   Setup (all succeeded): a live mTLS MQTT session holding two topic filters, confirmed by an unpaged ListSubscriptions; then list_subscriptions(clientId=<id>, maxResults=1) returned exactly 1 subscription plus a nextToken.
   Expected: the issued nextToken is opaque padded base64 (regex `(?:[A-Za-z0-9+/]{4}){3,}(?:[A-Za-z0-9+/]{4}|[A-Za-z0-9+/]{3}=|[A-Za-z0-9+/]{2}==)`, i.e. >= 16 chars), and an unissued or single-character-altered token is refused ('InvalidRequestException', "This nextToken isn't valid").
   Actual: `AssertionError: the issued nextToken is not padded base64 of at least 16 characters: '1'`. The check stopped there, so the forged/altered-token refusals were not exercised.

4) [mismatch] iot-data.publish-with-altered-session-token-rejected (check line 163)
   Setup (all succeeded): an IAM role trusted by the account root with an inline policy allowing iot:Publish + iot:RetainPublish on topic/<topic>; AssumeRole; a retained publish with the issued credentials accepted and GetRetainedMessage returning b'first-accepted'. The forged client reuses the same access key id and secret, with ONE character in the middle of the session token replaced.
   Expected: ('ForbiddenException', 'Forbidden', 403).
   Actual: `AssertionError: a publish with an altered session token was refused with ('InvalidClientTokenId', 'The security token included in the request is invalid', 403), expected ('ForbiddenException', 'Forbidden', 403)`.

Note on per-run values: client ids, certificate ids, topic names, account id, region and timestamps in the messages above are generated per run and fill the templates; the requirements are the refusal rules, the error codes, the fixed message text and the token opacity, not those literals.

## Steps to Reproduce
Prerequisite for 1-3: paho-mqtt, and the emulator's iot:Data-ATS MQTT listener reachable at DescribeEndpoint(endpointType="iot:Data-ATS") on port 8883.

Cause 1 (revoked certificate still authenticates):
1. iot.CreatePolicy with Statement [{Effect: Allow, Action: "iot:Connect", Resource: "arn:aws:iot:<region>:<account>:client/<clientId>"}]; iot.CreateKeysAndCertificate(setAsActive=true); iot.AttachPolicy(policy, certificateArn).
2. Open an mTLS MQTT 3.1.1 session as <clientId> with the issued cert/key — CONNACK rc=0 (expected). Disconnect; iot-data.GetConnection(<clientId>) reports connected=false with disconnectedSince>0.
3. iot.UpdateCertificate(certificateId, newStatus="REVOKED"); iot.DescribeCertificate confirms status REVOKED.
4. Reconnect with the same cert/key: the emulator answers CONNACK rc=0. AWS closes the socket with no CONNACK. Also check iot.UpdateCertificate(certificateId, newStatus="ACTIVE") is refused CertificateStateException "Not allowed to update from REVOKED status using UpdateCertificate call".

Cause 2 (clean session record survives):
1. With a certificate whose policy allows iot:Connect on two client ARNs and iot:Subscribe on topicfilter/<root>/*, open two mTLS MQTT sessions: one with clean_session=False, one with clean_session=True; SUBSCRIBE both to <root>/orders qos 1 and <root>/+/state qos 0.
2. Confirm iot-data.ListSubscriptions lists both filters for both client ids.
3. DISCONNECT both. ListSubscriptions for the persistent client still lists both filters (correct).
4. ListSubscriptions for the CLEAN client: the emulator answers 200 {"subscriptions": []}. AWS answers 404 ResourceNotFoundException "The client ID is not found. Verify that the client is connected and try again".

Cause 3 (index nextToken):
1. With a live MQTT session holding two topic filters, call iot-data.ListSubscriptions(clientId=<id>, maxResults=1).
2. The response's nextToken is "1" — a page index, not opaque base64.
3. Call ListSubscriptions(clientId=<id>, maxResults=1, nextToken="c2ltMnJlYWwtbmV2ZXItaXNzdWVkLXBhZ2U") (never issued): AWS refuses 400 InvalidRequestException "This nextToken isn't valid".

Cause 4 (wrong refusal class for a tampered session token):
1. iam.CreateRole trusted by arn:aws:iam::<account>:root; iam.PutRolePolicy allowing iot:Publish and iot:RetainPublish on arn:aws:iot:<region>:<account>:topic/<topic>; sts.AssumeRole.
2. iot-data.Publish(topic=<topic>, qos=1, retain=true, payload=b"first-accepted") with those credentials — accepted; GetRetainedMessage returns b"first-accepted".
3. Build an iot-data client with the same AccessKeyId/SecretAccessKey but the SessionToken with one middle character replaced, and repeat the publish.
4. The emulator refuses 403 InvalidClientTokenId "The security token included in the request is invalid"; AWS refuses 403 ForbiddenException "Forbidden".
