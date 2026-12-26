Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept
Issue-Key: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store|_all_pairs#18|EgressRefused|for page in kvs.get_paginator("list_keys").paginate(KvsARN=arn):
Issue-Key: cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept|_all_pairs#13|EgressRefused|for page in kvs.get_paginator("list_keys").paginate(KvsARN=arn):
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudfrontkeyvaluestore#CloudFrontKeyValueStore com.amazonaws.s3#AmazonS3
Issue-Commit: f8c1cd43013d2f4a8bf3372dc4d7c1cfee46ba75

# REOPENS: the cloudfront-keyvaluestore data plane is still only addressable on an account-id-prefixed host the emulator does not serve, so both ImportSource checks still reach no verdict

> _Note: this issue was identified against the code base at commit `f8c1cd43013d2f4a8bf3372dc4d7c1cfee46ba75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListKeys

## Description
REOPENS 20261222T171225Z-cloudfront-cloudfront-keyvaluestore-s3-cloudfront-keyvaluestore-data-plane-is-announced-on-an.md: its fix left the call refused. That issue carries exactly the two check ids listed here and was resolved, but on this replay both checks fail again, at the same first cloudfront-keyvaluestore data-plane call, with the identical egress refusal. (The open issue 20261117T143723Z-cloudfront-cloudfront-keyvaluestore-s3-the-cloudfront-keyvaluestore-data.md records the same account-id-host-prefix defect but carries only the function-prefix-routing and putkey-denied-by-role-policy replay keys, and the open 20261217T164844Z-cloudfront-keyvaluestore-data-plane-is-still-unaddressable-the.md carries only single-service cloudfront-keyvaluestore check ids, so neither covers these two.)

Cause 1 of 1 — the key value store's data plane is reachable only at a host the emulator does not serve, so no data-plane operation is ever asked anything. Failing check ids for this cause: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store, cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept.

AWS: Smithy, services/service-com-amazonaws-cloudfrontkeyvaluestore-cloudfrontkeyvaluestore (sdkId "CloudFront KeyValueStore", restJson1). Every data-plane operation takes KvsARN as its first @httpLabel (KvsARN @length 1..2048, required): ListKeys GET /key-value-stores/{KvsARN}/keys (paginated NextToken/MaxResults, MaxResults @range 1..50 default 10; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ValidationException 400), DescribeKeyValueStore GET /key-value-stores/{KvsARN} (required ItemCount, TotalSizeInBytes, KvsARN, Created plus the required ETag response header), GetKey GET /key-value-stores/{KvsARN}/keys/{Key} (required Key, Value, ItemCount, TotalSizeInBytes). The service shape's endpoint rules parse KvsARN with aws.parseArn and resolve the request to the account-id-prefixed authority derived from that ARN, so every AWS SDK addresses the data plane at <account id from KvsARN>.<endpoint authority>; real AWS answers there. CloudFront's CreateKeyValueStore with an S3 ImportSource loads the file's {key,value} pairs into the new store before it reports READY, and a second CreateKeyValueStore for an existing Name is refused EntityAlreadyExists with the first store's pairs intact (recorded behavior only for the ImportSource/EntityAlreadyExists pairing). The concrete host string is a per-run environment value and is not the requirement; the requirement is that the address a client derives from the ARN the service hands back is an address the service answers on.

Emulator: the control plane still works — CreateKeyValueStore returns KeyValueStore.ARN and DescribeKeyValueStore(Name=...) polls to Status READY — and then the first cloudfront-keyvaluestore call (ListKeys via the list_keys paginator, in the checks' _all_pairs helper) is refused before any HTTP request leaves the client: "CapabilityNotOffered: the target serves no address for <account id>.<endpoint authority>", raised as simparity.egress.EgressRefused: "egress refused: '<host>' is not the endpoint under test (<endpoint authority>); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on" (egress.py resolve -> refuse). Fixed text of the failure: the only address the emulator offers for the store's data plane is the account id prefixed onto its own authority, and it serves nothing reachable there. The account id and the authority recorded on this run (000000000000 and the loopback endpoint) are values taken from the emulator's own ARN and from this run's endpoint; they fill the template and are not part of it. No HTTP status, no x-amzn-errortype and no body is produced at all.

Why: a client that creates a key value store and uses the ARN the service returns can never read or write a key — DescribeKeyValueStore, GetKey, PutKey, DeleteKey, ListKeys and UpdateKeys all resolve to that unserved host, and the caller gets an endpoint-resolution failure instead of any modeled response or modeled error (ValidationException/ResourceNotFoundException/AccessDeniedException/ConflictException classification never engages). The whole ImportSource feature stays unobservable: whether an S3 ImportSource loads every pair of the JSON file into the new store, whether ListKeys lists exactly those pairs, whether DescribeKeyValueStore's ItemCount equals the number of imported pairs, whether GetKey returns the imported value, and whether a re-import under a taken Name is refused EntityAlreadyExists while the first store keeps its pairs, are all unverified.

Fix: the cloudfront-keyvaluestore front door's host handling and served-address announcement — the emulator must accept and route data-plane requests whose Host is the account-id-prefixed virtual host derived from KvsARN AND declare that address among the ones it serves (the shape of fix S3 virtual-hosted-style buckets need), so a client pointed at the endpoint under test actually reaches it; the CloudFront control plane's KeyValueStore.ARN construction and the data-plane handlers' KvsARN resolution must agree with whatever the front door accepts. The previous resolution concluded the residue was client-side only; it is not resolved from the caller's seat, because the call is refused again.

Traces: the two check ids in trace_ids; each dies on its first ListKeys call, after the control-plane create and READY poll succeed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 (this replay): cloudfront__cloudfront-keyvaluestore__s3 0/4 (0%), 4 failed. Two of the four are OWNED by 20261117T143723Z and skipped; the two in trace_ids carry no owner and are the ones a resolved issue claimed to fix.

Both unowned failures carry the identical detail:
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

The emulator IS serving: in both checks s3.create_bucket/put_object succeed, cf.create_key_value_store(Name=..., ImportSource={SourceType:'S3', SourceARN:'arn:aws:s3:::<bucket>/<key>'}) returns KeyValueStore.ARN with Status in (PROVISIONING, READY), and the cf.describe_key_value_store(Name=...) poll asserts its way to READY. Only the first cloudfront-keyvaluestore call then fails.

Expected (modeled): ListKeys(KvsARN=<arn>) is answered 200 with Items listing exactly the imported pairs; DescribeKeyValueStore(KvsARN=<arn>) 200 with required ItemCount (= number of imported pairs), TotalSizeInBytes, KvsARN, Created and the required ETag response header; GetKey(KvsARN=<arn>, Key='greeting') 200 with Value equal to the imported value; and CreateKeyValueStore naming an existing store with a new ImportSource refused with error code EntityAlreadyExists while the existing store's pairs and ItemCount are unchanged.
Actual: no request is emitted for any of them; the only address derivable from the returned ARN is not served. The account id (000000000000), the endpoint host/port (127.0.0.1) and the generated bucket/store names are per-run values, not the requirement.

## Steps to Reproduce
1. Point a botocore/AWS-SDK session at the emulator with an endpoint override and the emulator's credentials.
2. Create a bucket and put a JSON object at pairs/seed.json with body {"data":[{"key":"greeting","value":"hello from the seed file"}, ...]}.
3. cf.create_key_value_store(Name=<unique>, ImportSource={'SourceType':'S3','SourceARN':'arn:aws:s3:::<bucket>/pairs/seed.json'}) -> succeeds, returns KeyValueStore.ARN; poll cf.describe_key_value_store(Name=<name>) until Status == 'READY' -> succeeds.
4. With that ARN call the cloudfront-keyvaluestore client: kvs.get_paginator('list_keys').paginate(KvsARN=arn) (equally kvs.describe_key_value_store(KvsARN=arn) or kvs.get_key(KvsARN=arn, Key='greeting')).
5. Observe the SDK resolves, per the service's endpoint ruleset, the host <account id from the ARN>.<endpoint authority> and that the emulator serves no address there: CapabilityNotOffered / EgressRefused is raised before any HTTP request is delivered — no status, no error code, no body.
6. Expected: the request reaches the emulator on the account-prefixed virtual host and ListKeys answers 200 with exactly the imported pairs, DescribeKeyValueStore reports ItemCount equal to the pair count with an ETag header, GetKey returns the imported value, and a second CreateKeyValueStore for the same Name is refused EntityAlreadyExists with the first store's pairs kept.
7. Re-replay the two check ids in trace_ids to confirm the fix.
