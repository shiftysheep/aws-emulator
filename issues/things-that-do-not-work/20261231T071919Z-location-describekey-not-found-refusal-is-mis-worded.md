Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: location.deleted-unused-key-is-no-longer-described-or-listed
Issue-Shape-Id: com.amazonaws.location#LocationService
Issue-Key: location.deleted-unused-key-is-no-longer-described-or-listed|_assert_absent#8|AssertionError|assert (response["Error"]["Code"], response["Error"]["Message"]) == (
Issue-Finder-Service: com.amazonaws.location#LocationService
Issue-Trace-Services: com.amazonaws.location#LocationService
Issue-Commit: ff02a8a59dbd202e36a4e98ec8bf3223dd047b1d

# location DescribeKey not-found refusal is mis-worded: 'API key not found: <KeyName>.' instead of AWS's 'Api key not found: <KeyName>.'

> _Note: this issue was identified against the code base at commit `ff02a8a59dbd202e36a4e98ec8bf3223dd047b1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeKey

## Description
One net-new root cause in the location crate's API-key read path.

Cause 1 of 1: the ResourceNotFoundException message DescribeKey states for a KeyName no API key is stored under spells the resource name 'API key' where Amazon Location words it 'Api key'.

AWS: Smithy: DescribeKey GET /metadata/v0/keys/{KeyName} (hostPrefix cp.metadata.), input member KeyName (ResourceName, @httpLabel, required, @length 1..100, @pattern ^[-._\w]+$); error ResourceNotFoundException with errorKind client and httpError 404, documented as 'The resource that you've entered was not found in your AWS account.' For an API key name the account holds no key under, AWS answers HTTP 404, Error Code 'ResourceNotFoundException' and the message 'Api key not found: <KeyName>.' — the fixed text is 'Api key not found: ' in exactly that casing ('Api', not 'API'), the only variable part is the KeyName taken verbatim from the request's URI label, and the sentence ends with a period. (Message wording itself is recorded behavior; the status and error code are modelled.) The key in question is one DeleteKey had already removed, so the name resolves to no stored resource.

Emulator: the status (404) and the error code ('ResourceNotFoundException') are correct, but the message is 'API key not found: <KeyName>.' — the fixed text is spelled 'API key' rather than 'Api key'. The sentence is composed by crate::state::resource_not_found(API_KEY_RESOURCE, &input.key_name), and the API_KEY_RESOURCE constant is the string 'API key', so every refusal built from that constant carries the wrong fixed text, not just this one read.

Why: a client that matches, logs or displays the refusal text — a test asserting the service's own wording, a message-based branch, or a user-facing error surface — sees a sentence Amazon Location never emits. Because the wrong spelling comes from one shared constant, every key operation that refuses a name (DescribeKey, DeleteKey, UpdateKey) reports it, so the divergence is uniform across the key plane and a client cannot work around it per operation.

Fix: the location service crate's shared API-key resource-name constant that the not-found sentence is composed from (the `API_KEY_RESOURCE` string used by `crate::state::resource_not_found`), so DescribeKey and every other key read/write that refuses an unknown name agree with AWS's wording. This is the SAME wording class as cause 2 of open issue 20261229T162950Z-location-api-keys-5-net-new-causes-createkey.md (which covers only the CreateKey ConflictException 'Api key already exists: <KeyName>.' sentence) and as open issue 20261029T234705Z-location-refusal-bodies-are-emulator-authored-and-omit (CreateTracker/DescribeTracker/GetDevicePosition/GetMapGlyphs wording); neither of those issues carries the DescribeKey not-found sentence, so this cause is net-new. Note that the same check also exercises UpdateKey after the delete, which is blocked by the already-filed UpdateKey scaffold stub (20261229T162950Z-location-updatekey-stub.md) and is not part of this issue.

Traces: location.deleted-unused-key-is-no-longer-described-or-listed.

## Evidence
Check location.deleted-unused-key-is-no-longer-described-or-listed: CreateKey(KeyName=<unique>, Restrictions={'AllowActions': ['geo-maps:GetTile'], 'AllowResources': ['arn:aws:geo-maps:<region>::provider/default']}, NoExpiry=True) succeeded, ListKeys listed the key, DeleteKey(KeyName=<unique>) succeeded, then DescribeKey(KeyName=<unique>) was refused with:

  actual   Error = {'Code': 'ResourceNotFoundException', 'Message': 'API key not found: <KeyName>.'}
  expected Error = {'Code': 'ResourceNotFoundException', 'Message': 'Api key not found: <KeyName>.'}

AssertionError raised by the check: "the refused key was described as {'Message': 'API key not found: sim2real-behav-location-key-7f65282c0cbb.', 'Code': 'ResourceNotFoundException'}" (the key name shown is this run's generated name; only the fixed text 'API key' vs 'Api key' diverges — the name itself is echoed from the request and matches).

The HTTP status assertion (404) sits after the message assertion and was never reached, so the status is not reported here as diverging. The error code matches. The divergence is confined to the fixed text of the message.

## Steps to Reproduce
1. Build and boot the emulator and point a botocore 'location' client at it.
2. name = a unique key name; create_key(KeyName=name, Restrictions={'AllowActions': ['geo-maps:GetTile'], 'AllowResources': ['arn:aws:geo-maps:<region>::provider/default']}, NoExpiry=True).
3. delete_key(KeyName=name) (no ForceDelete — the key was never used).
4. describe_key(KeyName=name) and catch the ClientError: observe Error.Message == 'API key not found: <name>.' where AWS answers 'Api key not found: <name>.' (Error.Code 'ResourceNotFoundException' and HTTP 404 are already correct).
5. Re-replay the behavioral check listed in trace_ids to confirm the wording is fixed.
