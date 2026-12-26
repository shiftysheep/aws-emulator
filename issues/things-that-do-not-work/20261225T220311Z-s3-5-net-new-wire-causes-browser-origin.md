Issue-Source: trace-sweep-divergence
Issue-Trace: s3-cors-documents-and-origin-reads
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-cors-documents-and-origin-reads s3-object-key-relative-path-segments s3-object-header-values-stored-and-refused s3-tagging-limits-and-characters
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|2xx->4xx|$headers.cache-control
Issue-Key: s3|GetObject|2xx->4xx|$headers.content-range
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.KeyCount
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Size
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Code
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Message
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T091649Z-s3-object-reads-carrying-an-origin-header-are.md
Issue-Related: 20261220T194417Z-s3-server-side-encryption-header-validation-answers-the.md
Issue-Related: 20261224T182622Z-s3-reads-lose-multipart-copy-and-directory-bucket.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 2ee3d9702019ec4969c7215e1221dc5fc2f2545d

# s3: 5 net-new wire causes — browser-Origin reads refused, dot-segment object keys never listed, and header-validation refusals misreported

> _Note: this issue was identified against the code base at commit `2ee3d9702019ec4969c7215e1221dc5fc2f2545d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Five net-new wire divergences in the S3 object plane — the request is answered, but the emulator's authorization gate, its key handling and its header-validation refusals all diverge. None of these clusters carried a stub_path or an owned_by in the replay report.

Cause 1 of 5: a ranged GetObject that merely carries a browser `Origin` header is refused 403 AccessDenied instead of serving the object with the bucket's CORS response headers.
AWS: Smithy: GetObject — GET /{Bucket}/{Key+}, input members include Range (@httpHeader 'Range'); there is NO `Origin` input member and the operation declares only InvalidObjectState (403) and NoSuchKey (404) — no cross-origin error exists. `Origin` is unsigned request metadata: a correctly SigV4-signed GetObject carrying it is authorized exactly as it would be without it, and the bucket's CORS rule only decides which `Access-Control-*` headers come back. Recorded behavior: the ranged read answers HTTP 206 with `Content-Range`, `Accept-Ranges: bytes`, the object's `Content-Type`, `ETag`, `Last-Modified`, `Cache-Control`, `x-amz-server-side-encryption` and the rule's `Access-Control-Allow-Origin` (echoing the allowed origin from the request), `Access-Control-Allow-Methods`, `Access-Control-Expose-Headers`, `Access-Control-Max-Age` (the rule's MaxAgeSeconds), `Access-Control-Allow-Credentials: true` and `Vary`. The origin value, byte range and max-age in the recording are request/configuration values, not part of the requirement.
Emulator: HTTP 403 with `Content-Type: application/xml`, Code `AccessDenied`, Message `Requests a browser sends from another site are refused` — a sentence AWS does not use for any error class — and no CORS, range or object headers at all.
Why: every browser-based S3 client (presigned downloads from a web page, fetch/XHR with an Origin, any in-browser SDK) is refused outright for traffic AWS serves, and the whole CORS response contract is unobservable.
Fix: the S3 crate's request-authorization/edge gate that inspects `Origin` before dispatch — it must not deny on that header; CORS belongs in the response-header serializer keyed off the bucket's CORS configuration. Open behavioral issue 20261223T094533Z-s3-3-net-new-causes-browser-header-requests.md describes the same refusal from the behavioral corpus but carries no wire replay key for this fixture step, so it does not close this cluster.
Traces: s3-cors-documents-and-origin-reads#task#17.

Cause 2 of 5: objects written under keys containing dot-segments (`../`) are not listed — ListObjectsV2 reports an empty bucket.
AWS: Smithy: ListObjectsV2 — GET /{Bucket}?list-type=2, output ListBucketResult with KeyCount, Contents (@xmlFlattened) and CommonPrefixes; Key targets ObjectKey, which has @length min 1 and NO pattern constraint. Object keys are opaque UTF-8 strings: `.` and `..` segments carry no path meaning, so a key like `videos/<year>/../../<name>` is stored and returned verbatim, and an object copied from it is listed too. Recorded behavior: the plain listing returns KeyCount 2 with both keys in Contents, each with its ETag, Size, ChecksumAlgorithm/ChecksumType and StorageClass.
Emulator: HTTP 200 but `KeyCount` 0 and no `Contents` element at all, although the preceding PutObject/CopyObject steps answered as recorded. Hypothesis: the request URI's dot segments are collapsed before the bucket/key split, so the write lands under a different bucket/key than the one addressed and nothing is indexed under the requested bucket.
Why: a client that uses dot-segments inside a key (common in archive/path-mirroring uploads) gets a success on write and then cannot enumerate or find the object — silent data loss.
Fix: the S3 crate's URI parsing/key normalization in the front end (keys must be taken verbatim after percent-decoding, never path-normalized) and the object-store index the listing handler reads.
Traces: s3-object-key-relative-path-segments#task#10.

Cause 3 of 5: the same dot-segment keys are also absent from a delimiter-scoped listing, which returns neither Contents nor CommonPrefixes.
AWS: Smithy: ListObjectsV2 with Delimiter (@httpQuery 'delimiter') rolls keys sharing a prefix up to the delimiter into CommonPrefixes and returns the remaining keys in Contents; KeyCount counts both. Recorded behavior: the delimited listing returns KeyCount 2 with the non-prefixed key in Contents and the rolled-up prefix in CommonPrefixes.
Emulator: HTTP 200 with KeyCount 0, no Contents and no CommonPrefixes.
Why: prefix/"folder" browsing of such a bucket shows nothing, so UI-style navigation and prefix-scoped batch jobs see an empty namespace.
Fix: same component as cause 2 — the key store/index plus the delimiter roll-up in the ListObjectsV2 handler.
Traces: s3-object-key-relative-path-segments#task#11.

Cause 4 of 5: the PutObject refusal for oversized request headers reports the wrong computed size in its `Error/Size` element.
AWS: recorded behavior only — S3's XML error document is not modeled (PutObject declares no error shape for this class), and the recording shows the refusal carrying a `Size` element holding the size S3 computed for the request's user-metadata/header set. The status, Code and Message matched on replay; only the computed value diverges. AWS computes that size over the full UTF-8 bytes of each user-metadata header, name (including the `x-amz-meta-` prefix) plus value.
Emulator: the same status/Code/Message, but a `Size` that is short of AWS's by a fixed amount (the recording shows 2159 expected vs 2132 served — those exact numbers are the fixture's values, not the requirement; the requirement is that Size equals AWS's byte count for the request's headers). Hypothesis: the emulator's accounting omits part of each header name (e.g. the `x-amz-meta-` prefix) or a per-header separator.
Why: a client that reads Size to trim its metadata down to the limit trims by the wrong amount and retries into the same refusal.
Fix: the PutObject validation's header/metadata size accounting and the error serializer that emits the Size element.
Traces: s3-object-header-values-stored-and-refused#task#21.

Cause 5 of 5: CopyObject with a malformed `x-amz-tagging` header is refused InvalidTag instead of InvalidArgument naming the header.
AWS: Smithy: CopyObject — PUT /{Bucket}/{Key+}, member Tagging targets TaggingHeader bound to @httpHeader 'x-amz-tagging'; the header must be a URL-encoded query string of tag name/value pairs. Recorded behavior: a value that is not a well-formed, duplicate-free encoded query string is refused HTTP 400 with Code `InvalidArgument`, Message `The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates.` (fixed text; the header name inside it is fixed too), plus `ArgumentName` = the offending header name (`x-amz-tagging`) and `ArgumentValue` = the offending value taken verbatim from the request.
Emulator: HTTP 400 with Code `InvalidTag` and Message `The TagKey you have provided is invalid`, and no ArgumentName/ArgumentValue elements — it classifies a header-encoding fault as a tag-content fault.
Why: the client is told a tag key is bad when the header itself does not parse, and loses the ArgumentName/ArgumentValue pair that identifies exactly which input was rejected, so generic SDK error handling cannot point at the header.
Fix: the CopyObject request-validation path for the x-amz-tagging header — parse/validate the header encoding first and raise InvalidArgument with ArgumentName/ArgumentValue, reserving InvalidTag for well-formed tags with invalid keys/values.
Traces: s3-tagging-limits-and-characters#task#38.

## Evidence
Cause 1 — s3-cors-documents-and-origin-reads#task#17 (GetObject). Expected: status 206, body = the requested byte range, headers access-control-allow-origin='https://up.example.com', access-control-allow-methods, access-control-expose-headers, access-control-max-age='600', access-control-allow-credentials='true', vary, last-modified, etag, x-amz-server-side-encryption='AES256', cache-control='no-cache', accept-ranges='bytes', content-range='bytes 1-2/5', content-type='text/plain'. Actual: status 403, content-type='application/xml', body {'Error': {'Code': 'AccessDenied', 'Message': 'Requests a browser sends from another site are refused', ...}}, every access-control-*/range/object header missing.

Cause 2 — s3-object-key-relative-path-segments#task#10 (ListObjectsV2). Expected: $.ListBucketResult.KeyCount='2' and Contents listing both 'copied.wmv' and 'videos/2014/../../video1.wmv' (ETag '"6f648643fcb7942b0320c0edb0b4e5cc"', Size '8', ChecksumAlgorithm 'CRC32', ChecksumType 'FULL_OBJECT', StorageClass 'STANDARD'). Actual: KeyCount='0', Contents missing.

Cause 3 — s3-object-key-relative-path-segments#task#11 (ListObjectsV2, delimited). Expected: KeyCount='2', Contents = {'Key': 'copied.wmv', ...}, CommonPrefixes = {'Prefix': 'videos/'}. Actual: KeyCount='0', Contents missing, CommonPrefixes missing.

Cause 4 — s3-object-header-values-stored-and-refused#task#21 (PutObject). Status/Code/Message matched; expected $.Error.Size='2159', actual '2132' (27 bytes short).

Cause 5 — s3-tagging-limits-and-characters#task#38 (CopyObject). Expected: $.Error.Code='InvalidArgument', $.Error.Message="The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates.", $.Error.ArgumentName='x-amz-tagging', $.Error.ArgumentValue='=' (the request's header value). Actual: $.Error.Code='InvalidTag', $.Error.Message='The TagKey you have provided is invalid', ArgumentName and ArgumentValue absent.

## Steps to Reproduce
Cause 1: create a bucket, PutBucketCors with a rule allowing an origin for GET with ExposeHeaders and MaxAgeSeconds=600, PutObject a small text object, then issue a normally SigV4-signed GetObject with `Range: bytes=1-2` plus `Origin: <the allowed origin>`. Emulator answers 403 AccessDenied 'Requests a browser sends from another site are refused'; AWS answers 206 with the CORS and range headers. Replay s3-cors-documents-and-origin-reads task#17.
Causes 2-3: PutObject under key 'videos/<year>/../../video1.wmv', CopyObject it to 'copied.wmv', then GET /{bucket}?list-type=2 and GET /{bucket}?list-type=2&delimiter=/. Both listings come back KeyCount=0 with no Contents/CommonPrefixes; AWS lists both keys verbatim. Replay s3-object-key-relative-path-segments task#10 and task#11.
Cause 4: PutObject with a user-metadata header set large enough to be refused and compare the refusal's Error/Size against the request's actual header byte count. Replay s3-object-header-values-stored-and-refused task#21.
Cause 5: CopyObject with `x-amz-tagging: =` (a value that is not a well-formed encoded tag query string) and `x-amz-tagging-directive: REPLACE`. Emulator answers InvalidTag/'The TagKey you have provided is invalid'; AWS answers InvalidArgument with the x-amz-tagging sentence plus ArgumentName/ArgumentValue. Replay s3-tagging-limits-and-characters task#38.
