Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-data.mqtt-connect-with-revoked-certificate-rejected
Issue-Shape-Id: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Key: iot-data.mqtt-connect-with-revoked-certificate-rejected|run#25|AssertionError|assert outcome == (None, _CONNECTION_LOST), (
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: 6fe1e9defbc28e8ce93a2dd47366e42cc5e4b01a

# iot-data: a REVOKED device certificate still authenticates at the iot:Data-ATS MQTT broker — CONNECT is answered CONNACK 0 instead of the socket being closed with no CONNACK

> _Note: this issue was identified against the code base at commit `6fe1e9defbc28e8ce93a2dd47366e42cc5e4b01a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
MQTT CONNECT on iot:Data-ATS (UpdateCertificate newStatus=REVOKED)

## Description
One net-new cause, grounded in the single surviving failing check under the suite heading `### iot-data` (the other iot-data and iot failures in this run are marked OWNED by open issues and were skipped).

Context on prior records — this cause is NOT covered by an open issue. It was previously bundled as cause 1 of the now-RESOLVED issue `20261229T141310Z-iot-data-4-net-new-causes-a-revoked.md`, whose resolution note states causes 2-4 were implemented and "CAUSE 1 IS NOT IMPLEMENTED ... the broker's admission decision was left exactly as it was". That issue is fixed, so it no longer carries this check's replay key and no longer covers it; the check still fails identically, so it is re-filed here. Its resolution note points at two open records for the same blocker, filed under service `iot`, neither of which carries this check: `20261122T200530Z-iot-the-iot-data-ats-mqtt-broker-never.md` (INACTIVE certificate status and IoT policy evaluation at the broker) and `20261114T082236Z-iot-credential-provider-mtls-exchange-is-vendor-blocked.md` (the core-listener client-authentication change, stated for a maintainer). This is NOT a REOPENS case: the emulator does not refuse the call, it accepts a connection AWS refuses.

Cause 1 of 1 — a certificate moved to REVOKED still authenticates an MQTT session.
AWS: the control-plane transition is modeled — Smithy (com.amazonaws.iot): `UpdateCertificate` PUT /certificates/{certificateId}, input `certificateId` (@length 64..64, pattern ^(0x)?[a-fA-F0-9]+$) and required `newStatus` (enum CertificateStatus), error `CertificateStateException` (client, HTTP 406). The handshake behavior is recorded behavior only: REVOKED is a terminal state, and once UpdateCertificate has set it (DescribeCertificate reporting status REVOKED), that certificate can no longer authenticate at the iot:Data-ATS endpoint. The broker closes the TCP/TLS transport and sends NO CONNACK at all — a paho client observes (connack=None, disconnect reason 7 = connection lost) — the refused attempt opens no session (GetConnection keeps connected=false and does not move disconnectedSince), and a different ACTIVE certificate carrying the same policy still connects as the same client id. Certificate ids, client ids and timestamps are per-run values; the requirement is the admission rule.
Emulator: after `UpdateCertificate(certificateId=<id>, newStatus="REVOKED")` succeeded and `DescribeCertificate` correctly reported status "REVOKED", reconnecting over mutual TLS with the revoked key material was answered with a normal successful CONNACK rc=0: `AssertionError: connecting with the revoked certificate gave (connack, drop)=(0, None), expected the broker to close the socket with no CONNACK: (None, 7)`. The broker's admission step never resolves the presented certificate against the iot registry, so revocation changes only the control-plane read. (The check stops at that assertion, so the later assertions — that the refused connect leaves disconnectedSince unmoved, and that UpdateCertificate back to ACTIVE is refused CertificateStateException with the fixed sentence "Not allowed to update from REVOKED status using UpdateCertificate call" — were never exercised and are not claimed as observed here.)
Why: revocation is the emergency control for a compromised device. A client validating its revocation runbook against the emulator sees a revoked credential keep connecting, publishing and subscribing exactly as before, so an incident-response regression is invisible and every negative test of credential revocation passes vacuously.
Fix: the iot:Data-ATS broker's mutual-TLS admission path (the listener/authenticator that terminates the device handshake, plus the iot-service certificate state it must consult) must resolve the presented client certificate in the iot registry and refuse the handshake unless its status is ACTIVE — REVOKED, like INACTIVE, must be refused by closing the transport with no CONNACK and registering no connection. Per the resolved issue's note this requires the core listener to request and expose the presented client chain, which today is built with no client authentication.
Traces: iot-data.mqtt-connect-with-revoked-certificate-rejected.

## Evidence
Suite: 126/134 passed (94.0%), 8 mismatched, 0 errored. Seven of the eight failures are marked OWNED by open issues and skipped; this is the one surviving failure.

[mismatch] iot-data.mqtt-connect-with-revoked-certificate-rejected (check_iot_data_mqtt_connect_with_revoked_certificate_rejected.py line 181)
  Setup, all of which succeeded: iot.CreatePolicy allowing iot:Connect on arn:aws:iot:<region>:<account>:client/<clientId>; iot.CreateKeysAndCertificate(setAsActive=true); iot.AttachPolicy(policy, certificateArn); an initial mTLS MQTT 3.1.1 session opened with CONNACK rc=0; iot-data.GetConnection reported connected=true, then connected=false with disconnectedSince > 0 after the close; iot.UpdateCertificate(certificateId, newStatus="REVOKED") accepted and iot.DescribeCertificate confirmed certificateDescription.status == "REVOKED".
  Expected: reconnecting with the revoked cert/key gives (connack, drop) == (None, 7) — the broker closes the socket and sends no CONNACK.
  Actual: `AssertionError: connecting with the revoked certificate gave (connack, drop)=(0, None), expected the broker to close the socket with no CONNACK: (None, 7)` — CONNACK rc=0, the session was admitted.

Per-run values (certificate id, client id, policy name, account, region, timestamps) fill the templates; the requirement is that a non-ACTIVE (REVOKED) certificate is refused admission with no CONNACK and no session record.

## Steps to Reproduce
Prerequisite: paho-mqtt, and the emulator's iot:Data-ATS MQTT listener reachable at iot.DescribeEndpoint(endpointType="iot:Data-ATS") on port 8883.

1. iot.CreatePolicy with Statement [{Effect: Allow, Action: "iot:Connect", Resource: "arn:aws:iot:<region>:<account>:client/<clientId>"}].
2. iot.CreateKeysAndCertificate(setAsActive=true); iot.AttachPolicy(policyName=<policy>, target=<certificateArn>); write certificatePem and keyPair.PrivateKey to disk.
3. Open an mTLS MQTT 3.1.1 session as <clientId> with that cert/key — CONNACK rc=0 (expected). Disconnect; iot-data.GetConnection(clientId=<clientId>) reports connected=false with disconnectedSince > 0.
4. iot.UpdateCertificate(certificateId=<id>, newStatus="REVOKED"); iot.DescribeCertificate(certificateId=<id>) confirms status "REVOKED".
5. Reconnect with the SAME cert/key: the emulator answers CONNACK rc=0 and admits the session. AWS closes the socket with no CONNACK (paho: connack=None, disconnect rc=7), leaves GetConnection at connected=false with disconnectedSince unchanged, and refuses iot.UpdateCertificate(certificateId=<id>, newStatus="ACTIVE") with CertificateStateException "Not allowed to update from REVOKED status using UpdateCertificate call".
