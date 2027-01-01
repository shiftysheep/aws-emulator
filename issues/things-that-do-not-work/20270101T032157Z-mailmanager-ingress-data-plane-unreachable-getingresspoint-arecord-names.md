Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected mailmanager.closed-ingress-point-refuses-smtp-until-reopened mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point mailmanager.create-ingress-point-client-token-replay-rejected
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected|_attempt#12|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Key: mailmanager.closed-ingress-point-refuses-smtp-until-reopened|_submit#22|EgressRefused|smtp = smtplib.SMTP(host, port, timeout=30)
Issue-Key: mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties|_rcpt_reply#18|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Key: mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point|_rcpt#23|EgressRefused|smtp = smtplib.SMTP(host, port, timeout=30)
Issue-Key: mailmanager.create-ingress-point-client-token-replay-rejected|_replay_refusal#14|AssertionError|raise AssertionError(f"the replayed create was accepted and answered an id of {len(accepted)} chars")
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: f4f6901d80944f1c0907a6cac3cbab9e65dea28a

# mailmanager: ingress data plane unreachable (GetIngressPoint ARecord names the emulator host, not the served endpoint) and CreateIngressPoint ignores ClientToken idempotency

> _Note: this issue was identified against the code base at commit `f4f6901d80944f1c0907a6cac3cbab9e65dea28a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Two net-new root causes in the mailmanager ingress-point component. Both must be closed before submitting.

Cause 1 of 2: GetIngressPoint publishes an ARecord the emulator does not serve, so no SMTP ingress behaviour can be exercised.
Failing check ids: mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected, mailmanager.closed-ingress-point-refuses-smtp-until-reopened, mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties, mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point.
AWS: Smithy (com.amazonaws.mailmanager#MailManagerSvc) models GetIngressPointResponse.ARecord : IngressPointARecord — "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager." CreateIngressPoint (input ClientToken/IngressPointName/Type/RuleSetId/TrafficPolicyId/IngressPointConfiguration/TlsPolicy) provisions the endpoint and GetIngressPoint reports Status (IngressPointStatus) plus ARecord. The contract is that once Status is ACTIVE, the name in ARecord is the address at which that ingress point's SMTP submission listener (port 587, STARTTLS, AUTH with the ingress point id and the configured SmtpPassword) terminates. The model does not constrain the hostname text — only that the name the service hands back is the name the service is reachable at.
Emulator: GetIngressPoint settles to ACTIVE and returns ARecord = the emulator host machine's own EC2 private-DNS name (in this run 'ip-10-0-146-156.us-west-2.compute.internal'; the octets and region are a per-environment value, not part of the requirement — what is wrong is that the value is derived from the host machine's interface rather than from the endpoint the emulator is served on). Every check that then opens an SMTP session against the published record is refused before any byte is sent: 'CapabilityNotOffered: the target serves no address for ip-10-0-146-156.us-west-2.compute.internal' / 'simparity.egress.EgressRefused: egress refused: ... is not the endpoint under test (127.0.0.1); ... the emulator announces an address other than the endpoint it is reached on'. The host came out of the emulator's own GetIngressPoint response, so this is the emulator announcing an address other than the one it serves.
Why: a client does exactly what the documentation says — read ARecord and point mail at it — and gets a name that does not resolve to Mail Manager. Everything downstream of ingress is unobservable: AUTH rejection of a wrong SmtpPassword, an ingress point CLOSED then reopened refusing/accepting SMTP, traffic-policy ALLOW/DENY evaluation at RCPT TO, and traffic-policy updates taking effect on a live ingress point.
Fix: the mailmanager ingress-point component — CreateIngressPoint's provisioning and recorded state, and GetIngressPoint's serialization of ARecord. ARecord must be derived from the authority the emulator is actually reached on (the listener's advertised endpoint), never from the host machine's private-DNS name, and Status must only become ACTIVE once an SMTP submission listener is accepting on that address. The SMTP listener itself (AUTH/STARTTLS on 587, traffic-policy evaluation at RCPT TO, ingress point open/closed gating) is the downstream work this unblocks.
Note: the open issue 20261215T215303Z-mailmanager-getingresspoint-publishes-an-arecord-naming-an-ec2.md describes this same published-address defect and already owns three other ingress checks (address-list-gated-traffic-policy-admits-only-listed-recipients, authenticated-ingress-point-archives-the-delivered-message, traffic-policy-deny-rejects-rcpt-to-a-matching-recipient); it does not carry the four check ids listed above, which are filed here so they are re-replayed when the address fix lands.
Traces: the four check ids above, all refused identically at the first smtplib.SMTP(ARecord, 587).

Cause 2 of 2: CreateIngressPoint replayed with the same ClientToken and identical parameters is accepted a second time instead of being refused with ConflictException.
Failing check id: mailmanager.create-ingress-point-client-token-replay-rejected.
AWS: Smithy marks CreateIngressPointRequest.ClientToken with @idempotencyToken (IdempotencyToken, @length 1-128) and CreateIngressPoint carries @idempotent, with ConflictException (httpError 409) among its modelled errors. The recording shows a replay of the identical request — while the first ingress point is still PROVISIONING and again once it is ACTIVE — answered with HTTP 409, error code 'ConflictException' and message 'Invalid request due to idempotency validation'. In that message the text 'Invalid request due to idempotency validation' is fixed for this error class; the request carries no value interpolated into it. The replay must also add nothing: the original ingress point keeps its Status and its CreatedTimestamp, and ListIngressPoints holds exactly one ingress point under the replayed IngressPointName.
Emulator: the replayed CreateIngressPoint returns 200 with a fresh IngressPointId (the check reports 'the replayed create was accepted and answered an id of 36 chars' — note the id is also a bare 36-char UUID rather than the 'inp-' prefixed form the first create returned, but the defect filed here is the acceptance). No ConflictException is raised, and a second ingress point exists under the same name.
Why: a client that retries a create after a timeout — the exact case @idempotencyToken exists for — silently provisions a duplicate ingress point instead of getting the first one's outcome or a 409, so retries leak resources and ListIngressPoints/name-based lookups become ambiguous.
Fix: CreateIngressPoint's handler and the ingress-point state — record the ClientToken against the created ingress point and, on a replay of a token already recorded, refuse with ConflictException (409, message 'Invalid request due to idempotency validation') without mutating or re-creating anything.
Traces: mailmanager.create-ingress-point-client-token-replay-rejected.

## Evidence
Cause 1 — Expected (AWS): GetIngressPoint on an ACTIVE ingress point returns ARecord = a host that terminates that ingress point's SMTP submission listener; smtplib.SMTP(ARecord, 587) connects, EHLO/STARTTLS/AUTH proceed, a wrong SmtpPassword is rejected at AUTH, a CLOSED ingress point refuses the session until reopened, and RCPT TO verdicts follow the attached traffic policy (including after UpdateTrafficPolicy).
Actual (emulator): GetIngressPoint reports Status=ACTIVE with ARecord = the emulator host's EC2 private-DNS name ('ip-10-0-146-156.us-west-2.compute.internal' in this run), which is not the endpoint under test (127.0.0.1). The harness refuses the connection before any SMTP bytes flow:
  CapabilityNotOffered: the target serves no address for ip-10-0-146-156.us-west-2.compute.internal
  File "egress.py", line 367, in _hook / refuse(host, endpoint_host)
  simparity.egress.EgressRefused: egress refused: 'ip-10-0-146-156.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
Identical refusal, identical host, in all four checks. All preceding control-plane calls (CreateRuleSet, CreateTrafficPolicy, CreateIngressPoint, GetIngressPoint) answered, so the divergence is isolated to the address ARecord publishes and the absence of a listener there.

Cause 2 — Expected (AWS): the second CreateIngressPoint with the same ClientToken and identical parameters raises ClientError with Error.Code == 'ConflictException' and Error.Message == 'Invalid request due to idempotency validation' (HTTP 409), both while the first point is PROVISIONING and after it is ACTIVE; GetIngressPoint then still reports Status=ACTIVE with an unchanged CreatedTimestamp, and ListIngressPoints holds exactly one id under the name.
Actual (emulator): the replay succeeds:
  File "check_mailmanager_create_ingress_point_client_token_replay_rejected.py", line 66, in _replay_refusal
    raise AssertionError(f"the replayed create was accepted and answered an id of {len(accepted)} chars")
  AssertionError: the replayed create was accepted and answered an id of 36 chars
No error is raised at all, and a duplicate ingress point is created.
Smithy reference: CreateIngressPointRequest.ClientToken @idempotencyToken, CreateIngressPoint @idempotent, errors ConflictException(409)/ServiceQuotaExceededException(402)/ValidationException(400); GetIngressPointResponse.ARecord : IngressPointARecord.

## Steps to Reproduce
Cause 1:
1. Against the emulator endpoint call mailmanager CreateRuleSet(RuleSetName=<name>, Rules=[{"Name":"discard","Actions":[{"Drop":{}}]}]) and CreateTrafficPolicy(TrafficPolicyName=<name>, PolicyStatements=[...], DefaultAction="ALLOW").
2. Call CreateIngressPoint(IngressPointName=<name>, Type="AUTH", RuleSetId=<id>, TrafficPolicyId=<id>, IngressPointConfiguration={"SmtpPassword": <password>}).
3. Poll GetIngressPoint(IngressPointId=<id>) until Status leaves PROVISIONING/UPDATING. Observe Status=ACTIVE and ARecord = an EC2 private-DNS style host such as 'ip-10-0-146-156.us-west-2.compute.internal' — not the endpoint the emulator is served on.
4. Attempt smtplib.SMTP(ARecord, 587). The connection targets a host the emulator does not serve; under the replay harness it is refused as EgressRefused/CapabilityNotOffered, so AUTH rejection, open/closed gating and RCPT TO traffic-policy verdicts can never be reached.

Cause 2:
1. Create a rule set and a traffic policy as above.
2. Call CreateIngressPoint with ClientToken=<uuid4>, IngressPointName=<name>, Type="OPEN", RuleSetId=<id>, TrafficPolicyId=<id>, TlsPolicy="REQUIRED" and keep the returned IngressPointId.
3. Replay the byte-identical request (same ClientToken, same parameters) while the first point is PROVISIONING, and again after GetIngressPoint reports ACTIVE. Expected each time: HTTP 409 ConflictException 'Invalid request due to idempotency validation'. Observed: HTTP 200 with a new IngressPointId (36 chars).
4. Call GetIngressPoint on the first id and ListIngressPoints: AWS keeps one ingress point under the name with an unchanged CreatedTimestamp; the emulator now holds two.
