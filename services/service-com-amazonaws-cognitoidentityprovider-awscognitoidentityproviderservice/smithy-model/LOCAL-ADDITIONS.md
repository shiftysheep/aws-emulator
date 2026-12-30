# Local additions to the Smithy model snapshot

`com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json`
in this directory is a snapshot of the published Amazon Cognito user pools model
and is kept EXACTLY as shipped: it is a third-party artefact consumed at build
time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a
reader of the crate's source and lost on the next refresh of the snapshot.

Two things this service carries on the wire differ from that snapshot: members
a recorded response carries that a shape's member list lacks, and values a
modelled operation accepts that an enumerated type's value list lacks. Each shape concerned is declared in this crate's own source instead, from a
small overlay model beside the snapshot
(`local-additions.json`), so the declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no
hand-written schema and no hand-written serializer. The same mechanism is used by
`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`
(`smithy-model/local-additions.json` + `src/ops/types/image_types.rs`) and, for
an enumerated type's value set, by
`services/service-com-amazonaws-iot-awsiotservice`.
## `UICustomizationType.CSSUrl`

- **What AWS does**: every answer that renders a classic hosted UI customization
  holding a style sheet publishes WHERE that style sheet is served, beside the
  `CSSVersion` it is published under. `GetUICustomization` and
  `SetUICustomization` both report `UICustomization.CSSUrl`, a URL under the
  pool's hosted UI asset distribution addressing the stored document of that
  level at that version. A browser rendering the hosted UI fetches the style
  sheet from it; without it the customization appears not to have been applied.
- **What the snapshot declares**: `UICustomizationType` with `UserPoolId`,
  `ClientId`, `ImageUrl`, `CSS`, `CSSVersion`, `LastModifiedDate` and
  `CreationDate`, and no member for the style sheet's location.
- **Where it is declared**: `src/ops/types/ui_customization_wire.rs`, generated
  from `local-additions.json`, which restates the shape with that member beside
  the seven the snapshot declares, each against the snapshot's own target.
  `src/ops/types/shared_types.rs` — rendered from the snapshot — therefore
  declares every other multi-operation shape but not this one, and `types/mod.rs`
  re-exports the local declaration like any other, so `UICustomizationType`
  resolves unchanged wherever it is named.
- **What the member carries**: the locator of the document the level has STORED
  (`crate::state::hosted_css_url`), rooted at the endpoint of this emulator the
  request reached and falling back to the pool's hosted UI asset domain — the
  same authority `DescribeUserPoolDomain` reports as
  `DomainDescription.CloudFrontDistribution`. A level holding no style sheet
  publishes no locator.

## `UserImportJobType.LogGroupName`

- **What AWS does**: every read of a user import job whose import has been
  started reports the CloudWatch Logs group that job's results are vended under,
  named for the pool whose users it imports —
  `/aws/cognito/userpools/<user pool id>/<pool name>`. The job itself carries
  only the three counters and a completion message, so that group is where a
  client learns which row of its CSV file earned which outcome, which is the
  documented way to debug an import.
- **What the snapshot declares**: `UserImportJobType` with `JobName`, `JobId`,
  `UserPoolId`, `PreSignedUrl`, `CreationDate`, `StartDate`, `CompletionDate`,
  `Status`, `CloudWatchLogsRoleArn`, `ImportedUsers`, `SkippedUsers`,
  `FailedUsers`, `CompletionMessage` and `PasswordHashingAlgorithm`, and no
  member for the group those results are vended under.
- **Where it is declared**: `src/ops/types/user_import_job_wire.rs`, generated
  from `local-additions.json`, which restates the shape with that member beside
  the fourteen the snapshot declares, each against the snapshot's own target.
  `src/ops/types/shared_types.rs` — rendered from the snapshot — therefore
  declares every other multi-operation shape but not this one, and `types/mod.rs`
  re-exports the local declaration like any other, so `UserImportJobType`
  resolves unchanged wherever it is named.
- **What the member carries**: the group the job's import results are delivered
  into (`crate::state::user_import_log_group`), recorded on the job when its
  import is STARTED, so the group a job reports and the group its per-row reports
  are readable in are one group. A job that has not been started has logged
  nothing and reports none. The member targets the snapshot's own open
  `StringType`, because nothing publishes a value set for it.

## `RestorationDescriptionType.TriggerTimestamp`

- **What AWS does**: every listed point-in-time recovery of a user pool reports the
  END of the period of changes it reverts, beside the recovery point it reverts
  them to. `ListPointInTimeRecoveries` answers each `Restorations` entry with
  `TriggerTimestamp`, which the detailed shape documents as "the end of the period
  of changes that the recovery reverts ... the recovery reverts changes to user
  data that occurred between `RestoreTimestamp` and `TriggerTimestamp`"
  (`RestorationType.TriggerTimestamp`). Without it a client reading the listing
  knows one end of that window and not the other, so it cannot say what a recovery
  covers.
- **What the snapshot declares**: `RestorationDescriptionType` with `RestoreId`,
  `RestoreStatus` and `RestoreTimestamp`, and no member for the end of the period.
- **Where it is declared**: `src/ops/types/restoration_description_wire.rs`,
  generated from `local-additions.json`, which restates the shape with that member
  beside the three the snapshot declares, each against the snapshot's own target
  (`RestoreIdType`, `RestoreStatusType` and the `DateType` the two other date
  members target, all restated here with the snapshot's own constraints and value
  set). `src/ops/types/list_point_in_time_recoveries_types.rs` — rendered from the
  snapshot — therefore declares the listing's input and output but not this shape,
  and `types/mod.rs` re-exports the local declaration like any other, so
  `RestorationDescriptionType` resolves unchanged wherever it is named.
- **What the member carries**: the instant the recovery was INITIATED, stored on
  the recovery record (`crate::state::Restoration::trigger_timestamp`) and rendered
  by the same reader that renders the rest of the summary, so the window a listing
  reports and the window a describe of that recovery reports are one window.

## `ExplicitAuthFlowsType.ALLOW_CLIENT_TOKEN_AUTH`

- **What AWS does**: an app client is configured for the machine-to-machine (M2M)
  authorization grant by enabling that flow. `GetClientToken`'s own documentation
  states the requirement: "you must configure the app client with a client secret
  and enable the `ALLOW_CLIENT_TOKEN_AUTH` authentication flow. The
  `ALLOW_CLIENT_TOKEN_AUTH` flow is mutually exclusive with user authentication
  flows. It must be the only authentication flow that you configure for the app
  client."
- **What the snapshot declares**: `ExplicitAuthFlowsType` without that value, so
  the two halves of the snapshot disagree and the enumerated type is the narrower
  one. Taken literally, the only configuration a modelled operation requires
  would be refused as naming a value that does not exist, and this service's whole
  client-credentials surface — `GetClientToken`, the app client's secrets, the
  resource-server scopes an M2M token carries — would be unreachable.
- **Where it is declared**: `local-additions.json` restates
  `ExplicitAuthFlowsType` with every value the snapshot declares plus that one,
  and restates `CreateUserPoolClientRequest` and `UpdateUserPoolClientRequest` —
  the two inputs that reach it — against the snapshot's own targets, so every
  length, pattern, range and default is captured exactly as the snapshot spells
  it. `src/ops/types/create_user_pool_client_types.rs` and
  `update_user_pool_client_types.rs` name that overlay as their model, and
  `src/ops/types/client_auth_flow_wire.rs` carries the value list this crate
  states the admissible set from, so the set the framework validates against and
  the set a refusal names are one set.
- **What still refuses**: the documented exclusivity. A request naming that flow
  beside any other is refused with `InvalidParameterException`
  (`crate::ops::create_user_pool_client`, `crate::ops::update_user_pool_client`),
  and a value no declaration names is still refused by the framework's own enum
  constraint.

## `OAuthFlowType.jwt_bearer`

- **What AWS does**: `AllowedOAuthFlows` carries "the OAuth grant types that you
  want your app client to generate for clients in managed login authentication"
  (`CreateUserPoolClient.AllowedOAuthFlows`), and the endpoint refuses a value
  outside the admitted set by enumerating that set — the enumeration an app-client
  write answers with names FOUR grants, the three the snapshot declares and the
  JWT-bearer assertion grant `jwt_bearer`.
- **What the snapshot declares**: `OAuthFlowType` with `code`, `implicit` and
  `client_credentials` only, so taken literally the endpoint would refuse a grant
  it accepts as naming a value that does not exist, and every refusal of an
  unadmitted value would misreport the admitted set to the caller that reads it.
- **Where it is declared**: `local-additions.json` restates `OAuthFlowType` with
  every value the snapshot declares plus that one — beside the
  `CreateUserPoolClientRequest` and `UpdateUserPoolClientRequest` it already
  restates for `ExplicitAuthFlowsType`, which are the two inputs that reach it —
  and `src/ops/types/oauth_grant_wire.rs` carries the value list this crate states
  the admissible set from, so the set the framework validates against and the set
  a refusal names are one set. `OAuthFlowsType` keeps the snapshot's own
  `@length 0..3`.
- **What still refuses**: the documented exclusivity of the machine-to-machine
  grant — "you must add `client_credentials` as the only allowed OAuth flow" — and
  a value no declaration names, which the framework's own enum constraint refuses.

## What else is in the overlay

Only the shapes those member lists target, and only as much of each as codegen
reads: the strings, integers, lists and enumerated types with the constraint and
default traits the snapshot spells for them, and the timestamp the date
members target. A structure reached only as a NESTED member
(`TokenValidityUnitsType`, `AnalyticsConfigurationType`,
`RefreshTokenRotationType`) is declared as the structure it is with no member of
it restated: codegen takes a nested shape's member list from that shape's own
Rust type, generated from the snapshot in `src/ops/types/shared_types.rs`.
`CSSUrl` targets the same `ImageUrlType` the other locator of its shape does.

`tests/all/hosted_ui_css_locator.rs`, `tests/all/hosted_ui_asset_domain.rs` and
`tests/all/hosted_ui_asset_endpoint.rs` pin the CSS locator on the wire;
`tests/all/user_import_job_report.rs` pins the import job's log group on the wire;
`tests/all/point_in_time_recovery.rs` pins the listed recovery's
`TriggerTimestamp` on the wire;
`tests/all/explicit_auth_flows.rs` pins the admitted flow set and the exclusivity
rule, `tests/all/oauth_grant_value_set.rs` pins the admitted OAuth grant set and
the set an app-client refusal states, and `tests/all/stated_enum_value_set_order.rs` pins the set a refusal
states. If the snapshot is ever refreshed WITH
either addition, the local declaration should give way to the modelled one:
delete the local file and its overlay entry and let the rendered module declare
it again.
