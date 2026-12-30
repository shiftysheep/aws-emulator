Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.list-profile-objects-for-an-unminted-profile-id-rejected customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.list-profile-objects-for-an-unminted-profile-id-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected|_unique_keys#11|AssertionError|assert isinstance(key, str) and _OBJECT_KEY.fullmatch(key), (
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 8401ce031e60b4b812f646b5143698282e148bf0

# customer-profiles: 2 net-new causes — ListProfileObjects answers an unminted ProfileId with 200 and an empty Items list instead of ResourceNotFoundException, and the minted ProfileObjectUniqueKey is 64 hex characters instead of AWS's base64 key

> _Note: this issue was identified against the code base at commit `8401ce031e60b4b812f646b5143698282e148bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileObjects

## Description
Two distinct root causes in the Customer Profiles profile-object plane.

Cause 1 of 2: ListProfileObjects does not resolve ProfileId against the domain and answers an id the domain never minted with an empty page.
AWS: Smithy: ListProfileObjects (POST /domains/{DomainName}/profiles/objects) has a required ProfileId member targeting `uuid` with pattern ^[a-f0-9]{32}$, and models ResourceNotFoundException, errorKind client, httpError 404, documented as "The requested resource does not exist, or access was denied." A well-formed id that the domain never minted is such a resource: AWS refuses with HTTP 404, error code `ResourceNotFoundException` and the message "Profile <ProfileId> is not found" — the fixed text is "Profile " ... " is not found" and the variable part is the ProfileId taken verbatim from the request. The same request for the domain's own profile lists that profile's objects.
Emulator: the request is accepted with HTTP 200 and `{'Items': []}`, i.e. a nonexistent profile is indistinguishable from a profile that holds no objects.
Why: a client cannot tell "this profile does not exist (bad id, wrong domain, already deleted)" from "this profile has no objects of this type", so dangling ids are silently tolerated and the negative class cannot be handled.
Fix: the ListProfileObjects handler's lookup/validation — resolve ProfileId in the addressed domain before listing and refuse with ResourceNotFoundException (404, "Profile <id> is not found") when it was never minted there.
Traces: customer-profiles.list-profile-objects-for-an-unminted-profile-id-rejected.

Cause 2 of 2: the ProfileObjectUniqueKey minted for an accepted batch entry has the wrong form.
AWS: Smithy: BatchPutProfileObjectResponse.Successful entries (and PutProfileObject's ProfileObjectUniqueKey, target string1To255) carry the service-minted unique key of the stored object. Recorded behavior only: AWS mints that key as the base64 encoding of a 32-byte value — 44 characters, 43 from the base64 alphabet [A-Za-z0-9+/] followed by a single '=' pad. The value itself is per-object and is not a requirement; its FORM is, because clients round-trip the key into ListProfileObjects/GetProfileObject and size their storage from it.
Emulator: the key minted for an accepted entry is 64 characters drawn only from lowercase letters and digits (a hex digest), i.e. neither the length nor the alphabet/pad of the AWS key.
Why: a client that validates, truncates at AWS's width, or otherwise parses the unique key it was handed rejects or mangles the emulator's key; a client comparing keys minted across both also diverges.
Fix: the key minting used by BatchPutProfileObject (and the shared profile-object key mint behind PutProfileObject) — emit base64 of the 32-byte object key rather than a hex digest.
Traces: customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected. Note that this check fails at its first key-shape assertion, so the per-item refusal assertions it makes after that point (mixed Successful/Failed answers for a missing unique/profile key and for malformed JSON) are not yet exercised and may reveal further divergence once the key form is fixed.

## Evidence
Cause 1 — expected: cp.list_profile_objects(DomainName=<domain>, ObjectTypeName='ParcelScan', ProfileId=<random 32-hex id the domain never minted>) is refused with ('ResourceNotFoundException', 'Profile <that id> is not found'). Actual: `AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Items': []}`.

Cause 2 — expected: each entry in BatchPutProfileObject's `Successful` list carries a ProfileObjectUniqueKey matching [A-Za-z0-9+/]{43}= (base64 of 32 bytes, 44 chars). Actual: `AssertionError: entry 't-a' was accepted with a unique key of shape 64 chars of ['digit', 'lower']`.

## Steps to Reproduce
Cause 1:
1. cp.create_domain(DomainName=<domain>, DefaultExpirationDays=7); cp.put_profile_object_type(DomainName=<domain>, ObjectTypeName='ParcelScan', AllowProfileCreation=False, Fields={'acct': {...'_profile.AccountNumber'}, 'scan': {...}}, Keys={'scanRef': [{'StandardIdentifiers': ['UNIQUE'], 'FieldNames': ['scan']}], '_account': [{'StandardIdentifiers': ['PROFILE'], 'FieldNames': ['acct']}]}).
2. cp.create_profile(DomainName=<domain>, AccountNumber=<acct>) and cp.put_profile_object(DomainName=<domain>, ObjectTypeName='ParcelScan', Object=json) — the object lists for that profile.
3. cp.list_profile_objects(DomainName=<domain>, ObjectTypeName='ParcelScan', ProfileId=uuid.uuid4().hex): the emulator answers 200 with Items=[]; AWS answers 404 ResourceNotFoundException 'Profile <id> is not found'.

Cause 2:
1. cp.create_domain(...); cp.put_profile_object_type(DomainName=<domain>, ObjectTypeName='ServiceTicket', with a UNIQUE key on ticketNo and a PROFILE key on memberNo).
2. cp.batch_put_profile_object(DomainName=<domain>, ObjectTypeName='ServiceTicket', Items=[{'ObjectTypeName':'ServiceTicket','Object':<well-formed ticket json>,'Id':'t-a'}, ...]) and inspect Successful[].ProfileObjectUniqueKey: it is a 64-character lowercase-hex string instead of a 44-character base64 key.
