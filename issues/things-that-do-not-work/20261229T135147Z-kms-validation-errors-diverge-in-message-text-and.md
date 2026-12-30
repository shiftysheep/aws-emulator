Issue-Source: trace-sweep-divergence
Issue-Trace: kms-create-key-enum-and-xks-key-id-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-create-key-enum-and-xks-key-id-refusals update-custom-key-store-cluster-id-length-limit
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|CreateKey|4xx->4xx|$.message
Issue-Key: kms|CreateKey|4xx->4xx|$.__type
Issue-Key: kms|UpdateCustomKeyStore|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# KMS validation errors diverge in message text and exception type

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
THREE net-new root causes where the emulator reaches the right ACCEPT/REFUSE decision but serves a validation response whose body is not the one AWS serves: two produce a differently-worded 'N validation error(s) detected' message, and one produces the wrong exception type and message altogether. These are separate from the open issue 20261218T221715Z-kms-accepts-eight-request-classes-aws-refuses-and.md, which covers requests whose accept/refuse VERDICT diverges; none of the three causes below is one of its clusters.

Cause 1 of 3: CreateKey's keySpec enum-constraint message renders the permitted value set in an arbitrary order and includes values AWS does not list.
AWS: Smithy: CreateKey.KeySpec targets com.amazonaws.kms#KeySpec, an enum. An unmodeled value is refused 400 with the standard AWS constraint-violation body, whose message is "1 validation error detected: Value '<the rejected value>' at 'keySpec' failed to satisfy constraint: Member must satisfy enum value set: [<the permitted values>]". The fixed text is everything but the quoted value and the bracketed list; the quoted value comes from the request. The recording shows AWS renders the list in a single STABLE service-defined order and, for CreateKey.keySpec, lists exactly 17 values: RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, ECC_NIST_EDWARDS25519, SYMMETRIC_DEFAULT, HMAC_224, HMAC_256, HMAC_384, HMAC_512, SM2, ML_DSA_44, ML_DSA_65, ML_DSA_87 (recorded behavior only for the ordering and for the omission of the ML_KEM_* members).
Emulator: returns the same 400 and the same fixed text, but renders the list in an unordered, apparently hash-iteration order (RSA_2048, ECC_NIST_P384, ML_KEM_512, ECC_NIST_EDWARDS25519, ML_DSA_87, ...) and includes the three ML_KEM_512/ML_KEM_768/ML_KEM_1024 members AWS does not list for this member, i.e. 20 values.
Why: the message is the only machine-readable statement of what the caller may send, so tooling and tests that parse the bracketed set to drive retries or to generate fixtures read a different, unstable set from the emulator than from AWS, and a value the emulator advertises as permitted (ML_KEM_*) is refused by the real service. An unordered render also makes the body non-deterministic between runs of the same request.
Fix: the CreateKey input validation's enum-violation message builder — emit the member's permitted values in the model's fixed declaration order rather than iterating a set, and scope the advertised set to the values the service accepts for that member.
Traces: kms-create-key-enum-and-xks-key-id-refusals#task#1 (cluster also covers #task#2, #task#3, #task#4).

Cause 2 of 3: CreateKey refuses an XksKeyId given without a custom key store with the wrong exception type and an emulator-authored message.
AWS: Smithy: CreateKey.XksKeyId targets XksKeyIdType @length(1..128) @pattern(^[a-zA-Z0-9-_.]+$); the operation models UnsupportedOperationException, CustomKeyStoreNotFoundException and the XksKey* errors (all client, 400). When XksKeyId is supplied without the CustomKeyStoreId that gives it meaning, the recorded response is 400 {"__type":"ValidationException","message":"Please specify Custom Key Store ID"} — the message is entirely fixed text, with no value taken from the request.
Emulator: answers 400 but with {"__type":"UnsupportedOperationException","message":"XksKeyId is valid only for a KMS key in an external key store, and this emulator has no custom key stores."} — a different error code and a message the service never emits (and one that leaks the fact that it is an emulator).
Why: the error code is what a client branches on. A caller catching ValidationException to report a fixable request defect instead sees UnsupportedOperationException, which the SDKs and most retry/handling policies treat as a capability failure rather than a malformed request, so the caller takes the wrong branch and the user-facing message is wrong too.
Fix: the CreateKey handler's XksKeyId/CustomKeyStoreId cross-member check — raise the ValidationException class with AWS's fixed text for the missing-custom-key-store-id case, instead of reporting the emulator's own lack of custom key stores.
Traces: kms-create-key-enum-and-xks-key-id-refusals#task#5.

Cause 3 of 3: UpdateCustomKeyStore emits multiple constraint violations for one member in the wrong order.
AWS: Smithy: UpdateCustomKeyStore.NewCustomKeyStoreName targets CustomKeyStoreNameType @length(1..256), and the service additionally enforces the printable-ASCII pattern [ -~]+ on it. An empty value violates both, and AWS reports them in ONE body as "2 validation errors detected: Value '<value>' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to <min>; Value '<value>' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — LENGTH first, PATTERN second, joined by '; '. The fixed text is the sentence frames and the count; the quoted value comes from the request and the bound/pattern from the model.
Emulator: returns the same 400 and the same two clauses, but in the reverse order — pattern first, then length.
Why: the message is compared verbatim by clients and tests that assert on AWS's error text, and the clause order also determines which violation a caller that reads only the first clause reports; the same request therefore yields a different diagnosis against the emulator than against AWS.
Fix: the shared input-validation error aggregator for this service — collect and emit a member's violations in AWS's fixed order (length before pattern) rather than in check-evaluation order.
Traces: update-custom-key-store-cluster-id-length-limit#task#1 (cluster also covers #task#2, #task#3, #task#4).

## Evidence
Cause 1 — kms-create-key-enum-and-xks-key-id-refusals#task#1, CreateKey (verdict mismatch, status 400 expected and 400 returned): $.message value_mismatch. Expected "1 validation error detected: Value 'SYMMETRIC_DEFAULTS' at 'keySpec' failed to satisfy constraint: Member must satisfy enum value set: [RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, ECC_NIST_EDWARDS25519, SYMMETRIC_DEFAULT, HMAC_224, HMAC_256, HMAC_384, HMAC_512, SM2, ML_DSA_44, ML_DSA_65, ML_DSA_87]"; got "1 validation error detected: Value 'SYMMETRIC_DEFAULTS' at 'keySpec' failed to satisfy constraint: Member must satisfy enum value set: [RSA_2048, ECC_NIST_P384, ML_KEM_512, ECC_NIST_EDWARDS25519, ML_DSA_87, ML_DSA_65, ECC_NIST_P256, ML_KEM_1024, ML_KEM_768, ML_DSA_44, ECC_NIST_P521, HMAC_384, RSA_3072, SM2, ECC_SECG_P256K1, RSA_4096, SYMMETRIC_DEFAULT, HMAC_256, HMAC_224, HMAC_512]". 'SYMMETRIC_DEFAULTS' here is the value from the request, not part of the template; the divergence is the ORDER of the bracketed list and the three extra ML_KEM_* members. Cluster also covers #task#2, #task#3, #task#4.

Cause 2 — kms-create-key-enum-and-xks-key-id-refusals#task#5, CreateKey (verdict mismatch, 400 vs 400): $.__type expected 'ValidationException', got 'UnsupportedOperationException'; $.message expected 'Please specify Custom Key Store ID', got 'XksKeyId is valid only for a KMS key in an external key store, and this emulator has no custom key stores.'

Cause 3 — update-custom-key-store-cluster-id-length-limit#task#1, UpdateCustomKeyStore (verdict mismatch, 400 vs 400): $.message expected "2 validation errors detected: Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: [ -~]+"; got the same two clauses with the pattern clause FIRST and the length clause second. Cluster also covers #task#2, #task#3, #task#4.

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): KeySpec enum values in declaration order = [RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, SYMMETRIC_DEFAULT, HMAC_224, HMAC_256, HMAC_384, HMAC_512, SM2, ML_DSA_44, ML_DSA_65, ML_DSA_87, ECC_NIST_EDWARDS25519, ML_KEM_512, ML_KEM_768, ML_KEM_1024]; CreateKey.XksKeyId XksKeyIdType {length 1..128, pattern ^[a-zA-Z0-9-_.]+$}; CreateKey errors include UnsupportedOperationException (client, 400) and CustomKeyStoreNotFoundException (client, 400); UpdateCustomKeyStore.NewCustomKeyStoreName CustomKeyStoreNameType {length 1..256}; UpdateCustomKeyStore.CustomKeyStoreId required.

## Steps to Reproduce
1. kms:CreateKey(KeySpec='SYMMETRIC_DEFAULTS') — both AWS and the emulator answer 400, but compare $.message: the emulator's bracketed enum value set is in an unstable order and carries ML_KEM_512/ML_KEM_768/ML_KEM_1024, which AWS does not list for keySpec. Fixture kms-create-key-enum-and-xks-key-id-refusals#task#1 (repeat for #task#2..#task#4).
2. kms:CreateKey(XksKeyId='<any value matching ^[a-zA-Z0-9-_.]+$>') with NO CustomKeyStoreId — the emulator answers 400 UnsupportedOperationException with its own message; AWS answers 400 ValidationException 'Please specify Custom Key Store ID'. Fixture kms-create-key-enum-and-xks-key-id-refusals#task#5.
3. kms:UpdateCustomKeyStore(CustomKeyStoreId='<any>', NewCustomKeyStoreName='') — both answer 400 with two violations for newCustomKeyStoreName, but the emulator lists the regular-expression-pattern clause before the length clause; AWS lists length first. Fixture update-custom-key-store-cluster-id-length-limit#task#1 (repeat for #task#2..#task#4).
Re-replay the whole bundle: kms-create-key-enum-and-xks-key-id-refusals#task#1 plus the two fixture#step tokens listed in trace_ids.
