Issue-Source: trace-sweep-divergence
Issue-Trace: create-saml-provider-private-key-charset-cells
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-saml-provider-private-key-charset-cells iam-delete-saml-provider-arn-length-bounds saml-provider-assertion-encryption-mode-outside-enum-refused saml-provider-context-key-source-key-length-limit
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreateSAMLProvider|4xx->2xx|$.ErrorResponse
Issue-Key: iam|CreateSAMLProvider|4xx->2xx|status
Issue-Key: iam|CreateSAMLProvider|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|CreateSAMLProvider|4xx->4xx|status
Issue-Key: iam|GetSAMLProvider|4xx->2xx|$.ErrorResponse
Issue-Key: iam|GetSAMLProvider|4xx->2xx|status
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLKeyHashes
Issue-Related: 20261229T114213Z-iam-constraint-violation-messages-render-pattern-enum-and.md
Issue-Related: 20261229T114213Z-iam-input-validation-picks-the-wrong-error-code.md
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IAM SAML provider private keys are never validated or persisted, and provider reads diverge

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSAMLProvider

## Description
Five net-new causes in the SAML-provider resource: the AddPrivateKey argument is neither validated nor kept, which then desynchronises create/get/delete for the whole resource.

Cause 1 of 5 — CreateSAMLProvider accepts an AddPrivateKey that violates its character constraint.
AWS: Smithy: CreateSAMLProvider.AddPrivateKey targets privateKeyType with @length 1..16384 and @pattern "^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$"; the operation models InvalidInputException (awsQueryError InvalidInput, HTTP 400). The recording shows AWS refusing such a value with 400, Error.Type Sender, Error.Code "ValidationError" and the constraint message "1 validation error detected: Value at 'addPrivateKey' failed to satisfy constraint: Member must satisfy regular expression pattern: <the service's class for that member>".
Emulator: answers 200 and creates the provider.
Why: a key AWS rejects is accepted, so the emulator's state contains a provider that cannot exist in AWS; every later assertion in the fixture (and in a caller's own flow) then runs against a resource AWS would never have made. This is the root cause of causes 2 and 3.
Fix: CreateSAMLProvider's validation — apply the privateKeyType length and character constraints to AddPrivateKey before the handler mutates state.
Traces: create-saml-provider-private-key-charset-cells#task#2.

Cause 2 of 5 — a retried CreateSAMLProvider is answered EntityAlreadyExists where AWS refuses the key itself.
AWS: Smithy: CreateSAMLProvider models both EntityAlreadyExistsException (EntityAlreadyExists, 409) and InvalidInputException (InvalidInput, 400). The recording shows AWS answering 400 with Error.Code "InvalidInput" and the fixed message "Invalid private key." — a whole-sentence constant with nothing interpolated — because argument validation precedes the name-uniqueness decision.
Emulator: answers 409 with Error.Code "EntityAlreadyExists" and "Provider with name <name> already exists.", i.e. it reports the provider it should never have created in cause 1.
Why: the caller sees a conflict on a name it has not successfully used and is pushed to pick a new name, when the actual defect is the key material. Status (409 vs 400) and code both differ, so retry classification is wrong too.
Fix: CreateSAMLProvider's handler ordering — validate the private key (and raise InvalidInput "Invalid private key.") before the name-collision check.
Traces: create-saml-provider-private-key-charset-cells#task#3.

Cause 3 of 5 — GetSAMLProvider returns 200 for a provider AWS never created.
AWS: Smithy: GetSAMLProvider models NoSuchEntityException (NoSuchEntity, 404). Because the create was refused, the recording shows 404, Error.Type Sender, Error.Code "NoSuchEntity", message naming the ARN that was asked for.
Emulator: 200 with a full GetSAMLProviderResult body.
Why: a read of a non-existent provider succeeds, so a client that probes for existence before creating or deleting takes the wrong branch, and a test asserting the create was rejected passes on the read.
Fix: follows from cause 1 — once the create is refused no state is written and this read 404s; no separate change expected beyond confirming the read path does not synthesise providers.
Traces: create-saml-provider-private-key-charset-cells#task#4.

Cause 4 of 5 — the SAML-provider NoSuchEntity message uses an internal "Manifest not found" wording.
AWS: Smithy: DeleteSAMLProvider models NoSuchEntityException (NoSuchEntity, 404). Recorded message: "Provider with ARN <arn> could not be found" — fixed text "Provider with ARN " and " could not be found", with the ARN taken verbatim from the request.
Emulator: 404 with the right code but "Manifest not found for arn <arn>", leaking the emulator's internal storage vocabulary ("Manifest").
Why: the message is a requirement for this error class; "Manifest" is not an AWS concept and a caller surfacing the refusal to an operator shows text no AWS document contains. The same wording appears on the GetSAMLProvider not-found path, so the defect is in the shared lookup helper.
Fix: the SAML-provider state lookup's not-found error construction — emit the resource's own wording for every SAML-provider read/delete, not the generic manifest message.
Traces: iam-delete-saml-provider-arn-length-bounds#task#5.

Cause 5 of 5 — GetSAMLProvider omits SAMLKeyHashes entirely.
AWS: Smithy: GetSAMLProvider output declares SAMLKeyHashes targeting SAMLKeyHashListType, a list of SAMLKeyHashEntry "each of which pairs a SAML identity provider issuer with its key hashes". The recording returns it populated — one member carrying IssuerURL (the issuer from the submitted SAML metadata document) and KeyHashes (one hash per signing certificate in that document).
Emulator: the member is absent from the response.
Why: a client verifying which signing keys a provider trusts — the normal reason to call GetSAMLProvider after an Update — gets no answer at all and cannot distinguish "no keys" from "not reported".
Fix: the GetSAMLProvider serializer plus the SAML-provider state — derive and store the issuer/key-hash pairs when the metadata document is accepted, and emit SAMLKeyHashes on read.
Traces: saml-provider-assertion-encryption-mode-outside-enum-refused#task#5 (also saml-provider-context-key-source-key-length-limit#task#4).

## Evidence
Cause 1 — expected status 400 with $.ErrorResponse = {Error: {Type: Sender, Code: ValidationError, Message: "1 validation error detected: Value at 'addPrivateKey' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."}}; actual status 200 and no ErrorResponse.
Cause 2 — expected status 400, Error.Code 'InvalidInput', Message 'Invalid private key.'; actual status 409, Error.Code 'EntityAlreadyExists', Message 'Provider with name <name> already exists.'
Cause 3 — expected status 404 with Error.Code 'NoSuchEntity'; actual status 200 with a GetSAMLProviderResult body.
Cause 4 — 404/404, Message expected 'Provider with ARN <arn> could not be found', actual 'Manifest not found for arn <arn>'.
Cause 5 — 200/200, $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLKeyHashes expected {member: {IssuerURL: <issuer from the metadata document>, KeyHashes: {member: <certificate hash>}}}, actual absent.

## Steps to Reproduce
1. create-saml-provider-private-key-charset-cells step task#2 — CreateSAMLProvider with an AddPrivateKey containing a character outside privateKeyType's class; expect 400 ValidationError, observe 200.
2. Same fixture step task#3 — repeat the create; expect 400 InvalidInput 'Invalid private key.', observe 409 EntityAlreadyExists.
3. Same fixture step task#4 — GetSAMLProvider on the ARN; expect 404 NoSuchEntity, observe 200.
4. iam-delete-saml-provider-arn-length-bounds step task#5 — DeleteSAMLProvider on an absent provider and read Error.Message.
5. saml-provider-assertion-encryption-mode-outside-enum-refused step task#5 — GetSAMLProvider on a provider created from a signed metadata document and read SAMLKeyHashes.
