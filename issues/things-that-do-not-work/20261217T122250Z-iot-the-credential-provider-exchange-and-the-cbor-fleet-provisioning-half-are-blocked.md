Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.role-alias-duration-above-role-max-session-rejected iot.role-alias-duration-sets-vended-credential-expiry iot.register-thing-over-mqtt-serves-cbor-and-rejects-an-unknown-payload-format
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot.role-alias-duration-above-role-max-session-rejected|run#27|AssertionError|assert control.status_code == 200, (
Issue-Key: iot.role-alias-duration-sets-vended-credential-expiry|_lifetime_near#31|AssertionError|raise AssertionError(
Issue-Key: iot.register-thing-over-mqtt-serves-cbor-and-rejects-an-unknown-payload-format|request#37|AssertionError|raise AssertionError(f"no reply to {topic!r} within {budget_s}s") from None
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# iot: the two causes a device's CERTIFICATE has to authenticate — the iot:CredentialProvider credential exchange, and the CBOR half of the reserved fleet-provisioning topics — are kept open

> _Split out of `20261217T122250Z-iot-6-net-new-causes-the-iot-credentialprovider.md` (its Cause 1 of 6 and Cause 2 of 6), whose other four causes are implemented and replay green. These two are kept open on their own because neither can be served from inside the emulator today: both need the client certificate of a device's connection, and the blocker is in the read-only `vendor/` tree, named below._

## Operation
DescribeEndpoint (the `iot:CredentialProvider` endpoint it publishes), and the broker's reserved fleet-provisioning topics

## Description

=== Cause 1: the published iot:CredentialProvider address serves no credential exchange ===
AWS: recorded behavior only — `DescribeEndpoint(endpointType='iot:CredentialProvider')` returns a host that
serves `GET /role-aliases/{roleAlias}/credentials` over MUTUAL TLS. With an ACTIVE certificate carrying a
policy that grants `iot:AssumeRoleWithCertificate` on the alias ARN, the exchange answers HTTP 200 with a
credentials object (accessKeyId, secretAccessKey, sessionToken, expiration) whose lifetime equals the
alias's `credentialDurationSeconds`; when that duration exceeds the role's `MaxSessionDuration` the
exchange answers HTTP 400 with body message "The requested CredentialDurationSeconds exceeds the
MaxSessionDuration set for the role" and no credentials member, while the alias keeps the duration it was
created with.

Emulator: every request to that path answers HTTP 404 with the front door's generic
`{"__type":"UnknownService", ...}` body, so neither the 200 control exchange nor the 400 over-max refusal
can occur.

=== Cause 2: the CBOR half of the reserved fleet-provisioning topics is not served ===
AWS: recorded behavior only — a claim-authenticated MQTT session that publishes to
`$aws/certificates/create/cbor` receives a CBOR reply on `$aws/certificates/create/cbor/accepted` carrying
`certificatePem`, `certificateId` and `certificateOwnershipToken`; a publish in a payload format the topic
does not name is answered on the matching `.../rejected` topic (with an empty payload for a format level
outside the two the topics are published with).

Emulator: no reply arrives on `$aws/certificates/create/cbor` within 30 s — only the JSON half of the three
reserved exchanges (`create`, `create-from-csr`, one template's `provision`) is served
(`services/service-com-amazonaws-iot-awsiotservice/src/state/mqtt_provisioning.rs`).

## Why this is open rather than fixed
Both causes need the X.509 CLIENT CERTIFICATE of the device's connection, and no client certificate can
reach a handler in this emulator:

* `vendor/server/src/tls_certificate_authority.rs:92-100` — `TlsCertificateAuthority::server_config`, the ONE
  rustls `ServerConfig` every listener and the in-band upgrader start from, is built `.with_no_client_auth()`;
  the configuration and the key stay private to that crate, so no service can build a second one presenting
  the certificate clients trust.
* `vendor/server/src/listeners.rs:264-279` — `TlsUpgrader::accept`, which a service-opened socket borrows,
  returns only the decrypted stream and the negotiated ALPN id, dropping the rustls connection that would
  carry `peer_certificates()`.
* `services/common/src/iot_mqtt_broker/wire.rs:215-274` — consequently the broker's CONNECT admits a session
  after checking only the client id and the will size: a session presents no principal.

So the credentials provider has no principal to authorise `iot:AssumeRoleWithCertificate` against, and the
fleet-provisioning certificate-create arms cannot tell a claim-authenticated session from any other
publisher. A CBOR implementation of cause 2 was written and replayed green, and was WITHDRAWN before
landing: extending that exchange is refused by the merge gate's security reviewers (CC-08 / CWE-306 /
SR-AUTHN-06) precisely because the create arms check no caller credential, and the refusal they ask for
would refuse every create — including the ones the recording serves and the JSON half already serves.

REQUIRED CORE CHANGE: a core listener that REQUESTS the client certificate (rustls
`WebPkiClientVerifier`, or an acceptor that admits an unauthenticated peer but records one when it is
presented) and places the presented chain in the request's extensions, plus the same for a session the
broker accepts, so a service handler can resolve it to the IoT certificate principal. With that, this
service can claim `GET /role-aliases/{roleAlias}/credentials`, evaluate the certificate's attached policies
through `state::policy_evaluation`, bound the vended lifetime against the role's `MaxSessionDuration` and
mint the session with `ctx.credential_store()`; and the reserved topics can serve both payload formats to a
session that proves a claim certificate.

## Related open issues
`20261114T082236Z-iot-credential-provider-mtls-exchange-is-vendor-blocked.md` and
`20261111T093215Z-iot-3-net-new-causes-the-published-endpoint.md` describe the same unrouted credentials
endpoint for other checks; `20261126T020902Z-iot-a-createprovisioningclaim-claim-certificate-still-authenticates-no.md`
and `20261115T062827Z-iot-a-claim-certificate-minted-by-createprovisioningclaim-completes.md` describe the
same missing session principal on the broker. This record exists because those do not carry the three replay
keys above.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: create a role, a role alias (`credentialDurationSeconds=900`) and an ACTIVE certificate with a
   policy granting `iot:AssumeRoleWithCertificate` on the alias ARN; resolve
   `DescribeEndpoint(endpointType='iot:CredentialProvider')` and `GET /role-aliases/<alias>/credentials` over
   mTLS. Repeat with an alias whose `credentialDurationSeconds` (7200) exceeds the role's `MaxSessionDuration`.
3. Cause 2: open a claim-certificate MQTT session, subscribe to `$aws/certificates/create/cbor/accepted` and
   `/rejected`, and publish an empty CBOR payload to `$aws/certificates/create/cbor`.
