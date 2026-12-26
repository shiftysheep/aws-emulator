Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept
Issue-Key: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store|_all_pairs#18|EgressRefused|for page in kvs.get_paginator("list_keys").paginate(KvsARN=arn):
Issue-Key: cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept|_all_pairs#13|EgressRefused|for page in kvs.get_paginator("list_keys").paginate(KvsARN=arn):
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudfrontkeyvaluestore#CloudFrontKeyValueStore com.amazonaws.s3#AmazonS3
Issue-Commit: d3a6ac3fece0bbcbf6d7f362f7fa6b0304708168

# cloudfront-keyvaluestore data plane is announced on an account-id-prefixed host the emulator does not serve, so the two ImportSource checks reach no verdict

> _Note: this issue was identified against the code base at commit `d3a6ac3fece0bbcbf6d7f362f7fa6b0304708168`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution

The emulator-side work these two ImportSource checks were blocked by is implemented.

What was actually stopping them when they were replayed against the current tree was not the
announced host at all: the control-plane `CreateKeyValueStore` was refusing every valid
`ImportSource` with `InvalidArgument`, so neither check reached a data-plane call. The import read
of the `SourceARN`'s object was addressed to a Region CloudFront chose (the partition's leader),
while an Amazon S3 object ARN carries no Region field and a bucket is served only at the endpoint of
the Region it lives in — so on an emulator that verifies signatures, which is how it serves traffic,
the object store refused that read for its authorization header and the create answered "the
ImportSource must name an object holding the key value store's data in JSON format" for a document
that was exactly that. The read is now put to the endpoint that is not an endpoint for any one
Region (`services/common/src/s3_object_read.rs::read_object_wherever_it_lives`,
`services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/key_value_store_import.rs`),
so an import loads its pairs wherever its bucket lives, and the whole ImportSource path the issue
asked to have confirmed — the pairs loaded into the store's own data plane, `DescribeKeyValueStore`'s
`ItemCount`, `GetKey`, and the `EntityAlreadyExists` refusal of a re-import under a taken name with
the first store's pairs kept — is pinned end to end by
`tests/all/key_value_store_import_bucket_region.rs` (on the verifying emulator, with buckets in four
Regions) beside `tests/all/key_value_store_import.rs`.

What remains is outside this repository and unchanged, exactly as
`things-that-now-work/20261202T063641Z-cloudfront-keyvaluestore-the-data-plane-host-a-client-derives-resolves-nowhere.md`
records it: the data-plane host is built CLIENT-side by the modelled endpoint rules out of the
`KvsARN` the caller passes, and a run may dial only the endpoint under test, so
`<account id>.<endpoint authority>` never becomes a request. Nothing the emulator can put in a
well-formed `KvsARN` makes that derived host equal the bare authority. The emulator's own half holds
and is pinned: the ARN carries the twelve-digit account id the rules make a DNS label of, and all six
data-plane operations are answered at that account-prefixed address
(`services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/tests/all/function_runtime_modules.rs::the_data_plane_answers_every_operation_on_the_account_id_prefixed_host`,
`core/router/tests/all/cloudfront_key_value_store_derived_host.rs`). The two checks now run the whole
control plane and stop on that address resolution rather than on anything the emulator answers.

## Operation
ListKeys

## Description
Cause 1 of 1: the CloudFront KeyValueStore data-plane endpoint the emulator announces for a key value store is a host built by prefixing the account id onto the emulator's own host (<account-id>.<emulator host>), and the emulator serves no address there. Every cloudfront-keyvaluestore data-plane request is therefore refused before it is sent, so neither ImportSource check gets as far as asserting anything about the import. Failing check ids for this cause: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store, cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept.

AWS: Smithy (sdkId 'CloudFront KeyValueStore', restJson1, sigv4) binds the whole data plane — DescribeKeyValueStore GET /key-value-stores/{KvsARN}, ListKeys GET /key-value-stores/{KvsARN}/keys, GetKey GET /key-value-stores/{KvsARN}/keys/{Key}, PutKey, DeleteKey, UpdateKeys — to the key value store's data-plane host, which the caller must be able to reach. CloudFront's CreateKeyValueStore returns the store's ARN/endpoint and, with an S3 ImportSource, loads the file's pairs into the store before it reports READY; the stored pairs are then read through that data plane. The concrete host form is environment-specific and is NOT a requirement; the requirement is that the address the service announces for a store is an address it answers on.

Emulator: both checks are refused with 'CapabilityNotOffered: the target serves no address for <account-id>.<emulator-host>' (recorded as '000000000000.127.0.0.1'), raised as simparity.egress.EgressRefused: "'<host>' is not the endpoint under test (<emulator host>)". The account id and loopback host are per-run values filling the template; the fixed defect is that the emulator announces an account-id-prefixed host and then serves nothing on it. Because the refusal happens on the first data-plane call, nothing downstream is exercised: whether an S3 ImportSource actually loads every pair of the JSON file into the new store, whether DescribeKeyValueStore reports ItemCount equal to the number of imported pairs, whether GetKey returns the imported value, and whether CreateKeyValueStore naming an existing store with a new ImportSource is refused EntityAlreadyExists while the store keeps its first pairs, all remain unverified.

Why: a client that creates a key value store and follows the endpoint the service hands back can never read or write a single key — every call dies in endpoint resolution with a name that does not resolve, not with a modelled error. The entire ImportSource feature (seed-a-store-from-S3) is unobservable, and a CloudFront Function bound to such a store has nothing to read.

Fix: the cloudfront-keyvaluestore endpoint resolution/announcement — the data-plane host returned for a key value store must be an address the emulator actually serves — plus the listener that answers the six KVS data-plane operations on that host. Once reachable, CreateKeyValueStore's ImportSource handling (loading the S3 JSON 'data' array of {key,value} objects into the new store, and refusing a second CreateKeyValueStore for an existing name with EntityAlreadyExists without disturbing the stored pairs) needs to be confirmed. Note: open issue 20261117T143723Z-cloudfront-cloudfront-keyvaluestore-s3-the-cloudfront-keyvaluestore-data.md records the same account-id-host-prefix defect but carries only the function-prefix-routing and putkey-denied-by-role-policy replay keys, so it does not cover these two ImportSource checks.

Traces: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store, cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept.

## Evidence
Expected: after CreateKeyValueStore(Name, ImportSource={SourceType:'S3', SourceARN:'arn:aws:s3:::<bucket>/<key>'}) settles READY, the announced data-plane endpoint is reachable and ListKeys returns exactly the pairs of the imported JSON file, DescribeKeyValueStore reports ItemCount == number of imported pairs, and GetKey returns the imported value; a second CreateKeyValueStore for the same name with a new ImportSource is refused with error code EntityAlreadyExists and the store keeps its first pairs.
Actual: both checks fail before any KVS operation is made, with 'CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1' / simparity.egress.EgressRefused: "egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); ... the emulator announces an address other than the endpoint it is reached on". Fixed text of the failure: the announced host is the account id prefixed onto the emulator host and is not served. Variable parts (the account id, the emulator host/port, the generated bucket and store names) are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Create an S3 bucket and put a JSON object with body {"data":[{"key":"greeting","value":"hello from the seed file"}, ...]} at pairs/seed.json.
2. Call cloudfront CreateKeyValueStore(Name=<name>, ImportSource={SourceType:'S3', SourceARN:'arn:aws:s3:::<bucket>/pairs/seed.json'}) and wait for DescribeKeyValueStore to report Status READY.
3. With the returned ARN, call cloudfront-keyvaluestore ListKeys(KvsARN=<arn>) (or DescribeKeyValueStore/GetKey) on the endpoint the emulator announces for that store.
Observed: the client resolves the announced host <account-id>.<emulator-host>, for which the emulator serves no address, and the request is refused with CapabilityNotOffered before any KVS operation is attempted; the import is never observable.
4. Repeat step 2 with the same Name and a rewritten source file: the expected EntityAlreadyExists refusal and pair-preservation assertions are likewise never reached.
