Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-update-client-auth-session-validity-edges
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-update-client-auth-session-validity-edges cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-requires-domain cognito-idp-ui-customization-round-trip
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|UpdateUserPoolClient|2xx->2xx|$.UserPoolClient.AuthSessionValidity
Issue-Key: cognito-idp|DescribeUserPoolClient|2xx->2xx|$.UserPoolClient.AuthSessionValidity
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 0da5ee3097a0158f8b7f642fe10b10cacb311e5a

# cognito-idp: UpdateUserPoolClient validity and UI customization CSSUrl diverge

> _Note: this issue was identified against the code base at commit `0da5ee3097a0158f8b7f642fe10b10cacb311e5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserPoolClient

## Description
Four distinct causes in the cognito-idp emulator: two app-client write/read paths that report a value the request never set, and two hosted-UI customization responses that announce the CSS asset on the wrong kind of host. They are numbered; each must be closed before this issue is submitted.

Cause 1 of 4 — UpdateUserPoolClient discards an explicitly set AuthSessionValidity.
AWS: UpdateUserPoolClient applies AuthSessionValidity from the request and echoes the applied value in UserPoolClient.AuthSessionValidity. Smithy: AuthSessionValidity -> AuthSessionValidityType, integer @range min 3 max 15 (minutes); the upper edge 15 is a legal value and is stored, the default when the member is omitted is 3.
Emulator: the response reports AuthSessionValidity 3 — the default — for a client the request set to the maximum, so the request value is dropped on the write path.
Why: a client that raises the challenge-session window (so a user has longer to answer an MFA/challenge step) is told the raise happened while the emulator keeps the 3-minute default, and any session-timeout arithmetic a caller derives from the echoed value is wrong. It also makes the @range upper edge untestable.
Fix: the UpdateUserPoolClient handler's state write for AuthSessionValidity and the UserPoolClientType serializer that projects it. Related but NOT the same defect: open issue 20261029T184956Z-cognito-idp-app-client-reads-omit-validity-defaults.md covers AuthSessionValidity/TokenValidityUnits being OMITTED and RefreshTokenValidity defaulting to 0; here the member is present but carries the default instead of the requested value, and that issue does not carry these replay keys.
Traces: cognito-idp-update-client-auth-session-validity-edges#task#6.

Cause 2 of 4 — DescribeUserPoolClient reads the same client back with the default AuthSessionValidity.
AWS: DescribeUserPoolClient reports the stored AuthSessionValidity (15 in the recording), both immediately after the update and on a later read.
Emulator: reports 3 on both reads, confirming the value was never stored rather than merely mis-serialized on the update response.
Why: a client reading an app client back to verify or diff its configuration (IaC drift detection, a console-style settings view) sees a setting it did not configure and may re-apply it forever.
Fix: the app-client state record written by Update/CreateUserPoolClient, which DescribeUserPoolClient projects.
Traces: cognito-idp-update-client-auth-session-validity-edges#task#7 (2 recorded steps in this cluster, with task#9).

Cause 3 of 4 — SetUICustomization returns a CSSUrl on the emulator's own loopback data listener.
AWS: recorded behavior only (UICustomizationType models UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate, CreationDate — CSSUrl is not a modeled member). The recordings show SetUICustomization answering 200 with UICustomization.CSSUrl as an https URL on the service-managed hosted-UI asset distribution host (a *.cloudfront.net distribution domain, default port, no explicit port), whose path is /<userPoolId>/<clientId or ALL>/<cssVersion>/assets/CSS/custom-css.css. The requirement is the URL's form — https, a distribution host reachable by the client that the emulator actually serves the asset on, and the path segments naming the pool, the client scope and the stored CSS version — not the recording's literal distribution name or version stamp, which are per-run values.
Emulator: returns 'https://127.0.0.1:<ephemeral port>/<userPoolId>/<clientId>/<version>/assets/CSS/custom-css.css' — it announces the loopback address of its own data listener rather than a distribution host. The path segments are right; the host and port are not an address any client other than one on the emulator's own host can fetch. This is the same class as the already-open hosted-UI host issues (e.g. 20261229T150238Z-cognito-idp-elbv2-the-user-pool-s-hosted.md), none of which carries these replay keys.
Why: the hosted-UI/managed-login stylesheet is fetched by a browser or an integration from the URL this response hands back; a loopback URL with an ephemeral port cannot be fetched from anywhere else, so the customization can never be verified or rendered.
Fix: the CSSUrl composition in the SetUICustomization handler (the hosted-UI asset host the emulator publishes), not the UI-customization state itself.
Traces: cognito-idp-ui-customization-crud#task#4 (7 recorded steps in this cluster, including cognito-idp-ui-customization-global-and-client#task#4/#task#6, cognito-idp-ui-customization-lifecycle#task#5/#task#7, cognito-idp-ui-customization-requires-domain#task#6, cognito-idp-ui-customization-round-trip#task#5).

Cause 4 of 4 — GetUICustomization returns the same loopback CSSUrl on the read path.
AWS: GetUICustomization answers 200 with the CSSUrl of the stored customization, in the same form as cause 3 (here for the pool-wide 'ALL' client scope).
Emulator: serves 'https://127.0.0.1:<ephemeral port>/<userPoolId>/ALL/<version>/assets/CSS/custom-css.css'.
Why: as cause 3, on the path a client actually uses to discover an existing customization's stylesheet.
Fix: the same host composition, applied by the GetUICustomization handler/serializer — it must be fixed on the read path too, not only where the customization is written.
Traces: cognito-idp-ui-customization-lifecycle#task#6 (3 recorded steps in this cluster, with cognito-idp-ui-customization-lifecycle#task#8 and cognito-idp-ui-customization-requires-domain#task#7).

## Evidence
Cause 1 — UpdateUserPoolClient, cognito-idp-update-client-auth-session-validity-edges#task#6 (200 -> 200): $.UserPoolClient.AuthSessionValidity expected 15, got 3.

Cause 2 — DescribeUserPoolClient, cognito-idp-update-client-auth-session-validity-edges#task#7 (200 -> 200, also task#9): $.UserPoolClient.AuthSessionValidity expected 15, got 3.

Cause 3 — SetUICustomization, cognito-idp-ui-customization-crud#task#4 (200 -> 200, 7 steps): $.UICustomization.CSSUrl expected 'https://<distribution>.cloudfront.net/<poolId>/<clientId>/<cssVersion>/assets/CSS/custom-css.css' (recorded: https://dpp0gtxikpq3y.cloudfront.net/us-west-2_395e4ca3f/d302b8bc31ed4b3aabb70cc07e/{{css_version}}/assets/CSS/custom-css.css), got 'https://127.0.0.1:34151/us-west-2_395e4ca3f/d302b8bc31ed4b3aabb70cc07e/20261230020857/assets/CSS/custom-css.css'. The distribution name, port and version stamp are per-run; the divergence is that the host announced is the emulator's loopback data listener instead of a fetchable asset-distribution host.

Cause 4 — GetUICustomization, cognito-idp-ui-customization-lifecycle#task#6 (200 -> 200, 3 steps): $.UICustomization.CSSUrl expected 'https://dpp0gtxikpq3y.cloudfront.net/us-west-2_48b091528/ALL/20260907020800/assets/CSS/custom-css.css', got 'https://127.0.0.1:34015/us-west-2_48b091528/ALL/20261230020831/assets/CSS/custom-css.css'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay cognito-idp-update-client-auth-session-validity-edges step task#6 — UpdateUserPoolClient with AuthSessionValidity=15 — and read UserPoolClient.AuthSessionValidity from the response.
3. Cause 2: replay steps task#7 and task#9 of the same fixture (DescribeUserPoolClient) and read AuthSessionValidity back.
4. Cause 3: replay cognito-idp-ui-customization-crud step task#4 (SetUICustomization with CSS for a specific app client) and inspect UICustomization.CSSUrl's scheme, host and port.
5. Cause 4: replay cognito-idp-ui-customization-lifecycle step task#6 (GetUICustomization for the pool-wide 'ALL' scope) and inspect the same field.
