Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# A presigned (query-signed) key push is decided as the account's own credential in us-east-1, because the gate reads the caller's key id and Region only from the Authorization header

_Filed: 2026-12-29T18:43:35Z_
_Operation: SendSSHPublicKey | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both key pushes resolve WHO is calling and WHICH Region the call is scoped to from the `Authorization` header alone, through `emulator_server::extract_akid(&ctx.parts().headers)` and `emulator_server::sigv4_credential_scope(&parts.headers)`. A SigV4 QUERY-presigned request carries its credential scope in `X-Amz-Credential` instead of that header — which this emulator supports end to end: the router claims such a request for this service through the presigned-query reader, the authentication layer verifies its signature against the key id in the query (including a credential the account created), and this crate's own test suite builds exactly such a request for both operations.

For such a request the two readers both come up empty, and the handler behaves as follows:

1. `extract_akid` returns the literal `"default"` (its documented answer for a missing header). That key id names no STS session and no IAM access key, which this crate's own gate documents as resolving to the account's own published credential — `caller.account_credential` is set, `Caller::identity_is_unbounded()` is true, and `withheld_grant` returns `None` without any identity-based policy deciding the call. So a presigned push signed with an IAM user's access key is served `Success: true` and stores the key, no matter what that user's policies say — including a user whose policies explicitly deny `ec2-instance-connect:SendSSHPublicKey`, since no document is read for the account identity at all. The same request signed in the header is refused `AccessDeniedException`, which the crate's own authorization suite pins. The audit record logs `caller_akid = default`, so even the log does not name the key that was presented.
2. `request_region` falls back to `DEFAULT_REGION` (`us-east-1`) for a request whose scope names, say, `eu-west-2`. The handler then asks EC2 about the instance in the wrong Region and builds the resource ARN the authorization decision would be made about in the wrong Region (`arn:aws:ec2:us-east-1:…:instance/<id>`), contradicting that function's own doc sentence, which says `DEFAULT_REGION` is for a request that carries NO scope.

`SendSerialConsoleSSHPublicKey` takes the same two readings through the same helpers (`src/ops/send_serial_console_ssh_public_key.rs:290-294`), so both operations share the defect; it is filed once on the first handler that calls them.

## Evidence

The gate reads the caller's key id from the header only — services/.../src/state/authorization.rs:462-463:
```
) -> Result<Caller, InvalidCredential> {
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
```
What that reader answers for a request with no such header — vendor/server/src/lib.rs:49-66:
```
/// Extract AWS Access Key ID from SigV4 Authorization header.
///
/// Parses the `Credential=AKID/...` component from the standard
/// `AWS4-HMAC-SHA256 Credential=...` header format.
///
/// Returns `"default"` if the header is missing, unparseable, or empty.
pub fn extract_akid(headers: &http::HeaderMap) -> String {
    headers
        .get("authorization")
```
What this crate's own gate then does with a key id nothing holds — src/state/authorization.rs:81-84:
```
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to [`sts_store::ambient_identity`], the account's own
//!   identity, which is not a principal the IAM store holds policies for — the same position
//!   AWS account root credentials are in. Such a request is allowed.
```
and the code that makes "allowed" skip the documents — src/state/authorization.rs:435-437 and :392:
```
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }
```
```
    if !(iam::is_allowed(said, Decision::NotStated) || caller.identity_is_unbounded()) {
```
The Region is read from the same header, with a doc sentence that says the fallback is for a request carrying NO scope — src/state.rs:52-62:
```
/// The Region a request is scoped to: the one its SigV4 credential scope names, or
/// [`DEFAULT_REGION`] when the request carries no scope.
...
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
```
and that parser is header-only — vendor/server/src/lib.rs:1958-1964:
```
/// Parse the SigV4 credential scope out of an `Authorization` header.
...
pub fn sigv4_credential_scope(headers: &http::HeaderMap) -> Option<SigV4Scope> {
    let auth = headers.get("authorization")?.to_str().ok()?;
```
That a presigned request DOES carry a scope, is routed to this service by it, and is verified by it — vendor/server/src/lib.rs:1703-1712 and vendor/server/src/request_authentication.rs:244-249:
```
/// A presigned request (an S3 presigned URL is the common case) carries its SigV4
/// scope in the query string instead of an `Authorization` header, so the primary
/// [`service_from_sigv4`] reader never sees it.
pub fn service_from_sigv4_query(uri: &http::Uri) -> Option<String> {
    let credential = query_param_value(uri, "X-Amz-Credential")?;
```
```
    fn of(parts: &Parts) -> Option<Self> {
        let header = parts.headers.get(http::header::AUTHORIZATION);
        let field = |name: &str| match header {
            Some(header) => authorization_field(header.to_str().ok()?, name),
            None => presigned_field(parts, &format!("X-Amz-{name}")),
```
(this service claims such a request through that reader — src/service.rs:97: `match smithy_server_runtime::resolve_route_key(parts)`).

The crate itself builds presigned requests for both operations and asserts they are SERVED — src/service/authentication_refusal.rs:229-235 and :314-338:
```
            Presented::ExpiredPresignedUrl => builder.uri(format!(
                "/?X-Amz-Algorithm=AWS4-HMAC-SHA256\
                 &X-Amz-Credential={UNKNOWN_KEY_ID}%2F{date}%2F{REGION}%2Fec2-instance-connect\
                 %2Faws4_request&X-Amz-Date={STALE_AMZ_DATE}&X-Amz-Expires=60\
```
```
                assert_eq!(
                    answer.get("Success").and_then(Value::as_bool),
                    Some(true),
```
Test coverage: every gate table signs in the HEADER — tests/all/identity_policy_authorization.rs:398-407 and tests/all/credential_validity_auth_exception.rs:426-435 build an `authorization` header (`fn authorization(access_key_id, signing_name)`), and no test presigns a push with an IAM user's key, so the presigned path is unpinned in either direction.

## Steps to Reproduce

1. Mount EC2 Instance Connect together with IAM and STS on one engine (the set tests/all/identity_policy_authorization.rs assembles) and register a running instance.
2. Create an IAM user with one inline policy that explicitly denies (or simply does not allow) `ec2-instance-connect:SendSSHPublicKey` on the instance's ARN, and create a long-term access key for it.
3. Send a header-signed `SendSSHPublicKey` with that key: it is refused `AccessDeniedException` (HTTP 403), as tests/all/identity_policy_authorization.rs:550 pins.
4. Send the SAME call as a query-presigned request with the SAME key and no `Authorization` header: `?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=<AKID>%2F<date>%2Feu-west-2%2Fec2-instance-connect%2Faws4_request&X-Amz-Date=<now>&X-Amz-Expires=60&X-Amz-SignedHeaders=host&X-Amz-Signature=<signature>`; the router claims it (vendor/server/src/lib.rs:1711) and the authenticator verifies it against that key (vendor/server/src/request_authentication.rs:248).
5. In the handler, `authenticate` calls `extract_akid(&ctx.parts().headers)`, which returns `"default"` (vendor/server/src/lib.rs:65) — no STS session and no IAM access key — so `caller.account_credential` is set (src/state/authorization.rs:480) and `identity_is_unbounded()` short-circuits the grant check (src/state/authorization.rs:392).
6. Observe HTTP 200 `Success: true` and the key in `pushed_keys`, with the user's deny never consulted, and the audit record naming `caller_akid = default`.
7. Observe additionally that `request_region` returned `us-east-1` although the URL's scope named `eu-west-2`, so the `DescribeInstances` hop and the `arn:aws:ec2:<region>:…:instance/<id>` the decision is made about both name the wrong Region.
