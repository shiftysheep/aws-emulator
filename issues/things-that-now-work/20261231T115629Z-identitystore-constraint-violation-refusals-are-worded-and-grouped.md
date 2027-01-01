Issue-Source: trace-sweep-divergence
Issue-Trace: identitystore-create-user-display-name-format-character-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: identitystore-create-user-display-name-format-character-rejected identitystore-create-user-display-name-length-bound-rejected identitystore-create-user-email-value-length-limit-refused identitystore-create-user-locale-character-class identitystore-create-user-name-formatted-length-limit-refused identitystore-create-user-postal-code-length-bound identitystore-create-user-timezone-length-bounds identitystore-create-user-two-emails-over-limit-rejected identitystore-get-group-id-external-id-length-bounds identitystore-update-identity-store-api-source-ip-length-refused identitystore-update-identity-store-scim-source-ip-pattern-refused identitystore-update-identity-store-source-ip-cidr-pattern-rejected
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore|CreateUser|4xx->4xx|$.Message
Issue-Key: identitystore|CreateUser|4xx->4xx|$.message
Issue-Key: identitystore|GetGroupId|4xx->4xx|$.message
Issue-Key: identitystore|UpdateIdentityStore|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a

# identitystore constraint-violation refusals are worded and grouped unlike AWS validation messages

> _Note: this issue was identified against the code base at commit `c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUser

## Description
Four causes in the identitystore boundary validator: the refusal's HTTP status (400) and error code (ValidationException) are right everywhere, but the constraint-violation TEXT is absent, mis-rendered, mis-ordered or mis-grouped relative to what the recorded service answers. AWS's wording for this error class is a template — "<n> validation error(s) detected: " followed by one "Value <value> at '<memberPath>' failed to satisfy constraint: Member must <constraint>" per violation, joined by "; " — whose fixed text is that scaffolding and whose variable parts (the member path, the offending value, the limit, the pattern) come from the request and the model. Each cause below is one way the emulator departs from that template.

Cause 1 of 4 — the refusal carries no Message at all (CreateUser; 7 fixtures).
AWS: a CreateUser member that violates its modelled constraint is refused 400 ValidationException whose body carries the constraint text under Message, e.g. for a DisplayName holding a character outside the modelled class: "1 validation error detected: Value at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts: the member path taken from the request (displayName, locale, timezone, name.formatted, addresses.0.member.postalCode, emails.0.member.value ... — the cluster's 7 fixtures cover pattern AND length violations on all of them) and the constraint from the model, with the pattern's ^...$ anchors stripped (Smithy: CreateUser.DisplayName -> SensitiveStringType, @length 1..1024, @pattern "^[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+$"; ValidationException @error("client") @httpError(400)).
Emulator: status 400 and __type ValidationException match, but the response has NO Message member — $.Message: missing (expected the sentence above, got None). The caller is refused with no statement of what was wrong.
Why: every client that surfaces or logs e.Message / e.response['Error']['Message'] gets an empty string, and anything that parses the member path out of the message to point at the offending field has nothing to parse.
Hypothesis: the emulator serializes this refusal's text under a lowercase "message" key — it does exactly that for the list-length refusal in Cause 2 of the same operation — while the recorded refusal places it under "Message"; either way no Message member is present on the wire.
Fix: the identitystore crate's boundary-validation refusal rendering (crate::service::validation, beside the seam that answers a refused request) and the ValidationException serializer that names its members.
Traces: identitystore-create-user-display-name-format-character-rejected#task#5 (7 fixtures: also identitystore-create-user-display-name-length-bound-rejected#task#5, identitystore-create-user-email-value-length-limit-refused#task#3, identitystore-create-user-locale-character-class#task#4, identitystore-create-user-name-formatted-length-limit-refused#task#3, identitystore-create-user-postal-code-length-bound#task#3, identitystore-create-user-timezone-length-bounds#task#3).

Cause 2 of 4 — a structure rendered inside a validation message drops its unset members (CreateUser.Emails).
AWS: a CreateUser carrying two Emails violates @length max 1 on the list and is refused 400 ValidationException with message "1 validation error detected: Value '[Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=true, verificationStatus=null), Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=false, verificationStatus=null)]' at 'emails' failed to satisfy constraint: Member must have length less than or equal to 1". Fixed text: the scaffolding, the structure name "Email(", the member names "value=", "type=", "primary=", "verificationStatus=", the "*** REDACTED ***" standing in for each @sensitive member, and the limit sentence. Variable parts: the number of elements, each element's primary flag, and the limit (1) read from the model (Smithy: CreateUser.Emails -> Emails, @length 1..1). The rule the recording states: EVERY modelled member of the structure is rendered, an unset one as "<name>=null".
Emulator: same status, code and path, but it renders each element as "Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=true)" — the unset verificationStatus member is omitted instead of rendered as verificationStatus=null, so the message differs from AWS's for every such refusal.
Why: a client asserting on, or alerting from, the refusal text sees a message AWS never produces, and the rendering is wrong for every structure with unset members in every list-length refusal, not just Email.
Fix: the structure-to-string rendering used when the boundary validator embeds an offending value in its message — it must emit all modelled members, unset ones as null.
Traces: identitystore-create-user-two-emails-over-limit-rejected#task#3.

Cause 3 of 4 — multiple violations on one member are emitted in the wrong order (GetGroupId).
AWS: an alternate identifier whose externalId.id is both empty and outside the modelled character class is refused with "2 validation errors detected: Value at 'alternateIdentifier.externalId.id' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'alternateIdentifier.externalId.id' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+" — the LENGTH constraint is reported before the PATTERN constraint. Fixed text: the scaffolding and the two constraint sentences; variable parts: the count, the member path and the limits/pattern from the model.
Emulator: emits the same two violations with the same wording but in the opposite order (pattern first, then length), so the message text diverges.
Why: the message is a requirement, and a client that matches on it (or merely displays the first reported violation) sees a different first failure than AWS reports. The same ordering rule is visible in Cause 4's recorded composite, where length constraints also precede the pattern.
Fix: the ordering the boundary validator uses when it collects several violations for one member — length before pattern.
Traces: identitystore-get-group-id-external-id-length-bounds#task#5.

Cause 4 of 4 — violations on a list's ELEMENTS are reported per element instead of as one composite error at the list path (UpdateIdentityStore; 5 fixtures).
AWS: a networkConfiguration.apiAllowSourceIps entry that is not a valid CIDR is refused as ONE error carried at the LIST's path, with the whole list as the offending value and the element's constraints gathered into a bracketed composite: "1 validation error detected: Value '[2001:0db8:0000:0000:0000:0000:0000:00001/128]' at 'networkConfiguration.apiAllowSourceIps' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 43, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: <cidr pattern>, Member must not be null]". Fixed text: the scaffolding, "failed to satisfy constraint: Member must satisfy constraint: [", the four constraint clauses in that order (max length, min length, pattern, not null) and the closing "]"; variable parts: the list rendered from the request, the member path, and the limits/pattern read from the model.
Emulator: reports "2 validation errors detected: ..." instead — one error per failing element constraint, each addressed at the INDEXED element path 'networkConfiguration.apiAllowSourceIps.1.member' with the single element as the value, and again pattern before length. Both the error count, the member path and the grouping diverge.
Why: a client that reads the member path to highlight the offending input is pointed at a path AWS never emits, and the reported error count differs, so any "n validation errors" parsing is wrong.
Fix: how the boundary validator attributes element-level constraint failures of a list member — one composite error at the list path, not one per element.
Traces: identitystore-update-identity-store-api-source-ip-length-refused#task#2 (5 fixtures: also identitystore-update-identity-store-api-source-ip-length-refused#task#3, identitystore-update-identity-store-scim-source-ip-pattern-refused#task#2 and #task#3, identitystore-update-identity-store-source-ip-cidr-pattern-rejected#task#1).

Related but not covering this: open issue 20261229T114228Z-cloudtrail-identitystore-identitystore-error-responses-carry-no-request-id-so.md concerns the missing RequestId member on identitystore refusals, not the message text; open issue 20261230T204409Z-identitystore-updateuser-rejects-a-mutation-of-the-immutable-userid.md concerns one UpdateUser message.

## Evidence
Replay of simparity-wire-aws-v1, four mismatch clusters, every one status 400 -> 400 (status and __type correct, body text diverging):

1. service=identitystore|CreateUser|status=400->400|keys=$.Message — fixture identitystore-create-user-display-name-format-character-rejected step task#5, 7 fixtures affected.
   $.Message: missing (expected "1 validation error detected: Value at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+", got None)

2. service=identitystore|CreateUser|status=400->400|keys=$.message — fixture identitystore-create-user-two-emails-over-limit-rejected step task#3.
   expected: "1 validation error detected: Value '[Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=true, verificationStatus=null), Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=false, verificationStatus=null)]' at 'emails' failed to satisfy constraint: Member must have length less than or equal to 1"
   actual:   "1 validation error detected: Value '[Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=true), Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=false)]' at 'emails' failed to satisfy constraint: Member must have length less than or equal to 1"
   Sole difference: the unset verificationStatus member is dropped from each rendered Email.

3. service=identitystore|GetGroupId|status=400->400|keys=$.message — fixture identitystore-get-group-id-external-id-length-bounds step task#5.
   expected: "2 validation errors detected: Value at 'alternateIdentifier.externalId.id' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'alternateIdentifier.externalId.id' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+"
   actual:   the same two clauses in the reverse order (pattern first, length second).

4. service=identitystore|UpdateIdentityStore|status=400->400|keys=$.message — fixture identitystore-update-identity-store-api-source-ip-length-refused step task#2, 5 fixtures affected.
   expected: "1 validation error detected: Value '[2001:0db8:0000:0000:0000:0000:0000:00001/128]' at 'networkConfiguration.apiAllowSourceIps' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 43, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: ((([0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5])\.){3}...)?, Member must not be null]"
   actual:   "2 validation errors detected: Value '2001:0db8:0000:0000:0000:0000:0000:00001/128' at 'networkConfiguration.apiAllowSourceIps.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ...; Value '2001:0db8:...:00001/128' at 'networkConfiguration.apiAllowSourceIps.1.member' failed to satisfy constraint: Member must have length less than or equal to 43"

Model reference (services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json): ValidationException is @error("client") @httpError(400) with members Message, RequestId, Reason; CreateUser.Emails has @length 1..1; Filter/alternateIdentifier string members carry the @pattern values quoted above.

## Steps to Reproduce
1. Resolve the IdentityStoreId (sso-admin ListInstances).
2. Cause 1: identitystore CreateUser(IdentityStoreId=<store>, UserName=<ok>, DisplayName="<a string containing a character outside [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]>") and read the raw error body: __type is ValidationException and the status is 400, but there is no "Message" member. Repeat with an over-long locale/timezone/name.formatted/postalCode for the same result.
3. Cause 2: CreateUser with two Emails entries and compare the message to the recorded one — each rendered Email lacks ", verificationStatus=null".
4. Cause 3: GetGroupId(IdentityStoreId=<store>, AlternateIdentifier={ExternalId:{Issuer:<ok>, Id:""}}) with an Id that is both empty and outside the character class, and compare the order of the two reported violations: AWS reports the length constraint first.
5. Cause 4: UpdateIdentityStore(IdentityStoreId=<store>, NetworkConfiguration={ApiAllowSourceIps:[<valid cidr>, "2001:0db8:0000:0000:0000:0000:0000:00001/128"]}) and compare: AWS reports 1 error at 'networkConfiguration.apiAllowSourceIps' with a bracketed composite constraint, the emulator reports 2 errors at 'networkConfiguration.apiAllowSourceIps.1.member'.
