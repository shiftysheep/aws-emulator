Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: identitystore.create-user-address-formatted-over-max-length-rejected identitystore.create-user-address-locality-over-length-rejected identitystore.create-user-email-type-length-bounds-rejected identitystore.create-user-given-name-length-bounds identitystore.create-user-honorific-suffix-length-bounds-rejected identitystore.create-user-locale-over-max-length-rejected identitystore.create-user-middle-name-length-counts-characters identitystore.create-user-profile-url-length-bounds-rejected identitystore.create-user-role-value-over-max-length-rejected identitystore.create-user-user-type-over-length-rejected identitystore.create-user-website-over-max-length-rejected identitystore.create-user-birthdate-vertical-tab-rejected identitystore.create-user-honorific-prefix-length-bounds-rejected identitystore.create-user-nickname-outside-character-classes-rejected identitystore.create-user-title-control-character-rejected identitystore.list-groups-filter-value-pattern-whitespace identitystore.create-user-photos-at-most-three-entries identitystore.update-group-operations-count-bounds-rejected identitystore.is-member-in-groups-malformed-group-id-rejected identitystore.delete-user-id-over-length-rejected identitystore.create-group-membership-member-id-length-bounds-rejected identitystore.get-group-id-attribute-path-four-segments-rejected identitystore.update-group-attribute-path-length-bounds-rejected identitystore.update-identity-store-bare-vpc-id-rejected identitystore.create-user-extension-key-length-bounds
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore.create-user-address-formatted-over-max-length-rejected|run#23|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: identitystore.create-user-address-locality-over-length-rejected|run#9|AssertionError|assert got == want, (
Issue-Key: identitystore.create-user-email-type-length-bounds-rejected|run#12|AssertionError|assert got == (
Issue-Key: identitystore.create-user-given-name-length-bounds|run#14|AssertionError|assert (code, msg) == ("ValidationException", over), (
Issue-Key: identitystore.create-user-honorific-suffix-length-bounds-rejected|run#18|AssertionError|assert got == ("ValidationException", too_long), (
Issue-Key: identitystore.create-user-locale-over-max-length-rejected|run#20|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: identitystore.create-user-middle-name-length-counts-characters|run#13|AssertionError|assert (code, msg) == ("ValidationException", over), (
Issue-Key: identitystore.create-user-profile-url-length-bounds-rejected|run#12|AssertionError|assert got == ("ValidationException", msg), (
Issue-Key: identitystore.create-user-role-value-over-max-length-rejected|run#23|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: identitystore.create-user-user-type-over-length-rejected|run#14|AssertionError|assert got == expected, f"a {_TYPE_MAX + 1}-character UserType was refused with {got!r}, expected {expected!r}"
Issue-Key: identitystore.create-user-website-over-max-length-rejected|run#20|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: identitystore.create-user-birthdate-vertical-tab-rejected|run#18|AssertionError|assert (code, message) == expected, f"refusal was {(code, message)!r}, expected {expected!r}"
Issue-Key: identitystore.create-user-honorific-prefix-length-bounds-rejected|run#11|AssertionError|assert got == (
Issue-Key: identitystore.create-user-nickname-outside-character-classes-rejected|run#7|AssertionError|assert got == want, f"a NickName with U+2003 answered {got!r}, expected {want!r}"
Issue-Key: identitystore.create-user-title-control-character-rejected|run#13|AssertionError|assert got == expected, f"a Title holding BEL was refused with {got!r}, expected {expected!r}"
Issue-Key: identitystore.list-groups-filter-value-pattern-whitespace|run#18|AssertionError|assert (code, msg) == ("ValidationException", refused), (
Issue-Key: identitystore.create-user-photos-at-most-three-entries|run#15|AssertionError|assert (code, msg) == ("ValidationException", expected), (
Issue-Key: identitystore.update-group-operations-count-bounds-rejected|run#17|AssertionError|assert got == ("ValidationException", msg), (
Issue-Key: identitystore.is-member-in-groups-malformed-group-id-rejected|run#14|AssertionError|assert got == ("ValidationException", msg), (
Issue-Key: identitystore.delete-user-id-over-length-rejected|run#9|AssertionError|assert got == expected, f"a {len(over)}-character UserId was refused with {got!r}, expected {expected!r}"
Issue-Key: identitystore.create-group-membership-member-id-length-bounds-rejected|run#15|AssertionError|assert got == (
Issue-Key: identitystore.get-group-id-attribute-path-four-segments-rejected|run#16|AssertionError|assert semantic == ("ValidationException", f"The attribute {three} is not a unique attribute"), (
Issue-Key: identitystore.update-group-attribute-path-length-bounds-rejected|run#12|AssertionError|assert got == ("ValidationException", msg), (
Issue-Key: identitystore.update-identity-store-bare-vpc-id-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, but the request was accepted: {answer!r}")
Issue-Key: identitystore.create-user-extension-key-length-bounds|_refusal#15|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {out!r}")
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IdentityStore validation refusals diverge from AWS in message form, missing constraint checks and accepted invalid input (10 causes)

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUser

## Description
Ten distinct root causes in the Identity Store emulator's request validation, all grounded in failing behavioral checks of the `identitystore` service. Each cause below is independent and must be closed separately.

--- Cause 1 of 10: over-max-length refusals on user attribute strings use the generic constraint message instead of AWS's attribute-size message ---
AWS: Smithy `SensitiveStringType` (`@length min 1 max 1024`) backs Name.GivenName / Name.MiddleName / Name.HonorificSuffix, Locale, ProfileUrl, UserType, Website, Addresses[].Formatted, Addresses[].Locality, Emails[].Type and Roles[].Value. Recorded behavior: a value ONE character over the maximum is refused HTTP 400 `ValidationException` with the message `<attributePath>: The attribute value of <attributePath> is larger than max size <max>.` — fixed text `: The attribute value of `, ` is larger than max size `, trailing `.`; variable parts are the dotted attribute path (`name.givenName`, `addresses.formatted`, `addresses.locality`, `emails.type`, `roles.value`, `locale`, `profileUrl`, `userType`, `website`, `name.honorificSuffix`) and the modelled maximum. Note the path carries NO list index even for a list member (`emails.type`, not `emails.1.member.type`). The generic `N validation errors detected: Value at '<member>' failed to satisfy constraint: ...` form is what AWS uses for the MIN-length and pattern violations of the same members, so the two forms are not interchangeable.
Emulator: answers `ValidationException` with `1 validation error detected: Value at 'addresses.1.member.formatted' failed to satisfy constraint: Member must have length less than or equal to 1024` (and the same shape for every member above), i.e. the generic smithy constraint message with the indexed member path.
Why: a client matching on AWS's documented attribute-size message (or parsing the attribute path out of it to flag the offending field) sees an unrecognised message and an attribute path that names a synthetic list position instead of the attribute.
Fix: the shared request-validation layer of the identitystore crate that renders length violations for these members (CreateUser / UpdateUser input validation), which must emit the attribute-size form for a MAX-length violation and keep the generic form for MIN-length and pattern violations.
Traces: identitystore.create-user-address-formatted-over-max-length-rejected, identitystore.create-user-address-locality-over-length-rejected, identitystore.create-user-email-type-length-bounds-rejected, identitystore.create-user-given-name-length-bounds, identitystore.create-user-honorific-suffix-length-bounds-rejected, identitystore.create-user-locale-over-max-length-rejected, identitystore.create-user-middle-name-length-counts-characters, identitystore.create-user-profile-url-length-bounds-rejected, identitystore.create-user-role-value-over-max-length-rejected, identitystore.create-user-user-type-over-length-rejected, identitystore.create-user-website-over-max-length-rejected.

--- Cause 2 of 10: the enforced character-class pattern omits \p{Cf} ---
AWS: recorded behavior only — the model snapshot's `SensitiveStringType` pattern is `^[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+$`, but every recording of a pattern refusal on Birthdate, NickName, Title, Name.HonorificPrefix and ListGroups Filters[].AttributeValue quotes the pattern as `[\p{L}\p{M}\p{S}\p{N}\p{P}\p{Cf}\t\n\r \u00a0\u3000]+` — AWS additionally admits the Unicode format category \p{Cf}. The status (400) and code (`ValidationException`) agree; the pattern in the fixed text does not.
Emulator: emits the pattern WITHOUT `\p{Cf}` in the message, e.g. `1 validation error detected: Value at 'nickName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+`.
Why: beyond the message mismatch, the same pattern decides ACCEPTANCE: a value containing a format character (e.g. a zero-width joiner) that AWS stores is refused by the emulator.
Fix: the one pattern constant the identitystore crate validates these string members against (and the message it renders), so both the acceptance decision and the quoted pattern carry \p{Cf}.
Traces: identitystore.create-user-birthdate-vertical-tab-rejected, identitystore.create-user-honorific-prefix-length-bounds-rejected, identitystore.create-user-nickname-outside-character-classes-rejected, identitystore.create-user-title-control-character-rejected, identitystore.list-groups-filter-value-pattern-whitespace.

--- Cause 3 of 10: list-length violations render the value as "<N> items" instead of the list's contents ---
AWS: Smithy `Photos` `@length min 1 max 3`, `AttributeOperations` `@length min 1 max 100`. Recorded behavior: the refusal quotes the VALUE, rendered as the list of its members — `1 validation error detected: Value '[Photo(value=*** REDACTED ***, type=*** REDACTED ***, display=*** REDACTED ***, primary=true), ...]' at 'photos' failed to satisfy constraint: Member must have length less than or equal to 3` and, for UpdateGroup, `Value '[AttributeOperation(attributePath=..., attributeValue=...), ...]' at 'operations' failed ... less than or equal to 100`. The fixed text is `N validation error(s) detected: Value '` / `' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>`; the variable part is the rendered list (sensitive members shown as `*** REDACTED ***`).
Emulator: renders a COUNT instead of the value — `Value '4 items' at 'photos' ...` and `Value '101 items' at 'operations' ...`.
Why: a client that echoes or inspects the offending value from the message gets a count, and the redaction contract (which members AWS hides) is not exercised at all.
Fix: the validation message renderer for list-typed members in the identitystore crate (CreateUser Photos, UpdateGroup Operations).
Traces: identitystore.create-user-photos-at-most-three-entries, identitystore.update-group-operations-count-bounds-rejected.

--- Cause 4 of 10: a member-constraint violation inside a list renders only the offending elements, not the whole list ---
AWS: `IsMemberInGroups.GroupIds` is a list whose MEMBER carries length 1..100 and the ResourceId pattern. Recorded behavior: with a valid id and a malformed id in one request the refusal quotes the ENTIRE list — `1 validation error detected: Value '[a71a52c3-4fd8-4497-b3dc-100ea9c5f665, a71a52c3-4fd8-4497-b3dc-100ea9c5f66g]' at 'groupIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (arn:aws(-[a-z]{1,5}){0,3}:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}, Member must not be null]`. Fixed text is everything but the bracketed value; the value is the request's list as sent, in order.
Emulator: quotes only the failing element — `Value '[a71a52c3-4fd8-4497-b3dc-100ea9c5f66g]' at 'groupIds' ...`.
Why: the message no longer shows which request was rejected, and a client that diffs the quoted value against what it sent cannot match it.
Fix: the member-constraint message renderer for list members in the IsMemberInGroups input validation.
Traces: identitystore.is-member-in-groups-malformed-group-id-rejected.

--- Cause 5 of 10: only one of several violations of a single member is reported ---
AWS: `ResourceId` (`DeleteUser.UserId`) carries BOTH `@length min 1 max 100` and the ARN/UUID `@pattern`. Recorded behavior: a 101-character value that also fails the pattern is refused with `2 validation errors detected: Value '<value>' at 'userId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at 'userId' failed to satisfy constraint: Member must have length less than or equal to 100` — pattern violation FIRST, then length, joined by `; `, with the count in the prefix.
Emulator: reports a single violation — `1 validation error detected: Value '<value>' at 'userId' failed to satisfy constraint: Member must have length less than or equal to 100` — dropping the pattern violation and the count.
Why: a client that reads the violation list to tell the user what is wrong is told only half of it, and the `N validation errors detected` count is wrong.
Fix: the input validation for ResourceId-typed members, which must collect every violation of a member rather than short-circuit on the first.
Traces: identitystore.delete-user-id-over-length-rejected.

--- Cause 6 of 10: CreateGroupMembership does not validate MemberId.UserId, so a malformed member id answers ResourceNotFoundException ---
AWS: Smithy `MemberId$UserId` targets `ResourceId` (@length min 1 max 100, ARN/UUID @pattern). Recorded behavior: a 101-character UserId is refused HTTP 400 `ValidationException` with `2 validation errors detected: Value '<value>' at 'memberId.userId' failed to satisfy constraint: Member must satisfy regular expression pattern: <ResourceId pattern>; Value '<value>' at 'memberId.userId' failed to satisfy constraint: Member must have length less than or equal to 100`; an empty UserId is refused with the pattern violation and the min-length violation. Validation precedes resolution, so no lookup happens.
Emulator: skips validation and resolves the value, answering `ResourceNotFoundException` / `User with provided member ID not found` (the error class for a well-formed id that names no user).
Why: a client distinguishes a bad request (fix the input, do not retry) from a missing user (the member really is gone) by the error code; the emulator reports the second for the first.
Fix: CreateGroupMembership's input validation (the handler must apply the MemberId constraints before resolving the member).
Traces: identitystore.create-group-membership-member-id-length-bounds-rejected.

--- Cause 7 of 10: GetGroupId refuses a multi-segment AttributePath with an emulator-invented message and rule ---
AWS: Smithy `AttributePath` is `@length min 1 max 255` with pattern `^(?:\p{L}+:\p{L}+:\p{L}+(?:\.\p{L}+){0,3}|\p{L}+(?:\.\p{L}+){0,2})$`, which ADMITS `displayName.value.text`. Recorded behavior: such a path passes syntax and is refused on the resource's schema with HTTP 400 `ValidationException` and `The attribute <path> is not a unique attribute` — fixed text `The attribute ` / ` is not a unique attribute`, the variable part being the path from the request.
Emulator: answers `ValidationException` with `AlternateIdentifier.UniqueAttribute.AttributePath must be displayName for GetGroupId, got "displayName.value.text"` — a message AWS never produces, framed as a per-operation allow-list rather than as the uniqueness of the named attribute.
Why: a client matching AWS's message, or showing it to an operator, sees unrecognised text; and the rule reads as "only displayName is ever accepted" rather than "that attribute is not unique".
Fix: GetGroupId's AlternateIdentifier validation and the message it renders.
Traces: identitystore.get-group-id-attribute-path-four-segments-rejected.

--- Cause 8 of 10: UpdateGroup's unsupported-attribute-path refusal is worded the wrong way round ---
AWS: recorded behavior only — an in-bounds (<=255 character) AttributePath that names no group attribute is refused HTTP 400 `ValidationException` with `Invalid Attribute Path: <path> does not support in schema`; fixed text `Invalid Attribute Path: ` and ` does not support in schema`, the variable part being the path from the request.
Emulator: answers `ValidationException` with `Updates for AttributePath: <path> is not supported`.
Why: the status and code are right but the message is a different sentence, so a client matching on AWS's wording does not recognise it.
Fix: the UpdateGroup attribute-path validation message.
Traces: identitystore.update-group-attribute-path-length-bounds-rejected.

--- Cause 9 of 10: UpdateIdentityStore accepts a bare VPC id in NetworkConfiguration.ApiRestrictSourceVpcs ---
AWS: recorded behavior only — entries of `ApiRestrictSourceVpcs` are VPC ARNs; a bare id such as `vpc-0a1b2c3d` is refused HTTP 400 `ValidationException` with `1 validation error detected: Value '[<ids as sent>]' at 'networkConfiguration.apiRestrictSourceVpcs' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:ec2:[a-z]{2,4}(-[a-z]{1,10}){1,3}-[0-9]{1,2}:[0-9]{12}:vpc/vpc-([0-9a-f]){8}(([0-9a-f]){9})?, Member must not be null]`, and the store's description is left untouched. The ARN form of the same id passes validation (it is then refused only when the store does not exist).
Emulator: answers HTTP 200 and accepts the configuration (`{"IdentityStoreId": "...", "IdentityStoreArn": "..."}`).
Why: an invalid network restriction is stored and reported back by DescribeIdentityStore, so a client believes it restricted API access to a VPC that was never a valid value.
Fix: UpdateIdentityStore's input validation for NetworkConfiguration.ApiRestrictSourceVpcs members.
Traces: identitystore.update-identity-store-bare-vpc-id-rejected.

--- Cause 10 of 10: CreateUser does not validate the Extensions map KEYS ---
AWS: Smithy `Extensions` is a map (@length 1..10) whose key targets `ExtensionName` with `@length min 1 max 50` and `@pattern ^aws:identitystore:[a-z]{1,20}$`. Recorded behavior: a 51-character key is refused HTTP 400 `ValidationException` with `1 validation error detected: Value '{<key>={<entries>}}' at 'extensions' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 50, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: aws:identitystore:[a-z]{1,20}]`, and an empty key is refused with the same message over the empty-key rendering; neither request creates a user.
Emulator: answers HTTP 200 and creates the user (`{"IdentityStoreId":"d-...","UserId":"...","UserArn":"...","Revision":"1"}`) for the 51-character key.
Why: a user is persisted carrying an extension under a name no AWS request could have stored, and the user name is consumed, so a client's retry with a corrected key hits a name conflict. Related but NOT the same as the open issue 20261126T182946Z-identitystore-createuser-validation.md, which is about an in-pattern key AWS documents as unsupported; this cause is the total absence of the modelled key length/pattern check.
Fix: CreateUser's input validation for the Extensions map keys (services/service-com-amazonaws-identitystore-awsidentitystore/src/ops/create_user.rs, which today stores `input.extensions` unexamined).
Traces: identitystore.create-user-extension-key-length-bounds.

## Evidence
Replay output, cause by cause (expected = AWS as recorded by the check, actual = emulator):

Cause 1 — identitystore.create-user-address-formatted-over-max-length-rejected:
  expected ('ValidationException', 'addresses.formatted: The attribute value of addresses.formatted is larger than max size 1024.')
  actual   ('ValidationException', "1 validation error detected: Value at 'addresses.1.member.formatted' failed to satisfy constraint: Member must have length less than or equal to 1024")
  same divergence for addresses.locality, emails.type, name.givenName, name.honorificSuffix, name.middleName, locale, profileUrl, roles.value, userType, website.

Cause 2 — identitystore.create-user-nickname-outside-character-classes-rejected:
  expected pattern `[\p{L}\p{M}\p{S}\p{N}\p{P}\p{Cf}\t\n\r \u00a0\u3000]+`
  actual   pattern `[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+`
  identical omission on birthdate, title, name.honorificPrefix and filters.1.member.attributeValue.

Cause 3 — identitystore.create-user-photos-at-most-three-entries:
  expected "1 validation error detected: Value '[Photo(value=*** REDACTED ***, type=*** REDACTED ***, display=*** REDACTED ***, primary=true), ... ]' at 'photos' failed to satisfy constraint: Member must have length less than or equal to 3"
  actual   "1 validation error detected: Value '4 items' at 'photos' failed to satisfy constraint: Member must have length less than or equal to 3"
  identitystore.update-group-operations-count-bounds-rejected: actual "Value '101 items' at 'operations' ...", expected the rendered operation list.

Cause 4 — identitystore.is-member-in-groups-malformed-group-id-rejected:
  expected Value '[a71a52c3-4fd8-4497-b3dc-100ea9c5f665, a71a52c3-4fd8-4497-b3dc-100ea9c5f66g]' at 'groupIds'
  actual   Value '[a71a52c3-4fd8-4497-b3dc-100ea9c5f66g]' at 'groupIds'

Cause 5 — identitystore.delete-user-id-over-length-rejected:
  expected '2 validation errors detected: ... must satisfy regular expression pattern: (arn:aws(-[a-z]{1,5}){0,3}:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-...; ... must have length less than or equal to 100'
  actual   '1 validation error detected: ... must have length less than or equal to 100'

Cause 6 — identitystore.create-group-membership-member-id-length-bounds-rejected:
  expected ('ValidationException', '2 validation errors detected: ...pattern...; ...length less than or equal to 100')
  actual   ('ResourceNotFoundException', 'User with provided member ID not found')

Cause 7 — identitystore.get-group-id-attribute-path-four-segments-rejected:
  expected ('ValidationException', 'The attribute displayName.value.text is not a unique attribute')
  actual   ('ValidationException', 'AlternateIdentifier.UniqueAttribute.AttributePath must be displayName for GetGroupId, got "displayName.value.text"')

Cause 8 — identitystore.update-group-attribute-path-length-bounds-rejected:
  expected ('ValidationException', 'Invalid Attribute Path: <255-letter path> does not support in schema')
  actual   ('ValidationException', 'Updates for AttributePath: <255-letter path> is not supported')

Cause 9 — identitystore.update-identity-store-bare-vpc-id-rejected:
  expected a ValidationException naming the apiRestrictSourceVpcs member constraints
  actual   HTTP 200, {'IdentityStoreId': 'd-1f03928852', 'IdentityStoreArn': 'arn:aws:identitystore::000000000000:identitystore/d-1f03928852'}

Cause 10 — identitystore.create-user-extension-key-length-bounds:
  expected a ValidationException naming the Extensions map-key constraints
  actual   HTTP 200, {'IdentityStoreId': 'd-3ee5c39f6b', 'UserId': '5776a8f2-e5db-4496-aebf-d7b1e45fed8f', 'UserArn': 'arn:aws:identitystore:::user/5776a8f2-e5db-4496-aebf-d7b1e45fed8f', 'Revision': '1'}

Smithy consulted: smithy_query(shape="SensitiveStringType,ResourceId,Photos,AttributeOperations,Extensions,MemberId,AttributePath") on services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json — SensitiveStringType length 1..1024 pattern without \p{Cf}; ResourceId length 1..100 + ARN/UUID pattern; Photos length 1..3; AttributeOperations length 1..100; Extensions key ExtensionName length 1..50 pattern ^aws:identitystore:[a-z]{1,20}$; MemberId$UserId -> ResourceId; AttributePath length 1..255 with the segment pattern that admits displayName.value.text.

## Steps to Reproduce
Boot the emulator, create an Identity Center instance with sso-admin CreateInstance and wait for ACTIVE to get an IdentityStoreId (or use the seeded store), then issue each call with X-Amz-Target: AWSIdentityStore.<Operation> (application/x-amz-json-1.1):
1. Cause 1: CreateUser with Name.GivenName of 1025 characters -> expect 400 ValidationException 'name.givenName: The attribute value of name.givenName is larger than max size 1024.'; repeat with Addresses[0].Formatted, Addresses[0].Locality, Emails[0].Type, Name.MiddleName, Name.HonorificSuffix, Locale, ProfileUrl, Roles[0].Value, UserType, Website.
2. Cause 2: CreateUser with NickName containing U+2003 (or Birthdate with a vertical tab, Title with BEL, empty Name.HonorificPrefix, ListGroups Filters[0].AttributeValue with a vertical tab) -> the quoted pattern must contain \p{Cf}.
3. Cause 3: CreateUser with four Photos -> the message must quote the rendered Photo list, not '4 items'; UpdateGroup with 101 Operations -> must quote the rendered operation list, not '101 items'.
4. Cause 4: IsMemberInGroups with GroupIds = [<valid uuid>, <uuid with a trailing 'g'>] -> the quoted value must be the whole two-element list.
5. Cause 5: DeleteUser with a 101-character UserId that is also off the ResourceId pattern -> expect '2 validation errors detected: ...pattern...; ...length...'.
6. Cause 6: CreateGroupMembership with MemberId={"UserId": "a"*101} on an existing group -> expect 400 ValidationException, not ResourceNotFoundException.
7. Cause 7: GetGroupId with AlternateIdentifier.UniqueAttribute.AttributePath='displayName.value.text' -> expect 'The attribute displayName.value.text is not a unique attribute'.
8. Cause 8: UpdateGroup with a 255-letter AttributePath that names no group attribute -> expect 'Invalid Attribute Path: <path> does not support in schema'.
9. Cause 9: UpdateIdentityStore with NetworkConfiguration={"VpceAccessRequired": false, "ApiRestrictSourceVpcs": ["vpc-0a1b2c3d"]} -> expect 400 ValidationException and an unchanged DescribeIdentityStore; the emulator answers 200.
10. Cause 10: CreateUser with Extensions={"aws:identitystore:" + "z"*33: {"employeeNumber":"40917"}} (a 51-character key) -> expect 400 ValidationException naming the map-key constraints; the emulator answers 200 and creates the user.
