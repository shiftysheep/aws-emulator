Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.create-resolver-code-without-runtime-rejected appsync.create-resolver-none-source-absent-response-template-rejected appsync.create-resolver-runtime-version-other-than-1-0-0-rejected appsync.update-resolver-code-without-runtime-rejected appsync.update-resolver-without-response-template-rejected-keeps-serving appsync.event-publish-with-another-apis-key-rejected appsync.js-resolver-try-catch-rejected-json-parse-blank-served appsync.domain-api-association-lifecycle
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.create-resolver-code-without-runtime-rejected|run#21|AssertionError|assert re.fullmatch(
Issue-Key: appsync.create-resolver-none-source-absent-response-template-rejected|run#9|AssertionError|assert re.fullmatch(url_form, url), f"the GraphQL URI reads {url!r}"
Issue-Key: appsync.create-resolver-runtime-version-other-than-1-0-0-rejected|run#21|AssertionError|assert re.fullmatch(
Issue-Key: appsync.update-resolver-code-without-runtime-rejected|run#16|AssertionError|assert re.fullmatch(
Issue-Key: appsync.update-resolver-without-response-template-rejected-keeps-serving|run#14|AssertionError|assert re.fullmatch(url_form, url), f"the GraphQL URI reads {url!r}"
Issue-Key: appsync.event-publish-with-another-apis-key-rejected|_keyed_api#2|AssertionError|assert _host_shape(kind, ctx.region).match(host), (
Issue-Key: appsync.js-resolver-try-catch-rejected-json-parse-blank-served|_parse_result#24|AssertionError|assert status == 200 and "errors" not in body, f"the query for {doc!r} answered {status} {body!r}"
Issue-Key: appsync.domain-api-association-lifecycle|_create_domain_name_expect_rejection#8|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 71219f3b615cd6b7b647ff3035c7b52637dcd3bd

# appsync: 4 net-new causes — published GraphQL/Event-API endpoints are raw host:port instead of AWS's appsync-api.<region> DNS names, APPSYNC_JS JSON.parse throws on non-JSON text, and the domain-name lifecycle never answers

> _Note: this issue was identified against the code base at commit `71219f3b615cd6b7b647ff3035c7b52637dcd3bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGraphqlApi

## Description
Four distinct root causes found by the behavioral suite against the appsync emulator. All four are net-new: none of the failing checks below is marked ALREADY FILED or OWNED by an open issue.

--- Cause 1 of 4: CreateGraphqlApi publishes graphqlApi.uris.GRAPHQL / .REALTIME as a bare host:port URL, not as AWS's per-API appsync-api / appsync-realtime-api DNS name. Failing checks: appsync.create-resolver-code-without-runtime-rejected, appsync.create-resolver-none-source-absent-response-template-rejected, appsync.create-resolver-runtime-version-other-than-1-0-0-rejected, appsync.update-resolver-code-without-runtime-rejected, appsync.update-resolver-without-response-template-rejected-keeps-serving.
AWS: Smithy: CreateGraphqlApi (POST /v1/apis, 200) -> CreateGraphqlApiResponse.graphqlApi: GraphqlApi; GraphqlApi$uris is a MapOfStringToString documented only as "The URIs.", so the URI form itself is recorded behavior only. What AWS returns, and what every one of these checks requires, is a per-API DNS name: GRAPHQL = https://<apiId>.appsync-api.<region>.<dns-suffix>/graphql and REALTIME = wss://<apiId>.appsync-realtime-api.<region>.<dns-suffix>/graphql, where the fixed text is the scheme, the second label (literally 'appsync-api' / 'appsync-realtime-api'), the region label taken from the request's Region, and the '/graphql' path; the variable parts are the 26-lowercase-alphanumeric apiId label (the same label on both URIs) and the DNS suffix. The checks match exactly that template (regex https://[a-z0-9]{26}\.appsync-api\.<region>\.[a-z0-9.-]+/graphql) and then hand the published URI to the harness's ctx.endpoint_url(), which is what rewrites the AWS-shaped authority onto the emulator's reachable listener — so publishing an AWS-shaped name is what the harness expects of an emulator, not a literal amazonaws.com reachability requirement.
Emulator: the uris map carries a raw loopback authority with no appsync labels at all, e.g. GRAPHQL = 'https://127.0.0.1:38883/graphql' (and 'https://127.0.0.1:32891/graphql', 'https://127.0.0.1:35201/graphql', 'https://127.0.0.1:41393/graphql', 'https://127.0.0.1:39379/graphql' in the other four checks — the host and port are per-run values, the defect is that the authority has no <apiId>.appsync-api.<region> structure). The REALTIME entry has the same defect (wss://<host>:<port>/graphql), which is how the two OWNED realtime checks fail as well.
Why: a client cannot recover the apiId or the Region from the published endpoint, cannot distinguish the GraphQL endpoint from the realtime one by name, and cannot rewrite the authority onto a different environment. Amplify config generation, CDK/CloudFormation outputs and any test harness that normalises the AWS endpoint form all key on the <apiId>.appsync-api.<region> shape and break on a bare host:port. Note the related open issue 20261213T153510Z-appsync-creategraphqlapi-returns-graphqlapi-uris-pointing-at-ports.md: it reports that the two announced PORTS are not the served listener and proposes publishing the served host:port — that does NOT cover this cause and, if fixed as written there, would still leave every check above failing, because the required form is the AWS DNS name, not a host:port.
Fix: the appsync crate's GraphqlApi projection — the CreateGraphqlApi handler where uris is populated, and the shared projection reused by GetGraphqlApi/UpdateGraphqlApi/ListGraphqlApis so reads do not re-emit the bare authority — must derive both entries from the apiId and the request Region in AWS's documented host form.

--- Cause 2 of 4: CreateApi (Event API) publishes api.dns.HTTP / .REALTIME as a bare host:port authority, not the per-API appsync-api / appsync-realtime-api DNS names. Failing check: appsync.event-publish-with-another-apis-key-rejected.
AWS: Smithy: CreateApi (POST /v2/apis, 200) -> CreateApiResponse.api: Api; Api$dns is documented "The DNS records for the API. This will include an HTTP and a real-time endpoint." The recorded form is dns.HTTP = <apiId>.appsync-api.<region>.<dns-suffix> and dns.REALTIME = <apiId>.appsync-realtime-api.<region>.<dns-suffix> — bare host names (no scheme, no path); fixed text is the 'appsync-api'/'appsync-realtime-api' label and the Region label, variable text is the 26-char apiId label and the suffix.
Emulator: the check reports 'CreateApi dns.HTTP is not a <26 chars>.appsync-api.us-west-2 host: a 3-char label before [\'0\', \'0\']' — i.e. dns.HTTP is a dotted-quad loopback authority ('127.0.0.1:<port>'-style), whose first label is 3 characters and whose next labels are '0','0'. The same holds for dns.REALTIME.
Why: an Event API client builds its publish URL (https://<dns.HTTP>/event) and its subscribe URL (wss://<dns.REALTIME>/event) straight out of this map; with no appsync-api label and no Region, the client cannot tell the HTTP endpoint from the realtime one, and any consumer that validates or rewrites the AWS host form rejects the value outright.
Fix: the CreateApi handler's Api projection (and the shared Api projection used by GetApi/ListApis/UpdateApi) in the appsync crate — populate dns from apiId + Region in AWS's host form.

--- Cause 3 of 4: an APPSYNC_JS resolver's JSON.parse of text that is not a JSON document raises a SyntaxError that surfaces as a GraphQL error, instead of returning a blank string. Failing check: appsync.js-resolver-try-catch-rejected-json-parse-blank-served.
AWS: recorded behavior only (the APPSYNC_JS runtime's JSON.parse is not described in the Smithy model). AppSync's APPSYNC_JS JSON.parse does not throw on unparseable input: for the argument 'kite, not a document' the resolver's JSON.stringify({ kind: typeof parsed, value: parsed }) serialises to {"kind":"string","value":""} — the parse yields an empty string, the field resolves, and the GraphQL response is HTTP 200 with a data payload and NO 'errors' member. (The same resolver on a real JSON document yields {"kind":"object","value":{...}}, which the emulator already gets right — only the non-JSON input diverges.)
Emulator: the query answers HTTP 200 but with data.label = null and an errors array: {'path': ['label'], 'message': "unexpected token: 'kite'", 'errorType': 'SyntaxError', 'locations': [{'line': 1, 'column': 29, 'sourceName': None}], 'data': None, 'errorInfo': None}. The fixed text at issue is the presence of the error itself and errorType 'SyntaxError'; AWS emits no error entry for this input at all, so no message wording can be correct here.
Why: AppSync's documented JS subset forbids try/catch (which this same check confirms the emulator correctly refuses at CreateResolver), so resolver authors deliberately rely on JSON.parse being total — they parse untrusted request arguments without a guard because AWS returns a blank string instead of throwing. Against this emulator the identical resolver nulls the field and returns an errors array, so a client that validates 'errors' absent sees every unparseable input as a server-side failure, and error-free code paths written against AWS become unreachable.
Fix: the APPSYNC_JS runtime's JSON.parse binding in the appsync crate's resolver evaluation path — make an unparseable input yield an empty string rather than propagating the host JS engine's SyntaxError into the GraphQL error list.

--- Cause 4 of 4: the custom-domain-name lifecycle never produces a terminal answer — the check exhausts its whole 60 s budget instead of completing. Failing check: appsync.domain-api-association-lifecycle.
AWS: Smithy: CreateDomainName (POST /v1/domainnames, 200) with modeled errors AccessDeniedException(403), BadRequestException(400), InternalFailureException(500); DomainName is @length 1..253 @pattern ^(\*[\w\d-]*\.)?([\w\d-]+\.)+[\w\d-]+$ and CertificateArn @pattern ^arn:[a-z-]*:(acm|iam):[a-z0-9-]*:\d{12}:(certificate|server-certificate)/[0-9A-Za-z_/-]*$. AWS refuses a certificate it did not issue for a domain the caller does not own with BadRequestException and the message 'Certificate is invalid.' (fixed text, no variable part), and then GetDomainName answers NotFoundException 'Domain name not found', the domain is absent from ListDomainNames, and AssociateApi answers NotFoundException 'Domain name not found.' — each of these calls answers promptly (well under a second).
Emulator: the replay reports only 'Check timed out after 60.0s' — none of CreateDomainName / GetDomainName / ListDomainNames / AssociateApi reached a terminal, assertable answer inside the window, so the emulator never delivered the refusal that ends the check's bounded retry. Hypothesis: the emulator answers CreateDomainName with a BadRequestException whose message contains 'certificate', which the check treats as transient and retries for its full 80 s window (or the call does not answer at all), so a terminal refusal is never observed; the open issue 20261025T182150Z-appsync-createdomainname-stub.md (CreateDomainName scaffold stub) is likely the underlying reason the operation has no terminal behavior, but that issue covers the stub, not this lifecycle's observable non-answer.
Why: a client doing custom-domain setup gets no answer it can act on — no success, no refusal — so it hangs until its own timeout instead of learning that the certificate is not acceptable, and the negative-path reads (GetDomainName 404, absence from ListDomainNames, AssociateApi 404) that prove nothing was created are never reachable.
Fix: the appsync crate's CreateDomainName handler and its certificate validation, plus the GetDomainName / ListDomainNames / AssociateApi handlers over domain-name state — each must answer terminally and promptly, with the refusal classified as BadRequestException so a caller can distinguish it from a retryable condition.

Traces: see trace_ids — the eight failing behavioral checks above are the examples of these four causes.

## Evidence
Behavioral suite: 950/979 passed; appsync 509/532 (23 failed). Eight of those failures are net-new (the rest are OWNED/ALREADY FILED and were skipped).

Cause 1 — CreateGraphqlApi uris.GRAPHQL (verdict mismatch, 5 checks):
  expected: https://<26 lowercase alnum apiId>.appsync-api.<region>.<suffix>/graphql
            (check regex: rf"https://[a-z0-9]{{26}}\.appsync-api\.{re.escape(ctx.region)}\.[a-z0-9.-]+/graphql")
  actual:   'https://127.0.0.1:38883/graphql'  (create-resolver-code-without-runtime-rejected)
            'https://127.0.0.1:32891/graphql'  (create-resolver-none-source-absent-response-template-rejected)
            'https://127.0.0.1:35201/graphql'  (create-resolver-runtime-version-other-than-1-0-0-rejected)
            'https://127.0.0.1:41393/graphql'  (update-resolver-code-without-runtime-rejected)
            'https://127.0.0.1:39379/graphql'  (update-resolver-without-response-template-rejected-keeps-serving)
  verbatim: AssertionError: CreateGraphqlApi published GRAPHQL URI 'https://127.0.0.1:38883/graphql'
            AssertionError: the GraphQL URI reads 'https://127.0.0.1:32891/graphql'
  (the apiId and key-id shape assertions in the same checks — [a-z0-9]{26} and da2-[a-z0-9]{26} — passed; only the published endpoint diverges. The specific hosts/ports are per-run values; the requirement is the <apiId>.appsync-api.<region> host form.)

Cause 2 — CreateApi api.dns.HTTP (verdict mismatch):
  verbatim: AssertionError: CreateApi dns.HTTP is not a <26 chars>.appsync-api.us-west-2 host: a 3-char label before ['0', '0']
  expected: <26 lowercase alnum apiId>.appsync-api.<region>.<suffix>  (and .appsync-realtime-api. for dns.REALTIME)
  actual:   a dotted-quad loopback authority whose first label is 3 chars and whose next two labels are '0','0'

Cause 3 — APPSYNC_JS JSON.parse of non-JSON (verdict mismatch):
  verbatim: AssertionError: the query for 'kite, not a document' answered 200 {'data': {'label': None}, 'errors': [{'path': ['label'], 'message': "unexpected token: 'kite'", 'errorType': 'SyntaxError', 'locations': [{'line': 1, 'column': 29, 'sourceName': None}], 'data': None, 'errorInfo': None}]}
  expected: HTTP 200 with no 'errors' member and data.label = '{"kind":"string","value":""}' (the check asserts json.loads(data.label) == {'kind': 'string', 'value': ''})
  actual:   HTTP 200, data.label = null, one errors entry with errorType 'SyntaxError'
  (the preceding legs of this check passed: CreateResolver correctly refused the try/catch code with BadRequestException 'The code contains one or more errors.' / reason CODE_ERROR, GetResolver correctly 404'd with NotFoundException 'No resolver found.', and JSON.parse of a real JSON document correctly served {'kind': 'object', 'value': {'label': 'kite'}})

Cause 4 — domain-name lifecycle (verdict mismatch):
  verbatim: Error: Check timed out after 60.0s
  expected: CreateDomainName -> BadRequestException 'Certificate is invalid.'; GetDomainName -> NotFoundException 'Domain name not found'; the domain absent from ListDomainNames; AssociateApi -> NotFoundException 'Domain name not found.'
  actual:   no terminal answer inside the window; the check's positive control (CreateGraphqlApi returning an apiId) is the only leg known to have completed

## Steps to Reproduce
Cause 1: appsync.CreateGraphqlApi(name=<unique>, authenticationType='API_KEY'); read graphqlApi.uris.GRAPHQL and .REALTIME from the 200 response. Expect https://<apiId>.appsync-api.<region>.<suffix>/graphql and wss://<apiId>.appsync-realtime-api.<region>.<suffix>/graphql; observe a bare 'https://<host>:<port>/graphql' with no appsync-api label and no Region. GetGraphqlApi for the same apiId echoes the same map. Re-replay: appsync.create-resolver-code-without-runtime-rejected, appsync.create-resolver-none-source-absent-response-template-rejected, appsync.create-resolver-runtime-version-other-than-1-0-0-rejected, appsync.update-resolver-code-without-runtime-rejected, appsync.update-resolver-without-response-template-rejected-keeps-serving.

Cause 2: appsync.CreateApi(name=<unique>, eventConfig={...AWS_LAMBDA/API_KEY provider...}); read api.dns['HTTP'] and api.dns['REALTIME']. Expect '<apiId>.appsync-api.<region>.<suffix>' / '<apiId>.appsync-realtime-api.<region>.<suffix>'; observe a dotted-quad host:port authority. Re-replay: appsync.event-publish-with-another-apis-key-rejected.

Cause 3: create an API_KEY GraphQL API with schema 'type Query { label(doc: String): String }', a NONE data source, and an APPSYNC_JS 1.0.0 unit resolver on Query.label whose response(ctx) is 'const parsed = JSON.parse(ctx.args.doc); return JSON.stringify({ kind: typeof parsed, value: parsed });'. Query it with doc='{"label": "kite"}' -> serves {"kind":"object",...} (correct). Query it with doc='kite, not a document' -> AWS serves HTTP 200, no 'errors', label='{"kind":"string","value":""}'; the emulator serves data.label=null plus an errors entry errorType 'SyntaxError', message "unexpected token: 'kite'". Re-replay: appsync.js-resolver-try-catch-rejected-json-parse-blank-served.

Cause 4: import into ACM (us-east-1) a leaf certificate signed by a throwaway root CA for a made-up '<name>.com' domain, then call appsync.CreateDomainName(domainName=<that domain>, certificateArn=<imported arn>). AWS refuses immediately with BadRequestException 'Certificate is invalid.'; then GetDomainName 404s with 'Domain name not found', ListDomainNames does not list it, and AssociateApi(domainName=<domain>, apiId=<a real api>) 404s with 'Domain name not found.'. Against the emulator none of these legs returns a terminal answer and the check exhausts its 60 s budget. Re-replay: appsync.domain-api-association-lifecycle.
