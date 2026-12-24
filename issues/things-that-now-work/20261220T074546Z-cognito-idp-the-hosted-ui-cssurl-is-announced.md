Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-set-ui-customization-id-pattern-edges
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-set-ui-customization-id-pattern-edges cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-requires-domain cognito-idp-ui-customization-round-trip cognito-idp-ui-customization-and-risk-configuration
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: b932c4dafa8aa3d6dd1f73ee9368640751150478

# cognito-idp: the hosted-UI CSSUrl is announced on a CloudFront host the emulator does not serve

> _Note: this issue was identified against the code base at commit `b932c4dafa8aa3d6dd1f73ee9368640751150478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUICustomization

## Description
Two net-new root causes (2 causes), both the same fault on the two halves of the hosted-UI customization round trip: the UICustomization the emulator serves carries a CSSUrl whose host is a cloudfront.net address the emulator does not serve, so the stylesheet the pool advertises cannot be fetched from the emulator under test. The replay report lists NEITHER cluster as owned by an open issue (owned_by is empty for both) and neither carries a stub_path. Related OPEN issues 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md, 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md and 20261216T191428Z-cognito-idp-user-pool-domain-managed-login-and.md describe the same class of defect for the pool's hosted-UI DOMAIN and for DescribeUserPoolDomain.CloudFrontDistribution, but none of them carries a UICustomization/CSSUrl replay key, so a fixer re-replaying any of them never exercises these two steps.

=== Cause 1 of 2: SetUICustomization returns a CSSUrl on a foreign CloudFront host, and the URL still contains the unexpanded template token {{css_version}} ===
AWS: Smithy: SetUICustomization{UserPoolId (required, UserPoolIdType, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$), ClientId (ClientIdType, @length 1..128, pattern ^[\\w+]+$, @sensitive), CSS (CSSType, @length 0..131072), ImageFile (ImageFileType blob, @length 0..131072)} -> SetUICustomizationResponse{UICustomization (required, UICustomizationType)}; errors InvalidParameterException(400), NotAuthorizedException(403), OperationNotEnabledException(400), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500). UICustomizationType models UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate, CreationDate; the CSSUrl member and its URL form are recorded behavior only. Recorded behavior: the response carries a CSSUrl that is an absolute https URL to a hosted stylesheet, with a concrete, already-substituted CSS version in its path — AWS never returns a templating placeholder, and the host it names is a host that actually serves the stylesheet. For an EMULATOR the requirement is reachability: a URL the emulator announces must be an address the emulator is reached on, so that a client that follows it lands back on the emulator rather than leaving the endpoint under test.
Emulator: SetUICustomization answers HTTP 200 but the body's $.UICustomization.CSSUrl is 'https://<generated-id>.cloudfront.net/<poolId>/ALL/{{css_version}}/assets/CSS/custom-css.css' — graded host_not_own, i.e. a cloudfront.net host the emulator does not serve. The generated distribution id, the pool id and the port are per-run values and are not the requirement; the two divergences are (a) the announced HOST is not an address the emulator is reached on, and (b) the version segment is the literal, unexpanded template token '{{css_version}}' instead of the CSSVersion the call just produced (which the GetUICustomization response does substitute — see Cause 2 — so the two halves of the round trip disagree about the same URL).
Why: a client that uploads CSS and then fetches the returned CSSUrl to verify or render the hosted sign-in page leaves the emulator entirely: the request either escapes to the public internet or is refused at egress, and in neither case does it reach the emulator's stored CSS. Nothing about the hosted-UI stylesheet can be exercised end to end. The unexpanded '{{css_version}}' additionally makes the URL syntactically wrong for any consumer that caches or compares versions, and makes the Set and Get responses disagree for one and the same customization.
Fix: the SetUICustomization handler's serialization of UICustomizationType — specifically the CSSUrl minting helper it shares with GetUICustomization. The URL must be built from the address the emulator is served on (the same host the request arrived at), and the version segment must be filled in with the customization's current CSSVersion before the response is serialized, not left as a template token.
Traces: cognito-idp-set-ui-customization-id-pattern-edges#task#7 (cluster of 8 steps: cognito-idp-set-ui-customization-id-pattern-edges#task#7, cognito-idp-ui-customization-crud#task#4, cognito-idp-ui-customization-global-and-client#task#4, cognito-idp-ui-customization-global-and-client#task#6, cognito-idp-ui-customization-lifecycle#task#5, cognito-idp-ui-customization-lifecycle#task#7, cognito-idp-ui-customization-requires-domain#task#6, cognito-idp-ui-customization-round-trip#task#5).

=== Cause 2 of 2: GetUICustomization returns a CSSUrl on the same foreign CloudFront host ===
AWS: Smithy: GetUICustomization{UserPoolId (required, UserPoolIdType, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$), ClientId (ClientIdType, @length 1..128, pattern ^[\\w+]+$, @sensitive)} -> GetUICustomizationResponse{UICustomization (required, UICustomizationType)}; same error set as SetUICustomization (InvalidParameterException 400, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500). The CSSUrl member and its URL form are recorded behavior only: a read of a pool's (or app client's) UI customization returns the same absolute https stylesheet URL the write returned, on a host that serves it. For an emulator, that host must be the address the emulator is reached on.
Emulator: GetUICustomization answers HTTP 200 with $.UICustomization.CSSUrl = 'https://<generated-id>.cloudfront.net/<poolId>/ALL/<cssVersion>/assets/CSS/custom-css.css' — graded host_not_own. The version segment IS substituted here, which confirms the defect is confined to the announced host on this path (and shows the Set path's '{{css_version}}' is a separate omission in the same helper). The generated distribution id, pool id and version digits are per-run values and are not the requirement.
Why: the read path is where clients discover the stylesheet URL for an already-configured pool (including the ALL / global customization and per-client overrides). Following it leaves the endpoint under test, so hosted-UI styling cannot be fetched, diffed or asserted against the emulator at all, and a client cannot tell a pool with customization from one without by fetching the URL.
Fix: the GetUICustomization handler's serialization of UICustomizationType, via the same CSSUrl minting helper named in Cause 1: mint the URL against the emulator's own serving address instead of a synthesized cloudfront.net distribution host.
Traces: cognito-idp-set-ui-customization-id-pattern-edges#task#8 (cluster of 10 steps: cognito-idp-set-ui-customization-id-pattern-edges#task#8, cognito-idp-ui-customization-and-risk-configuration#task#6, cognito-idp-ui-customization-crud#task#5, cognito-idp-ui-customization-global-and-client#task#5, cognito-idp-ui-customization-global-and-client#task#7, cognito-idp-ui-customization-global-and-client#task#8, cognito-idp-ui-customization-lifecycle#task#6, cognito-idp-ui-customization-lifecycle#task#8, cognito-idp-ui-customization-requires-domain#task#7, cognito-idp-ui-customization-round-trip#task#6).

## Evidence
Replay summary for this run: trace_set_id simparity-wire-aws-v1, emulator_up true ("/__admin/health answered 200 and the :41027 data listener accepts"), fixtures_replayed 430, steps_total 3982, steps_passed 3768, steps_mismatched 154, steps_blocked 60, steps_errored 0, score_pct 94.6, divergence_count 40, bootstrap_signal false.

Cause 1 — fixture cognito-idp-set-ui-customization-id-pattern-edges, step task#7, operation SetUICustomization (service cognito-idp), verdict mismatch, expected_status 200, actual_status 200, affected_count 8, stub_path empty, owned_by empty.
Divergence key: service=cognito-idp|SetUICustomization|status=200->200|keys=$.UICustomization.CSSUrl
Replay detail verbatim: `$.UICustomization.CSSUrl: host_not_own (expected '<shaped-not-asserted>', got 'https://d8xe5nycfeyko.cloudfront.net/us-west-2_a06588671/ALL/{{css_version}}/assets/CSS/custom-css.css')`
Expected: HTTP 200 whose UICustomization.CSSUrl is an absolute https stylesheet URL on a host the emulator serves, with the version path segment carrying the customization's concrete CSSVersion. Fixed parts of the URL template: the scheme `https://`, and the path shape `/<UserPoolId>/<ClientId-or-ALL>/<CSSVersion>/assets/CSS/custom-css.css`. Variable parts taken from the request and the emulator's state: the host (must be the emulator's own serving address), the UserPoolId, the `ALL` / app-client segment, and the CSSVersion.
Actual: the host is a synthesized `d8xe5nycfeyko.cloudfront.net` (not an address the emulator is reached on — graded host_not_own), and the version segment is the literal template token `{{css_version}}`. `d8xe5nycfeyko`, `us-west-2_a06588671` and the listener port are per-run values and are not part of the requirement.
No status code or error code diverges on this step: both expected and actual are HTTP 200 and the body is otherwise correct — the divergence is confined to the announced URL.

Cause 2 — fixture cognito-idp-set-ui-customization-id-pattern-edges, step task#8, operation GetUICustomization (service cognito-idp), verdict mismatch, expected_status 200, actual_status 200, affected_count 10, stub_path empty, owned_by empty.
Divergence key: service=cognito-idp|GetUICustomization|status=200->200|keys=$.UICustomization.CSSUrl
Replay detail verbatim: `$.UICustomization.CSSUrl: host_not_own (expected '<shaped-not-asserted>', got 'https://d8xe5nycfeyko.cloudfront.net/us-west-2_a06588671/ALL/20261220074145/assets/CSS/custom-css.css')`
Expected: HTTP 200 whose UICustomization.CSSUrl is the same stylesheet URL the write returned, on a host the emulator serves.
Actual: the same foreign `*.cloudfront.net` host (host_not_own); the version segment `20261220074145` IS substituted on this path, unlike Cause 1. The distribution id, pool id and version digits are per-run values.

Cross-cause note: the two clusters share one minting helper and one symptom (an announced host the emulator does not serve), and together cover 18 replayed steps across 9 fixtures (cognito-idp-set-ui-customization-id-pattern-edges, cognito-idp-ui-customization-crud, cognito-idp-ui-customization-lifecycle, cognito-idp-ui-customization-global-and-client, cognito-idp-ui-customization-requires-domain, cognito-idp-ui-customization-round-trip, cognito-idp-ui-customization-and-risk-configuration).

## Steps to Reproduce
Cause 1 (SetUICustomization):
1. CreateUserPool, then CreateUserPoolDomain for that pool (the UI-customization fixtures configure a domain first).
2. Call SetUICustomization(UserPoolId=<poolId>) with a CSS body and no ClientId, so the customization applies to ALL app clients.
3. Read $.UICustomization.CSSUrl from the 200 response.
   Expected: an absolute https URL whose host is the address the emulator is reached on and whose version path segment is the concrete CSSVersion just assigned.
   Actual: `https://<generated>.cloudfront.net/<poolId>/ALL/{{css_version}}/assets/CSS/custom-css.css` — a host the emulator does not serve, with the template token `{{css_version}}` left unexpanded.
4. Issue an HTTP GET for that URL: it does not reach the emulator (it names a public cloudfront.net host), so the stored CSS is unreachable.

Cause 2 (GetUICustomization):
5. Call GetUICustomization(UserPoolId=<poolId>) for the same pool (and, for the per-client variants, with ClientId set).
6. Read $.UICustomization.CSSUrl from the 200 response.
   Expected: the same stylesheet URL, on a host the emulator serves.
   Actual: `https://<generated>.cloudfront.net/<poolId>/ALL/<cssVersion>/assets/CSS/custom-css.css` — the version is substituted, but the host is still a cloudfront.net address the emulator does not serve.

Replay reproduction: replay fixture cognito-idp-set-ui-customization-id-pattern-edges and inspect steps task#7 (Cause 1) and task#8 (Cause 2); the same divergence reproduces on cognito-idp-ui-customization-crud (task#4/task#5), cognito-idp-ui-customization-lifecycle (task#5-#8), cognito-idp-ui-customization-global-and-client (task#4-#8), cognito-idp-ui-customization-requires-domain (task#6/task#7), cognito-idp-ui-customization-round-trip (task#5/task#6) and cognito-idp-ui-customization-and-risk-configuration (task#6).
