Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-credential-provider-pool-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-credential-provider-pool-lifecycle credentialbroker-control-pool-name-length-and-charset-bounds credentialbroker-control-api-key-provider-bounds-and-ready credentialbroker-control-pool-tag-and-page-size-limits credentialbroker-control-pool-untag-key-length-bound credentialbroker-control-provider-names-type-and-pool-updates credentialbroker-control-pool-rename-and-tag-lifecycle credentialbroker-control-pool-tag-lifecycle
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|CreateCredentialProviderPool|4xx->4xx|$.message
Issue-Key: credentialbroker-control|DeleteCredentialProvider|4xx->4xx|$.message
Issue-Key: credentialbroker-control|CreateCredentialProvider|4xx->4xx|$.message
Issue-Key: credentialbroker-control|TagResource|4xx->4xx|$.message
Issue-Key: credentialbroker-control|UntagResource|4xx->4xx|$.message
Issue-Key: credentialbroker-control|ListCredentialProviderPools|4xx->4xx|$.message
Issue-Key: credentialbroker-control|ListCredentialProviders|4xx->4xx|$.message
Issue-Key: credentialbroker-control|CreateCredentialProviderPool|4xx->4xx|$.resourceId
Issue-Key: credentialbroker-control|CreateCredentialProviderPool|4xx->4xx|$.resourceType
Issue-Key: credentialbroker-control|CreateCredentialProvider|4xx->4xx|$.resourceId
Issue-Key: credentialbroker-control|CreateCredentialProvider|4xx->4xx|$.resourceType
Issue-Key: credentialbroker-control|GetCredentialProviderPool|4xx->4xx|$.message
Issue-Key: credentialbroker-control|GetCredentialProviderPool|4xx->4xx|$.resourceId
Issue-Key: credentialbroker-control|GetCredentialProviderPool|4xx->4xx|$.resourceType
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# credentialbroker-control: refusal bodies diverge — validation messages echo the rejected value and anchor the pattern, conflict and not-found texts are emulator-authored

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCredentialProviderPool, CreateCredentialProvider, DeleteCredentialProvider, TagResource, UntagResource, ListCredentialProviderPools, ListCredentialProviders, GetCredentialProviderPool

## Description
TEN net-new root causes in the refusal bodies of the CredentialBroker Control emulator (sdkId 'CredentialBroker Control', AWSTesseraControlPlane, restJson1), all found replaying the wire corpus simparity-wire-aws-v1. In every one of them the HTTP status and the error code are already correct; what diverges is the message text (and, in causes 8-10, two response members AWS does not populate). All TEN causes must be closed before this issue is submitted.

Note: the open BEHAVIORAL issue 20261217T110308Z-credentialbroker-control-8-net-new-causes-every-shared.md describes the same family of wording defects from the behavioral suite; it carries no wire replay keys, so the fixture/step bindings below are net-new and must be re-replayed here.

=== Cause 1 of 10: string @length/@pattern refusals interpolate the rejected value and report the ANCHORED regex (CreateCredentialProviderPool.name) ===
AWS: Smithy: CreateCredentialProviderPool.name -> PoolName, @required, @length 1..128, @pattern ^[a-zA-Z0-9_.-]{1,128}$; service-common error ValidationException (httpError 400, message @required, reason @required -> ValidationExceptionReason, INVALID_FIELD_VALUE = "A single field's value violates a format/length/pattern rule"). Recorded behavior: HTTP 400, code ValidationException, message "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]{1,128}". Fixed text: the "<N> validation error(s) detected: " prefix, the clause form "Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" and the "; " join. Variable parts: N, the member path taken from the request, and the pattern as DECLARED MINUS its ^ and $ anchors. AWS does NOT quote the offending value for this member.
Emulator: "1 validation error detected: Value '<the whole rejected name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_.-]{1,128}$" — it interpolates the rejected value into the clause and prints the anchored pattern.
Why: a client that surfaces the refusal shows a sentence AWS never emits, bloated with the rejected input; a client that copies the reported pattern into its own pre-validation gets an anchored expression that is not what AWS publishes, so its local validation and the service's disagree.
Fix: the shared constraint-violation message renderer this service uses for @length/@pattern refusals (the framework refusal path / EmulatedService::override_refusal), not the CreateCredentialProviderPool handler.
Traces: credentialbroker-control-credential-provider-pool-lifecycle#task#6 (cluster also covers credentialbroker-control-pool-name-length-and-charset-bounds#task#1 and #task#2).

=== Cause 2 of 10: the same renderer defect on a multi-violation identifier refusal (DeleteCredentialProvider.credentialProviderIdentifier) ===
AWS: Smithy: DeleteCredentialProvider.credentialProviderIdentifier -> CredentialProviderIdentifier, @required, @length 1..256, @pattern ^(arn:aws(?:-cn|-us-gov)?:credentialbroker:[a-z0-9-]+:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}|[a-z0-9]{1,64})$; ValidationException 400. Recorded behavior: both violations are reported in ONE message: "2 validation errors detected: Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256; Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws(?:-cn|-us-gov)?:credentialbroker:[a-z0-9-]+:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}|[a-z0-9]{1,64})" — again no quoted value and an UNanchored pattern; the variable parts are the member path, the declared bound and the declared pattern.
Emulator: each clause becomes "Value '<the full over-long identifier>' at 'credentialProviderIdentifier' failed to satisfy ..." and the pattern keeps its ^ and $.
Why: same as cause 1, and the message grows by twice the rejected input, so a log line or a CLI error becomes unreadable.
Fix: same shared renderer as cause 1 (it is the value-interpolation and anchor-stripping behavior, not a per-operation fix).
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#8 (cluster also covers #task#9).

=== Cause 3 of 10: a map-VALUE constraint refusal is rendered as a per-key member path instead of AWS's map-value clause (CreateCredentialProvider.tags) ===
AWS: Smithy: TagMap @length 0..50, key TagKey @length 1..128, value TagValue @length 0..256; ValidationException 400. Recorded behavior for a tag value longer than 256 characters: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must not be null]". Fixed text: the clause names the MAP member ('tags'), says "Map value must satisfy constraint: " and lists the value shape's whole constraint set in brackets. Variable parts: the map member path and the declared bounds.
Emulator: "1 validation error detected: Value '<the 257-character tag value>' at 'tags.sim2real' failed to satisfy constraint: Member must have length less than or equal to 256" — it names the individual key in the member path, quotes the value, and reports only the single bound it checked instead of the map-value constraint list.
Why: a client that parses the member path out of the message sees a path ('tags.<key>') AWS never produces, and a client that reads the bracketed constraint list to learn the full rule for tag values gets nothing.
Fix: the map-member branch of the shared constraint-violation renderer (same component as causes 1-2).
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#3.

=== Cause 4 of 10: collection-size refusals quote a synthesized count (TagResource.tags, 50-entry bound) ===
AWS: Smithy: TagResource.tags -> TagMap, @required, @length 1..50; ValidationException 400. Recorded behavior for 51 entries: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50" — no value is quoted for a collection.
Emulator: "1 validation error detected: Value '51 entries' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50" — it invents the phrase "51 entries" and puts it in the quoted-value slot.
Why: the quoted segment is emulator-authored prose that appears in no AWS message, so text matching and user-facing display both diverge.
Fix: the collection branch of the shared constraint-violation renderer: a size violation reports no value.
Traces: credentialbroker-control-pool-tag-and-page-size-limits#task#3.

=== Cause 5 of 10: the same synthesized count on a list-size refusal (UntagResource.tagKeys) ===
AWS: Smithy: UntagResource.tagKeys -> TagKeyList, @required, @length 1..50; ValidationException 400. Recorded behavior for 51 keys: "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50".
Emulator: "1 validation error detected: Value '51 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50" — "51 items" (note: a different invented noun than the map's "entries", so the defect is not even internally consistent).
Why: as cause 4.
Fix: as cause 4.
Traces: credentialbroker-control-pool-tag-and-page-size-limits#task#8 (cluster also covers #task#9 and credentialbroker-control-pool-untag-key-length-bound#task#4).

=== Cause 6 of 10: integer @range refusals quote the rejected number (ListCredentialProviderPools.maxResults) ===
AWS: Smithy: ListCredentialProviderPools.maxResults -> Integer, @range min 1 max 20 (pageSize of the paginated trait); ValidationException 400. Recorded behavior for 21: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20" — the clause names the member and the declared bound only.
Emulator: "1 validation error detected: Value '21' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20".
Why: as cause 1 — the quoted-value segment is not part of AWS's template for this member.
Fix: the numeric-range branch of the shared constraint-violation renderer.
Traces: credentialbroker-control-pool-tag-and-page-size-limits#task#14 (cluster also covers #task#15, #task#16, #task#18).

=== Cause 7 of 10: the same @range rendering on ListCredentialProviders.maxResults ===
AWS: Smithy: ListCredentialProviders.maxResults -> Integer, @range min 1 max 20; ValidationException 400. Recorded message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20".
Emulator: the same "Value '21' at 'maxResults' ..." form as cause 6, so the defect reaches the provider-list path too and must be re-replayed on both operations.
Why: as cause 6.
Fix: as cause 6.
Traces: credentialbroker-control-pool-tag-and-page-size-limits#task#20 (cluster also covers #task#21).

=== Cause 8 of 10: the pool name-conflict message is emulator-authored and the 409 body carries resourceId/resourceType AWS leaves unset ===
AWS: Smithy: CreateCredentialProviderPool errors ConflictException (httpError 409) with message @required and reason @required -> ConflictExceptionReason (RESOURCE_ALREADY_EXISTS = "A resource with the requested name already exists in the same scope"); resourceId/resourceType are OPTIONAL members documented as present only "when the service attributes the conflict to a single resource". PoolName is documented "Must be unique among the pools that currently exist in your account". Recorded behavior: HTTP 409, code ConflictException, message "CredentialProviderPool with name [<name>] already exists" with resourceId and resourceType ABSENT. Fixed text: "CredentialProviderPool with name [" ... "] already exists"; the only variable part is <name>, copied from the request's name member and wrapped in square brackets.
Emulator: message "A credential provider pool named <name> already exists in account <account-id>." — reworded, no bracket form, and it appends an account id AWS does not mention — and the body additionally sets resourceId (the colliding pool's id) and resourceType ('credentialproviderpool').
Why: a client that greps or displays the refusal text, or that parses the bracketed resource name out of it, gets a sentence AWS never emits; a client that branches on the presence of resourceId concludes the conflict is attributed to a resource when AWS attributes it to a name.
Fix: the shared refusal module's pool-name-taken refusal (its message and the two optional members it populates), not the handler.
Traces: credentialbroker-control-credential-provider-pool-lifecycle#task#5.

=== Cause 9 of 10: the provider name-conflict message is emulator-authored, with the same extra members ===
AWS: Smithy: CreateCredentialProvider errors ConflictException (409); ProviderName is documented "Must be unique among the providers that currently exist in the same pool". Recorded behavior: HTTP 409, code ConflictException, message "Credential provider [<name>] in pool [<poolId>] already exists", resourceId/resourceType absent. Fixed text: "Credential provider [" ... "] in pool [" ... "] already exists"; variable parts are <name> from the request and <poolId>, the id of the pool the duplicate was requested in.
Emulator: "A credential provider named <name> already exists in credential provider pool <poolId>." plus resourceId = the colliding provider id and resourceType = 'credentialprovider'.
Why: as cause 8; additionally a client cannot tell the pool-scope conflict from the account-scope one by text, because both were rewritten into the same house style.
Fix: the shared refusal module's provider-name-taken refusal.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#8.

=== Cause 10 of 10: the pool not-found message is emulator-authored, with the same extra members ===
AWS: Smithy: GetCredentialProviderPool errors ResourceNotFoundException (httpError 404), message @required, resourceId documented "echoed from the request" and resourceType "when present"; DeleteCredentialProviderPool is documented "Poll GetCredentialProviderPool until it returns a resource-not-found error to observe that deletion has finished". Recorded behavior: HTTP 404, code ResourceNotFoundException, message "CredentialProviderPool [<poolId>] not found" with resourceId and resourceType ABSENT on this path. Fixed text: "CredentialProviderPool [" ... "] not found"; the variable part is the identifier exactly as the request spelled it.
Emulator: "No credential provider pool with identifier <poolId> exists in account <account-id>.", plus resourceId = <poolId> and resourceType = 'credentialproviderpool'.
Why: the not-found read is the documented way to observe an asynchronous delete completing, so this message is on the hot path of every delete-and-wait client; it must be AWS's sentence.
Fix: the shared refusal module's pool-not-found refusal. Its sibling provider-not-found refusal ("CredentialProvider [<providerId>] not found in pool [<poolId>]") is expected by the corpus on the provider path and should be corrected in the same change.
Traces: credentialbroker-control-credential-provider-pool-lifecycle#task#8 (cluster also covers credentialbroker-control-pool-rename-and-tag-lifecycle#task#14, credentialbroker-control-pool-tag-and-page-size-limits#task#23, credentialbroker-control-pool-tag-lifecycle#task#12, credentialbroker-control-pool-untag-key-length-bound#task#9).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 9 fixtures replayed, 131 steps, score 23.7%). Status and error code matched in all ten clusters; the diffs below are the message and body members.

Cause 1 — credentialbroker-control-credential-provider-pool-lifecycle#task#6, CreateCredentialProviderPool, 400/400:
  expected $.message: "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]{1,128}"
  actual   $.message: "1 validation error detected: Value '<rejected name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_.-]{1,128}$"
  (differences: the value is interpolated; the pattern is reported with its ^ and $ anchors)

Cause 2 — credentialbroker-control-api-key-provider-bounds-and-ready#task#8, DeleteCredentialProvider, 400/400:
  expected $.message: "2 validation errors detected: Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256; Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws(?:-cn|-us-gov)?:credentialbroker:[a-z0-9-]+:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}|[a-z0-9]{1,64})"
  actual   $.message: same two clauses, each prefixed with "Value '<the full 257-byte identifier>' ", and the pattern anchored

Cause 3 — credentialbroker-control-api-key-provider-bounds-and-ready#task#3, CreateCredentialProvider, 400/400:
  expected $.message: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must not be null]"
  actual   $.message: "1 validation error detected: Value '<257-byte tag value>' at 'tags.<key>' failed to satisfy constraint: Member must have length less than or equal to 256"

Cause 4 — credentialbroker-control-pool-tag-and-page-size-limits#task#3, TagResource, 400/400:
  expected $.message: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50"
  actual   $.message: "1 validation error detected: Value '51 entries' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50"

Cause 5 — credentialbroker-control-pool-tag-and-page-size-limits#task#8, UntagResource, 400/400:
  expected $.message: "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50"
  actual   $.message: "1 validation error detected: Value '51 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50"

Cause 6 — credentialbroker-control-pool-tag-and-page-size-limits#task#14, ListCredentialProviderPools, 400/400:
  expected $.message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20"
  actual   $.message: "1 validation error detected: Value '21' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20"

Cause 7 — credentialbroker-control-pool-tag-and-page-size-limits#task#20, ListCredentialProviders, 400/400: identical diff to cause 6 on the provider-list path.

Cause 8 — credentialbroker-control-credential-provider-pool-lifecycle#task#5, CreateCredentialProviderPool, 409/409:
  $.message: expected 'CredentialProviderPool with name [<name>] already exists', got 'A credential provider pool named <name> already exists in account <account-id>.'
  $.resourceId: expected absent, got the colliding pool id
  $.resourceType: expected absent, got 'credentialproviderpool'

Cause 9 — credentialbroker-control-provider-names-type-and-pool-updates#task#8, CreateCredentialProvider, 409/409:
  $.message: expected 'Credential provider [<name>] in pool [<poolId>] already exists', got 'A credential provider named <name> already exists in credential provider pool <poolId>.'
  $.resourceId: expected absent, got the colliding provider id
  $.resourceType: expected absent, got 'credentialprovider'

Cause 10 — credentialbroker-control-credential-provider-pool-lifecycle#task#8, GetCredentialProviderPool, 404/404:
  $.message: expected 'CredentialProviderPool [<poolId>] not found', got 'No credential provider pool with identifier <poolId> exists in account <account-id>.'
  $.resourceId: expected absent, got <poolId>
  $.resourceType: expected absent, got 'credentialproviderpool'
  (this cluster recurs in five fixtures, so it is the single most frequently hit refusal in the corpus)

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect the refusal bodies:
1. Cause 1 — fixture credentialbroker-control-credential-provider-pool-lifecycle, step task#6: POST /CreateCredentialProviderPool with a name containing a space; read $.message.
2. Cause 2 — fixture credentialbroker-control-api-key-provider-bounds-and-ready, step task#8: POST /DeleteCredentialProvider with a 257-character credentialProviderIdentifier; read $.message (two clauses).
3. Cause 3 — same fixture, step task#3: POST /CreateCredentialProvider with a tags entry whose value is 257 characters; read $.message.
4. Cause 4 — fixture credentialbroker-control-pool-tag-and-page-size-limits, step task#3: POST /TagResource with 51 tag entries.
5. Cause 5 — same fixture, step task#8: POST /UntagResource with 51 tagKeys.
6. Cause 6 — same fixture, step task#14: POST /ListCredentialProviderPools with maxResults=21.
7. Cause 7 — same fixture, step task#20: POST /ListCredentialProviders with maxResults=21.
8. Cause 8 — fixture credentialbroker-control-credential-provider-pool-lifecycle, step task#5: create a pool, then create another with the same name; read $.message, $.resourceId, $.resourceType of the 409.
9. Cause 9 — fixture credentialbroker-control-provider-names-type-and-pool-updates, step task#8: create an API_KEY provider, then another with the same name in the same pool; read the 409 body.
10. Cause 10 — fixture credentialbroker-control-credential-provider-pool-lifecycle, step task#8: delete a pool, then POST /GetCredentialProviderPool for it; read the 404 body.
