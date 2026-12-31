Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-trust-anchor-certificate-data-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-trust-anchor-certificate-data-length-bounds rolesanywhere-trust-anchor-notification-settings-count-limit rolesanywhere-trust-anchor-source-type-outside-enum rolesanywhere-create-profile-role-arns-count-bounds
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->4xx|$.message
Issue-Key: rolesanywhere|CreateProfile|4xx->4xx|$.message
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->5xx|$.message
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->5xx|status
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->2xx|$.message
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->2xx|$.trustAnchor.notificationSettings[*].configuredBy
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: rolesanywhere|CreateTrustAnchor|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# rolesanywhere: constraint refusals diverge — ValidationException message drops the rejected value, SELF_SIGNED_REPOSITORY accepted, empty certificate data 500s

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrustAnchor

## Description
Three distinct root causes in how the rolesanywhere emulator refuses input that violates a modelled constraint. A fixer must close all three before submitting.

Cause 1 of 3: the ValidationException message omits the rejected value, and the enum-value-set phrase lists the wrong value set.
AWS: Smithy (services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model): CreateProfile.roleArns -> RoleArnList @length(0,250); CreateTrustAnchor.source -> Source, Source$sourceData -> SourceData union whose x509CertificateData carries @length(1,204800); Source$sourceType -> TrustAnchorType; modelled error ValidationException (HTTP 400). AWS words EVERY one of these constraint failures as "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: <constraint>". Fixed text: "1 validation error detected: Value '", then "' at '", then "' failed to satisfy constraint: ". Variable parts, all taken from the request and the model: <value> is the submitted value rendered as the service renders it (a list is rendered as "[e1, e2, ...]"), <member path> is the dotted path of the member that failed (observed: "roleArns", "source.sourceData.x509CertificateData", "source.sourceType"), and <constraint> is the constraint phrase ("Member must have length less than or equal to <max>", "Member must have length greater than or equal to <min>", "Member must satisfy enum value set: [CERTIFICATE_BUNDLE, AWS_ACM_PCA]"). Two recorded messages carry the template in full: "1 validation error detected: Value '' at 'source.sourceData.x509CertificateData' failed to satisfy constraint: Member must have length greater than or equal to 1" and "1 validation error detected: Value 'SELF_SIGNED_REPOSITORY' at 'source.sourceType' failed to satisfy constraint: Member must satisfy enum value set: [CERTIFICATE_BUNDLE, AWS_ACM_PCA]".
Emulator: HTTP 400 and the error code ValidationException are right, but the message text diverges on every step of this cluster ($.message value_mismatch, status 400 -> 400). The shared renderer drops the "Value '<value>'" clause entirely: it formats "1 validation error detected: Value at '{member}' failed to satisfy constraint: {constraint}" — no quoted value at all. The enum phrase is likewise built from a hashed ordering of ALL THREE modelled TrustAnchorType values rather than AWS's two-value set "[CERTIFICATE_BUNDLE, AWS_ACM_PCA]", so a sourceType refusal names a different admissible set than AWS names.
Why: a client that parses or asserts on the refusal (every AWS SDK surfaces this message verbatim, and operator runbooks and tests match on it) cannot tell WHICH value was rejected, because the value is absent from the message; a client that reads the admissible set out of the enum refusal is told SELF_SIGNED_REPOSITORY is acceptable when AWS says it is not.
Fix: the shared validation-message renderer used by both the boundary validator and the handlers (crate::state::validation_message, and the service_common validation_message helper that words boundary refusals), plus the enum-value-set list it builds — it must interpolate the rejected value and must name only the values AWS admits.
Traces: rolesanywhere-trust-anchor-certificate-data-length-bounds#task#2 (x509CertificateData over @length max; cluster also covers rolesanywhere-trust-anchor-notification-settings-count-limit#task#1 and rolesanywhere-trust-anchor-source-type-outside-enum#task#1 and #task#2) and rolesanywhere-create-profile-role-arns-count-bounds#task#2 (roleArns over @length max 250) — the same renderer, reached from two operations.

Cause 2 of 3: an empty x509CertificateData is answered with an internal error instead of the modelled ValidationException.
AWS: Smithy: SourceData$x509CertificateData @length(min 1, max 204800); CreateTrustAnchor models ValidationException (HTTP 400). The recording shows a CreateTrustAnchor whose source.sourceData.x509CertificateData is the empty string is refused 400 with message "1 validation error detected: Value '' at 'source.sourceData.x509CertificateData' failed to satisfy constraint: Member must have length greater than or equal to 1" — fixed text as in cause 1, with the empty submitted value and the member path and the min from the model.
Emulator: HTTP 500 with x-amzn-errortype: InternalFailure and message "the emulator encountered an internal error while handling this request" — the @length(min 1) on the union member is never applied, and the empty value reaches a path that raises an internal failure instead of a modelled refusal.
Why: a 500 InternalFailure is retried by every AWS SDK's default retry policy and surfaces as a service outage, where AWS returns a terminal 400 the client can act on; a client validating its own input against the emulator never learns the certificate bundle was empty.
Fix: boundary validation of SourceData$x509CertificateData in the CreateTrustAnchor request walk (the min-length constraint on the union member), so the empty value is refused as a ValidationException before the handler's source resolution runs.
Traces: rolesanywhere-trust-anchor-certificate-data-length-bounds#task#1.

Cause 3 of 3: sourceType SELF_SIGNED_REPOSITORY is accepted and a trust anchor is created, where AWS refuses it.
AWS: Smithy: Source$sourceType -> TrustAnchorType, whose modelled values are [AWS_ACM_PCA, CERTIFICATE_BUNDLE, SELF_SIGNED_REPOSITORY]; CreateTrustAnchor POST /trustanchors, success 201, modelled error ValidationException (400). The recording shows the SERVICE admits only two of those three: a CreateTrustAnchor with source.sourceType = SELF_SIGNED_REPOSITORY is refused 400 ValidationException with message "1 validation error detected: Value 'SELF_SIGNED_REPOSITORY' at 'source.sourceType' failed to satisfy constraint: Member must satisfy enum value set: [CERTIFICATE_BUNDLE, AWS_ACM_PCA]" — fixed text as in cause 1, with the submitted sourceType as the value and the two-value set as the constraint phrase.
Emulator: HTTP 201 with a fully populated trustAnchor body (and therefore no $.message and no x-amzn-errortype at all; the notificationSettings[*].configuredBy values the response carries are only a consequence of a body existing where AWS returns none). The source validation deliberately treats SELF_SIGNED_REPOSITORY as admissible and stores whatever sourceData came with it, because the model ties neither SourceData member to that type.
Why: the emulator creates a trust anchor AWS would never create, so a client that probes which source types this account may use is told SELF_SIGNED_REPOSITORY works, and every later call against the resulting anchor (reads, sessions, deletes) exercises state that cannot exist in AWS.
Fix: the Source validation shared by the CreateTrustAnchor and UpdateTrustAnchor handlers (crate::state::source_rejection) — restrict the admissible sourceType set to CERTIFICATE_BUNDLE and AWS_ACM_PCA and word the refusal with that set, in that order.
Traces: rolesanywhere-trust-anchor-source-type-outside-enum#task#3.

File citations: the renderer in cause 1 is services/service-com-amazonaws-rolesanywhere-rolesanywhere/src/state.rs:607 (validation_message) and the enum ordering it uses at state.rs:1286-1296; the SELF_SIGNED_REPOSITORY carve-out in cause 3 is state.rs:1304-1311; the create path is src/ops/create_trust_anchor.rs:179-191. Unrelated to the open issue 20261229T125021Z-rolesanywhere-alias-arns-are-not-resolved-by-createsession.md, which covers alias ARN resolution and the held-alias message only.

## Evidence
Cause 1 — CreateTrustAnchor (rolesanywhere-trust-anchor-certificate-data-length-bounds#task#2): status 400 expected and 400 returned, but $.message value_mismatch; expected "1 validation error detected: Value '<the 204801-character submitted bundle>' at 'source.sourceData.x509CertificateData' failed to satisfy constraint: Member must have length less than or equal to 204800" (the replay record truncates the expected text mid-value), emulator message built from the template "1 validation error detected: Value at '<member>' failed to satisfy constraint: <constraint>" with no quoted value. Same cluster: rolesanywhere-trust-anchor-notification-settings-count-limit#task#1, rolesanywhere-trust-anchor-source-type-outside-enum#task#1, #task#2. CreateProfile (rolesanywhere-create-profile-role-arns-count-bounds#task#2): expected "1 validation error detected: Value '[arn:aws:iam::000000000000:role/<name>-001, ... ]' at 'roleArns' failed to satisfy constraint: Member must have length less than or equal to 250", emulator message again omits the value.
Cause 2 — rolesanywhere-trust-anchor-certificate-data-length-bounds#task#1: expected status 400 with $.message "1 validation error detected: Value '' at 'source.sourceData.x509CertificateData' failed to satisfy constraint: Member must have length greater than or equal to 1" and a shaped x-amzn-errortype; actual status 500, $.message "the emulator encountered an internal error while handling this request", x-amzn-errortype "InternalFailure".
Cause 3 — rolesanywhere-trust-anchor-source-type-outside-enum#task#3: expected status 400 with $.message "1 validation error detected: Value 'SELF_SIGNED_REPOSITORY' at 'source.sourceType' failed to satisfy constraint: Member must satisfy enum value set: [CERTIFICATE_BUNDLE, AWS_ACM_PCA]" and an x-amzn-errortype header; actual status 201, no $.message, no x-amzn-errortype, and a trustAnchor body whose notificationSettings[0]/[1].configuredBy are 'rolesanywhere.amazonaws.com' where AWS returns no body at all.

## Steps to Reproduce
1. Boot the emulator and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: POST /trustanchors with name=<valid>, source={sourceType: CERTIFICATE_BUNDLE, sourceData: {x509CertificateData: <a string longer than 204800 characters>}} and observe the 400 ValidationException message; likewise POST /profiles with name=<valid> and roleArns = a list of more than 250 IAM role ARNs. In both the message lacks the "Value '<submitted value>'" clause.
3. Cause 2: POST /trustanchors with source={sourceType: CERTIFICATE_BUNDLE, sourceData: {x509CertificateData: ""}}. Observe HTTP 500 InternalFailure instead of HTTP 400 ValidationException.
4. Cause 3: POST /trustanchors with source={sourceType: SELF_SIGNED_REPOSITORY, sourceData: {...}}. Observe HTTP 201 and a created trust anchor instead of HTTP 400 ValidationException naming the enum value set [CERTIFICATE_BUNDLE, AWS_ACM_PCA].
