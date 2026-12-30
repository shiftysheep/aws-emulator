Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rolesanywhere.create-session-alias-arn-follows-moved-trust-anchor-alias rolesanywhere.import-crl-trust-anchor-alias-arn-rejected rolesanywhere.trust-anchor-alias-held-by-another-rejected
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere.create-session-alias-arn-follows-moved-trust-anchor-alias|_until#27|AssertionError|assert done(result), f"{what}: last answer {result!r}"
Issue-Key: rolesanywhere.import-crl-trust-anchor-alias-arn-rejected|run#18|AssertionError|assert message == f"Unable to find Trust Anchor with ID {read_as}.", (
Issue-Key: rolesanywhere.trust-anchor-alias-held-by-another-rejected|run#14|AssertionError|assert message == expected, f"refusal message was {message!r}"
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# rolesanywhere: alias ARNs are not resolved by CreateSession and ImportCrl, and the held-alias ValidationException message is wrong (3 causes)

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSession

## Description
Three distinct root causes in the rolesanywhere emulator, all around alias handling. A fixer must close all three before submitting.

Cause 1 of 3: CreateSession does not accept alias ARNs for trustAnchorArn/profileArn.
Failing check: rolesanywhere.create-session-alias-arn-follows-moved-trust-anchor-alias
AWS: recorded behavior only (CreateSession is the rolesanywhere data-plane endpoint POST /sessions and is not in the on-disk control-plane Smithy model; the control-plane model does show that alias ARNs are first-class identifiers — ImportCrl.trustAnchorArn is a TrustAnchorIdentifierArn with pattern "^arn:aws(-[^:]+)?:rolesanywhere(:.*){2}(:trust-anchor.*|:alias/trust-anchor/.*)$" and UpdateTrustAnchor.trustAnchorId accepts "(trust-anchor|alias/trust-anchor)/..."). The recording shows that a CreateSession request whose trustAnchorArn is the trust anchor's aliasArn and whose profileArn is the profile's aliasArn, signed with a workload certificate issued by the CA the alias holder anchors, is answered 201 with a credentialSet whose credentials assume the profile's role; after the alias is moved to another trust anchor, the same request signed by the NEW holder's CA is answered 201 and the OLD holder's CA is answered 403 AccessDeniedException "Untrusted signing certificate".
Emulator: the first CreateSession through the alias ARNs is answered HTTP 404 with {"__type":"ResourceNotFoundException","message":"The item doesn't exist. arn: <profile alias ARN> ; aborting."} and never succeeds across 10 retries over the 120 s budget, so the alias ARN is never resolved to the profile (or trust anchor) that holds it. Fixed text of the emulator message is "The item doesn't exist. arn: " ... " ; aborting."; the ARN is the value from the request.
Why: a client that stores alias ARNs (the documented stable indirection, so a CA can be rotated without re-configuring workloads) can never obtain credentials — every rolesanywhere session established through an alias ARN fails with a not-found error, and the alias-rotation workflow the aliases exist for is unusable.
Fix: the CreateSession handler's identifier resolution — resolve both trustAnchorArn and profileArn of the form arn:aws:rolesanywhere:<region>:<account>:alias/trust-anchor/<alias> and :alias/profile/<alias> to the resource currently holding that alias before loading it, exactly as GetTrustAnchor already does, and keep the resolution live so a moved alias authenticates against the new holder.

Cause 2 of 3: ImportCrl's ResourceNotFoundException message drops the identifier read out of the ARN.
Failing check: rolesanywhere.import-crl-trust-anchor-alias-arn-rejected
AWS: recorded behavior only for the message text; Smithy: ImportCrl POST /crls, trustAnchorArn required, target TrustAnchorIdentifierArn (the pattern above admits the alias/trust-anchor form), modeled errors AccessDeniedException(403)/ValidationException(400)/ServiceUnavailableException(503). The recording shows AWS refuses an alias ARN as trustAnchorArn with code ResourceNotFoundException and message "Unable to find Trust Anchor with ID <id>." — fixed text "Unable to find Trust Anchor with ID " and a trailing ".", with <id> the variable part AWS reads out of the request's ARN, namely the path segment after the first slash of the ARN's resource part (for arn:aws:rolesanywhere:<region>:<account>:alias/trust-anchor/<alias> that segment is "trust-anchor").
Emulator: the code is right (ResourceNotFoundException) but the message is "Unable to find Trust Anchor with ID ." — the identifier substituted into the template is empty, i.e. the handler's ARN-to-id parse yields nothing for a multi-segment resource part instead of the segment after the first slash.
Why: a client that parses or logs the refusal cannot tell which identifier the service rejected, and any test or operator runbook that matches the documented message does not match.
Fix: the ImportCrl handler's trustAnchorArn parsing/validation — derive the id from the ARN's resource part the way AWS does and interpolate it into the ResourceNotFoundException message.

Cause 3 of 3: the "alias already held" ValidationException message does not use AWS's wording.
Failing check: rolesanywhere.trust-anchor-alias-held-by-another-rejected
AWS: Smithy: CreateTrustAnchor POST /trustanchors and UpdateTrustAnchor PATCH /trustanchor/{trustAnchorId}, member aliasName (AliasName, length 0-256, pattern "^(?!.*//)([A-Za-z]([A-Za-z0-9_/-]*[A-Za-z0-9_-])?)?$"), modeled error ValidationException (400). The recording shows that creating (or updating) a trust anchor with an aliasName another trust anchor in the same account and Region already holds is refused with ValidationException and message "Alias '<aliasName>' is already in use by another trust-anchor in this account" — fixed text "Alias '" / "' is already in use by another trust-anchor in this account" (no trailing period), with <aliasName> the value taken from the request.
Emulator: the status and the code ValidationException are correct, but the message is "The alias <aliasName> is already attached to another resource of this type in this account and Region." — different fixed text, no quoting of the alias, and a trailing period.
Why: callers that branch on the refusal message (the suite's own retry-until-free loop for a released alias is exactly that pattern) treat the refusal as an unknown error and abort instead of retrying, and the message a client surfaces to its users is not the message AWS produces.
Fix: the alias-uniqueness validation shared by the CreateTrustAnchor and UpdateTrustAnchor handlers — emit AWS's message template for the held-alias ValidationException.

Traces: rolesanywhere.create-session-alias-arn-follows-moved-trust-anchor-alias, rolesanywhere.import-crl-trust-anchor-alias-arn-rejected, rolesanywhere.trust-anchor-alias-held-by-another-rejected. Handlers live under services/service-com-amazonaws-rolesanywhere-rolesanywhere/src/ops/ (crate root services/service-com-amazonaws-rolesanywhere-rolesanywhere/src/lib.rs:10). Unrelated to the already-open issue 20261109T193753Z-cloudformation-rolesanywhere-no-aws-rolesanywhere-resource-type-is.md, which covers the CloudFormation resource types only.

## Evidence
Cause 1 — expected: CreateSession via alias ARNs -> HTTP 201 with credentialSet[0].credentials assuming the profile role; actual: HTTP 404 ResourceNotFoundException {'__type': 'ResourceNotFoundException', 'message': "The item doesn't exist. arn: arn:aws:rolesanywhere:us-west-2:000000000000:alias/profile/sim2real-ta-alias-<suffix> ; aborting."} on every one of 10 attempts ("AssertionError: the alias holder's CA never vended a session").
Cause 2 — expected message: "Unable to find Trust Anchor with ID trust-anchor." (fixed text "Unable to find Trust Anchor with ID <id>.", <id> = segment after the first slash of the ARN resource part); actual: "Unable to find Trust Anchor with ID ." ("AssertionError: refusal message was 'Unable to find Trust Anchor with ID .'"). Code ResourceNotFoundException matched.
Cause 3 — expected: ValidationException, "Alias '<aliasName>' is already in use by another trust-anchor in this account"; actual: ValidationException, "The alias <aliasName> is already attached to another resource of this type in this account and Region." ("AssertionError: refusal message was 'The alias sim2real-shared-alias-<suffix> is already attached to another resource of this type in this account and Region.'").

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: CreateTrustAnchor with aliasName=A and a CERTIFICATE_BUNDLE source, CreateProfile with aliasName=A and a role whose trust policy allows rolesanywhere.amazonaws.com, then POST /sessions (AWS4-X509-ECDSA-SHA256, X-Amz-X509 = a leaf issued by that CA) with trustAnchorArn = the trust anchor's aliasArn and profileArn = the profile's aliasArn. Observe 404 ResourceNotFoundException instead of 201.
3. Cause 2: CreateTrustAnchor with aliasName=A, then ImportCrl(name=..., crlData=<DER CRL>, trustAnchorArn=<the trust anchor's aliasArn>). Observe the ResourceNotFoundException message with an empty identifier.
4. Cause 3: CreateTrustAnchor with aliasName=A, then CreateTrustAnchor again with the same aliasName (and likewise UpdateTrustAnchor(trustAnchorId=<other anchor>, aliasName=A)). Observe the ValidationException message wording.
