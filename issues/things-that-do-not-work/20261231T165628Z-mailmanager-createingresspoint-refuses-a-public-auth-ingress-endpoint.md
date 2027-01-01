Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|CreateIngressPoint|ValidationException
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: c7398eaa1ed59dbc0a28517a4190c7fbae5555db

# mailmanager CreateIngressPoint refuses a public AUTH ingress endpoint whose TlsPolicy is omitted, with an emulator-invented ValidationException

> _Note: this issue was identified against the code base at commit `c7398eaa1ed59dbc0a28517a4190c7fbae5555db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIngressPoint

## Description
Cause 1 of 1: CreateIngressPoint refuses an authenticated (Type=AUTH) ingress endpoint created WITHOUT an explicit TlsPolicy, so an AUTH endpoint can only be created by a caller that names TlsPolicy explicitly. Failing checks: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients, mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected, mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties.

AWS: Smithy (services/service-com-amazonaws-mailmanager-mailmanagersvc/smithy-model/com-amazonaws-mailmanager-mailmanagersvc.json) models CreateIngressPoint input as IngressPointName (required), Type (required, IngressPointType = OPEN|AUTH|MTLS), RuleSetId (required), TrafficPolicyId (required), and the OPTIONAL members IngressPointConfiguration, NetworkConfiguration, TlsPolicy (TlsPolicy = REQUIRED|OPTIONAL|FIPS), Tags. TlsPolicy carries no @required and no @default, and the model states only two constraints on this combination: "If you choose an Authenticated ingress endpoint, you must configure either an SMTP password or a secret ARN" (CreateIngressPointRequest$IngressPointConfiguration) and "The FIPS value is only valid in US and Canada regions" (CreateIngressPointRequest$TlsPolicy). Nothing in the model forbids an AUTH endpoint on the default (public, IPv4-only) network from being created with TlsPolicy left unspecified. Recorded behavior confirms it: in all three traces the recording calls CreateIngressPoint with Type=AUTH, IngressPointConfiguration={SmtpPassword: ...}, no NetworkConfiguration and no TlsPolicy, and AWS accepts the call (HTTP 200 with an IngressPointId) and the endpoint goes on to reach ACTIVE and serve SMTP. The sibling checks that pass TlsPolicy="FIPS" with Type=AUTH get past the same call in the emulator, which isolates the omitted member as the trigger.

Emulator: the create is refused with HTTP 400 ValidationException and the message "Public Auth IngressPoint is not compatible with TlsPolicy Optional" — botocore reports `An error occurred (ValidationException) when calling the CreateIngressPoint operation: Public Auth IngressPoint is not compatible with TlsPolicy Optional`. The handler substitutes a default TlsPolicy for the absent member and then judges the request on that substituted value: services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/create_ingress_point.rs:474-493 passes `input.tls_policy.as_deref().unwrap_or(crate::state::DEFAULT_TLS_POLICY)` (OPTIONAL) into `crate::state::refuses_public_auth_tls_policy` and answers `crate::state::PUBLIC_AUTH_INGRESS_POINT_TLS_POLICY`. The refusal text is also not a message AWS is recorded answering for any request in this suite; in this message "Public Auth IngressPoint is not compatible with TlsPolicy" would be the fixed text and the trailing policy name the value taken from the request, but the request named no policy at all, so the emulator is quoting a value the caller never sent.

Why: every client that creates an authenticated ingress endpoint the way the API models it — Type=AUTH plus an SmtpPassword or SecretArn, leaving TLS to the service default — is refused outright with a 400 it cannot act on (it sent no TlsPolicy to correct). No AUTH endpoint exists, so nothing downstream can run: SMTP AUTH, address-list gating of recipients and traffic-policy swaps on a live endpoint are all unreachable. Three behavioral checks die on their very first create. A client that retries cannot recover without inventing a TlsPolicy value the API never asked it for.

Fix: the create's validation, in the `accepted()` precondition block of services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/create_ingress_point.rs (the public-AUTH/TLS guard) together with the default it reads from crate::state (DEFAULT_TLS_POLICY / refuses_public_auth_tls_policy). A request that states no TlsPolicy must be accepted for Type=AUTH on the default network and the endpoint provisioned; the guard must not fire on a value the request did not carry. Whatever the stored default is, it must be one the endpoint can be created under, and GetIngressPoint must report it back consistently (the swap check compares TlsPolicy only before/after, so it constrains consistency, not a particular value).

Traces: see trace_ids — the three failing behavioral checks above, all failing on the first CreateIngressPoint call of the check body.

## Evidence
Expected (recorded AWS): CreateIngressPoint(IngressPointName=<name>, Type="AUTH", RuleSetId=<rs>, TrafficPolicyId=<tp>, IngressPointConfiguration={"SmtpPassword": <secret>}) with no TlsPolicy and no NetworkConfiguration -> HTTP 200, {"IngressPointId": "inp-..."}; the endpoint then reports PROVISIONING and settles ACTIVE with an ARecord.

Actual (emulator): HTTP 400 ValidationException, Message = "Public Auth IngressPoint is not compatible with TlsPolicy Optional". Replay output for all three checks:
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateIngressPoint operation: Public Auth IngressPoint is not compatible with TlsPolicy Optional

Contrast within the same suite: checks issuing the same AUTH create WITH TlsPolicy="FIPS" (e.g. mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point) get past CreateIngressPoint and fail later on unrelated id-prefix assertions, so the omitted TlsPolicy member is the trigger.

Source: services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/create_ingress_point.rs:474-493 defaults the absent member to crate::state::DEFAULT_TLS_POLICY and then refuses on it.

Model: CreateIngressPoint input — TlsPolicy (target TlsPolicy, enum REQUIRED|OPTIONAL|FIPS) is not required and has no default; errors ConflictException(409), ServiceQuotaExceededException(402), ValidationException(400).

## Steps to Reproduce
1. CreateRuleSet and CreateTrafficPolicy to obtain a RuleSetId and a TrafficPolicyId.
2. Call CreateIngressPoint with: IngressPointName=<valid name>, Type="AUTH", RuleSetId=<rs from step 1>, TrafficPolicyId=<tp from step 1>, IngressPointConfiguration={"SmtpPassword": "<8-64 char password matching the modeled pattern>"}. Send NO TlsPolicy and NO NetworkConfiguration.
3. Observe HTTP 400 ValidationException "Public Auth IngressPoint is not compatible with TlsPolicy Optional" instead of a 200 carrying an IngressPointId.
4. Repeat the same call adding TlsPolicy="FIPS" (in a us-* region): it is accepted — confirming only the omitted TlsPolicy is refused.
5. Re-replay the three checks in trace_ids to confirm the fix.
