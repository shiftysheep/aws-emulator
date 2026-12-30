// SPDX-License-Identifier: CC0-1.0

//! WHICH page the deep link an action's state carries names, and on WHOSE host.
//!
//! The rule under test: `ActionState$entityUrl` is the action type's published
//! `entityUrlTemplate` RESOLVED for the action and the read — the console substitution point
//! (`{Console}`), the one point whose AUTHORITY this service composes rather than reports, to
//! the endpoint the reading request reached this emulator at, `{Region}` to the Region read
//! for, and every `{Config:<property>}` reference to the action's configuration value for that
//! property — so the reported link carries the published page's own fixed path, query and
//! fragment on an origin a follower of the link can dial, and never on a console host of
//! AWS's own. A template that names its OWN host — a partner's page, or one a caller
//! registered — keeps that host, because that text is reported rather than composed, and an
//! action type publishing no template reports no link at all. The TEMPLATE a listing publishes
//! is the other end and carries both points as they stand, because that text is a template its
//! reader resolves rather than a link this service hands the caller.
//!
//! The rows span what the rule generalises over: the action type (a source, an invoke, a
//! deploy, an approval gate that publishes no template, a partner integration whose template
//! names the partner's own host, and ones the CALLER registered, whose template names its
//! system in each of the three forms a URL reference can take plus one that names the
//! console), the configuration values its references resolve to, the Region the state is read
//! in — across three partitions — and the endpoint the reading request addressed (an address
//! with a port, a loopback name, a bracketed IPv6 literal, one of AWS's own hostnames on an
//! emulator served at a port, an in-process caller on a served emulator, and an emulator
//! served on no port at all), which is the authority the link follows.
//!
//! Every assertion goes through the router, and every published template is read back out of
//! `ListActionTypes` rather than written out here: what is asserted is that the state resolves
//! the PUBLISHED template for the action, with the rows the issue cited pinned to the page
//! they must report on that origin.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{build_stage, source_stage, Emulator, ROLE_ARN};

/// The scheme every address under test is dialled over: both the AWS management console and
/// every listener of this emulator are served over HTTPS and nothing else.
const CONSOLE_SCHEME: &str = "https://";

/// The two substitution points a published settings template writes for the console a link
/// opens in and the Region that console is read in, which the link an action's state reports
/// is the resolution of.
///
/// Source: the templates `ListActionTypes` publishes and `CreateCustomActionType` accepts,
/// written out here rather than read off the implementation.
const CONSOLE_POINT: &str = "{Console}";
const REGION_POINT: &str = "{Region}";

/// The AWS management console base of a Region's partition, written out here rather than
/// read off the implementation.
///
/// NEITHER end of a template carries it: a listing publishes the console as the `{Console}`
/// point its reader resolves, and the link an action's state reports is that point resolved
/// onto the endpoint the read reached this emulator at — so this is the host every assertion
/// below states a reported link does NOT name, which is the rule this suite is about.
///
/// Source: the console host of each partition whose Regions carry a label prefix of their own
/// — `console.amazonaws.cn` for the China Regions (`cn-`) and `console.amazonaws-us-gov.com`
/// for the GovCloud Regions (`us-gov-`) — and `console.aws.amazon.com` for every Region of
/// the commercial partition.
pub(crate) fn console_base(region: &str) -> String {
    let host = if region.starts_with("cn-") {
        "console.amazonaws.cn"
    } else if region.starts_with("us-gov-") {
        "console.amazonaws-us-gov.com"
    } else {
        "console.aws.amazon.com"
    };
    format!("{CONSOLE_SCHEME}{host}")
}

/// The zones AWS publishes its own service endpoints in: a client on the machine this
/// emulator runs on resolves none of them, so a read addressed to such a host states no
/// address of this emulator and is answered the endpoint the emulator itself is published at.
const AWS_ENDPOINT_ZONES: [&str; 2] = [".amazonaws.com", ".amazonaws.com.cn"];

/// The origin a link this emulator RESOLVES for the caller to follow opens on, for a read
/// addressed to `host` on an emulator published at `base` — written out here rather than read
/// off the implementation.
///
/// Source: the order every address this emulator announces is read in — the endpoint the
/// reading request itself addressed, when that names an address of this emulator rather than
/// one of AWS's own ([`AWS_ENDPOINT_ZONES`]); otherwise the endpoint this emulator is
/// published at; otherwise the base an emulator served on no port at all names
/// (`smithy_server_runtime::UNSERVED_URL_BASE`).
pub(crate) fn announced_origin(base: Option<&str>, host: Option<&str>) -> String {
    let served = base.unwrap_or(smithy_server_runtime::UNSERVED_URL_BASE);
    let reached = host.filter(|host| {
        !AWS_ENDPOINT_ZONES
            .iter()
            .any(|zone| host.trim_end_matches('.').ends_with(zone))
    });
    let authority = match reached {
        Some(reached) => reached,
        None => served
            .split_once("://")
            .map_or(served, |(_scheme, authority)| authority),
    };
    format!("{CONSOLE_SCHEME}{}", authority.trim_end_matches('/'))
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The base URL the emulator publishes, when it is served on a port.
    base: Option<&'static str>,
    /// The endpoint the reading request addressed.
    host: Option<&'static str>,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The `ActionTypeId` of the action under test, and the owner filter the listing
    /// reports it under.
    category: &'static str,
    owner: &'static str,
    provider: &'static str,
    /// The action's own configuration — what the template's references resolve to.
    configuration: Value,
    /// Whether the action takes the source stage's artifact (its action type's
    /// `inputArtifactDetails` minimum).
    input_artifact: bool,
    /// The `entityUrlTemplate` to REGISTER the action type with, for a row whose owner is
    /// `Custom` — the template text is the caller's, so the forms a `UrlTemplate` may take
    /// are a row's to vary. `None` for an action type the service publishes itself.
    registered_template: Option<&'static str>,
    /// The link the row's read must report, written out in full — with the console point
    /// [`CONSOLE_POINT`] standing for the origin the read is answered on, which the
    /// assertion resolves for the row ([`announced_origin`]). `None` for a row that is
    /// asserted against the published template alone.
    expected_url: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // The two action types the issue cited, each pinned to the link it must report.
        Row {
            case: "a CodeCommit source read on the loopback data port",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-west-2",
            category: "Source",
            owner: "AWS",
            provider: "CodeCommit",
            configuration: json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "{Console}/codesuite/codecommit/repositories/etl-repo/browse/main\
                 ?region=us-west-2",
            ),
        },
        Row {
            case: "a Lambda invoke read through a loopback name",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform", "UserParameters": "{}"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some("{Console}/lambda/home?region=us-east-1#/functions/transform"),
        },
        // An action type the issue did not cite, whose template carries its reference in a
        // path segment and the Region in the query.
        Row {
            case: "an S3 deploy read over an IPv6 loopback",
            base: None,
            host: Some("[::1]:9297"),
            region: "eu-west-2",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({
                "BucketName": "deploy-target",
                "Extract": "true",
                "ObjectKey": "app/release.zip",
            }),
            input_artifact: true,
            registered_template: None,
            expected_url: Some("{Console}/s3/buckets/deploy-target?region=eu-west-2"),
        },
        // The same deploy action in a CHINA Region: the Region is the template's own
        // substitution point, while the origin the link opens on is the endpoint the read
        // arrived at, whatever partition the Region belongs to.
        Row {
            case: "an S3 deploy read in a China Region",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "cn-north-1",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({"BucketName": "deploy-target", "Extract": "true"}),
            input_artifact: true,
            registered_template: None,
            expected_url: Some("{Console}/s3/buckets/deploy-target?region=cn-north-1"),
        },
        // And in a GOVCLOUD Region, read by an in-process caller on an emulator served on
        // no port at all: the origin a link opens on is the address this emulator answers
        // that read on, which for such a caller is the base it publishes for itself.
        Row {
            case: "a Lambda invoke read in a GovCloud Region on an unserved emulator",
            base: None,
            host: None,
            region: "us-gov-west-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "{Console}/lambda/home?region=us-gov-west-1#/functions/transform",
            ),
        },
        // A read that addressed one of AWS's OWN hostnames on an emulator served at a port:
        // that host is no address of this emulator, so the link opens on the port this
        // emulator is served at instead.
        Row {
            case: "a Lambda invoke read at an AWS hostname on a served emulator",
            base: Some("https://127.0.0.1:9443"),
            host: Some("codepipeline.us-west-2.amazonaws.com"),
            region: "us-west-2",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some("{Console}/lambda/home?region=us-west-2#/functions/transform"),
        },
        Row {
            case: "a Step Functions invoke on an emulator served at its data port",
            base: Some("https://127.0.0.1:9443"),
            host: None,
            region: "ap-southeast-1",
            category: "Invoke",
            owner: "AWS",
            provider: "StepFunctions",
            configuration: json!({
                "StateMachineArn": "arn:aws:states:ap-southeast-1:000000000000:stateMachine:etl",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // A partner integration, whose published template names the PARTNER's own host: that
        // text is the partner's own, so the link reports it as published — the console point
        // is the only one a reported link resolves an authority for.
        Row {
            case: "a GitHub source action, whose template names the partner's host",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Source",
            owner: "ThirdParty",
            provider: "GitHub",
            configuration: json!({
                "Owner": "an-org",
                "Repo": "etl",
                "Branch": "release",
                "OAuthToken": "token",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: Some("https://github.com/an-org/etl/tree/release"),
        },
        Row {
            case: "an approval gate, whose action type publishes no template",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "us-east-1",
            category: "Approval",
            owner: "AWS",
            provider: "Manual",
            configuration: json!({"CustomData": "ship it"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // The three forms a registered `UrlTemplate` can name its system in — a scheme and
        // an authority, an authority alone, and a reference with neither — plus one naming
        // the console, whose console point a reported link resolves the way a published
        // template's own does.
        Row {
            case: "a registered template naming a scheme and a host, served on no port",
            base: None,
            host: None,
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_1",
            configuration: json!({"JobName": "nightly"}),
            input_artifact: false,
            registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("https://ci.example.test/jobs/nightly/runs"),
        },
        Row {
            case: "a registered template naming a host and no scheme",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_2",
            configuration: json!({"JobName": "weekly"}),
            input_artifact: false,
            registered_template: Some("//ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("//ci.example.test/jobs/weekly/runs"),
        },
        Row {
            case: "a registered template naming a path and no host at all",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_3",
            configuration: json!({"JobName": "hourly"}),
            input_artifact: false,
            registered_template: Some("jobs/{Config:JobName}/runs"),
            expected_url: Some("jobs/hourly/runs"),
        },
        Row {
            case: "a registered template naming the console and the Region",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "ap-northeast-1",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_4",
            configuration: json!({"JobName": "nightly-2"}),
            input_artifact: false,
            registered_template: Some(
                "{Console}/codesuite/settings/{Config:JobName}?region={Region}",
            ),
            expected_url: Some(
                "{Console}/codesuite/settings/nightly-2?region=ap-northeast-1",
            ),
        },
    ]
}

/// The action under test, as a declared action of its own stage.
fn action_of(row: &Row) -> Value {
    let mut action = json!({
        "name": "Subject",
        "actionTypeId": {
            "category": row.category,
            "owner": row.owner,
            "provider": row.provider,
            "version": "1",
        },
        "configuration": row.configuration,
    });
    if row.input_artifact {
        action["inputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    if row.category == "Source" {
        action["outputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    action
}

/// The declaration the row's action is read out of, and the stage the state reports it
/// under: a source action is the pipeline's own source stage, and any other action acts on
/// what a source stage before it fetched (`state::validate_declaration` holds a
/// declaration to both).
fn declaration_of(row: &Row, name: &str) -> (Value, usize) {
    let (stages, stage_index) = if row.category == "Source" {
        (
            vec![
                json!({"name": "Source", "actions": [action_of(row)]}),
                build_stage("Build", 1),
            ],
            0,
        )
    } else {
        (
            vec![
                source_stage("Source"),
                json!({"name": "Subject", "actions": [action_of(row)]}),
            ],
            1,
        )
    };
    (
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": "my-bucket"},
            "stages": stages,
        }),
        stage_index,
    )
}

/// `template` with every `{Config:<property>}` reference replaced by `configuration`'s value
/// for that property, and nothing else filled in.
///
/// A published template carries the console and the Region as the two points its reader
/// resolves, so WHERE the link opens and which Region it names is [`reported_from`]'s
/// question.
pub(crate) fn resolved(template: &str, configuration: &Value) -> String {
    let mut link = template.to_string();
    for (property, value) in configuration.as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        link = link.replace(&format!("{{Config:{property}}}"), value);
    }
    link
}

/// The link an action's state must report for the template a listing publishes for its action
/// type: that template with the action's own references filled in ([`resolved`]), its console
/// point opened on `origin` — the endpoint the read reached this emulator at
/// ([`announced_origin`]) — and its Region point naming `region`, the Region the state is read
/// for.
///
/// A published template that names its own host carries neither point, so it is reported as
/// published — which is the other half of the rule.
pub(crate) fn reported_from(
    template: &str,
    configuration: &Value,
    region: &str,
    origin: &str,
) -> String {
    resolved(template, configuration)
        .replace(CONSOLE_POINT, origin)
        .replace(REGION_POINT, region)
}

/// The `entityUrlTemplate` the listing publishes for one action type in `region`, or
/// `None` when that action type publishes none.
async fn published_template(emulator: &Emulator, row: &Row) -> Option<String> {
    let catalog = emulator
        .ok_addressed(
            row.region,
            row.host,
            "ListActionTypes",
            &json!({"actionOwnerFilter": row.owner}),
        )
        .await;
    catalog["actionTypes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| {
            entry["id"]["category"] == json!(row.category)
                && entry["id"]["provider"] == json!(row.provider)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the listing publishes the action type under test, got {catalog}",
                row.case
            )
        })["settings"]["entityUrlTemplate"]
        .as_str()
        .map(str::to_string)
}

/// Register the row's action type when the CALLER owns it, with the template the row
/// names.
async fn register_if_custom(emulator: &Emulator, row: &Row) {
    let Some(template) = row.registered_template else {
        return;
    };
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreateCustomActionType",
            &json!({
                "category": row.category,
                "provider": row.provider,
                "version": "1",
                "settings": {
                    "entityUrlTemplate": template,
                },
                "configurationProperties": [{
                    "name": "JobName",
                    "required": true,
                    "key": true,
                    "secret": false,
                    "queryable": false,
                }],
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
}

/// The `entityUrl` the stored pipeline `pipeline` reports for the row's action, read at the
/// endpoint `host`.
async fn link_read_at(
    emulator: &Emulator,
    row: &Row,
    pipeline: &str,
    host: Option<&str>,
) -> Option<String> {
    let (_declaration, stage_index) = declaration_of(row, pipeline);
    let state = emulator
        .ok_addressed(
            row.region,
            host,
            "GetPipelineState",
            &json!({"name": pipeline}),
        )
        .await;
    state["stageStates"][stage_index]["actionStates"][0]
        .get("entityUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `entityUrl` the row's pipeline reports for its action under test, and the template
/// the listing publishes for that action type.
async fn reported_link(
    emulator: &Emulator,
    row: &Row,
    pipeline: &str,
) -> (Option<String>, Option<String>) {
    let (declaration, _stage_index) = declaration_of(row, pipeline);
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreatePipeline",
            &json!({"pipeline": declaration}),
        )
        .await;
    let template = published_template(emulator, row).await;
    let reported = link_read_at(emulator, row, pipeline, row.host).await;
    (reported, template)
}

#[tokio::test]
async fn an_action_state_links_the_page_its_action_types_template_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Emulator::served_at(row.base);
        register_if_custom(&emulator, &row).await;

        let pipeline = format!("linked-{index}");
        let (reported, template) = reported_link(&emulator, &row, &pipeline).await;

        let Some(template) = template else {
            assert_eq!(
                reported, None,
                "case {:?}: the action type publishes no template, so the state reports no \
                 link, got {reported:?}",
                row.case
            );
            continue;
        };

        let origin = announced_origin(row.base, row.host);
        let expected = reported_from(&template, &row.configuration, row.region, &origin);
        assert!(
            !expected.contains("{Config:")
                && !expected.contains(REGION_POINT)
                && !expected.contains(CONSOLE_POINT),
            "case {:?}: every reference of the published template is resolved by the \
             action's configuration, the Region read for and the endpoint the read arrived \
             at, got {expected:?}",
            row.case
        );
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {:?}: expected the published template resolved for the action \
             ({expected:?}), got {reported:?}",
            row.case
        );
        // The rows the issue cited, and the ones whose template this suite registered,
        // also state the whole link they must report.
        if let Some(pinned) = row.expected_url {
            let pinned = pinned.replace(CONSOLE_POINT, &origin);
            assert_eq!(
                reported.as_deref(),
                Some(pinned.as_str()),
                "case {:?}: expected {pinned:?}, got {reported:?}",
                row.case
            );
        }
        // And a link this service COMPOSES an authority for opens on the endpoint this read
        // reached the emulator at, so a follower of it dials this emulator; a template
        // naming its own host keeps that host, and neither names a console of AWS's own.
        let link = reported.unwrap_or_default();
        assert_eq!(
            link.starts_with(&origin),
            template.contains(CONSOLE_POINT),
            "case {:?}: a link resolved from the console point opens on the endpoint the \
             read arrived at ({origin}) and one the provider's own text names does not, \
             got {link:?} for {template:?}",
            row.case
        );
        let console = console_base(row.region);
        assert!(
            !link.contains(&console),
            "case {:?}: no part of a reported link is a console host of AWS's own \
             ({console}), got {link:?}",
            row.case
        );
    }
}

/// RULE, read as the invariant it exists for: the link an action's state reports resolves a
/// template's console point onto the endpoint the reading request reached this emulator at, so
/// ONE stored action read at several endpoints reports the published page's own path, query
/// and fragment on EACH of those origins — never on a console host of AWS's own — while a
/// template naming its own host reports that host unchanged at every one of them.
///
/// The rows differ along what the rule generalises over: the page the action type's template
/// lays out (one that names no configuration property at all, one that names two in its path,
/// one that carries its reference in a fragment, and a registered one naming its own system)
/// and the endpoint the read arrives at (an address with a port, a loopback name, a bracketed
/// IPv6 literal, one of AWS's own hostnames, and an in-process caller that addressed none).
#[tokio::test]
async fn a_reported_link_opens_on_the_endpoint_the_read_arrived_at() {
    // The Region every call below is signed for, which the pages carry in their own query.
    const REGION: &str = "us-west-2";
    // The endpoints one stored pipeline is read at.
    let endpoints: [Option<&str>; 5] = [
        Some("127.0.0.1:37915"),
        Some("localhost:9297"),
        Some("[::1]:9297"),
        Some("codepipeline.us-west-2.amazonaws.com"),
        None,
    ];
    // One page under test: the action type that publishes it and the link it must report,
    // with the console point standing for the origin the read is answered on.
    struct Page {
        case: &'static str,
        category: &'static str,
        provider: &'static str,
        /// The template to register, for a page whose action type the CALLER owns.
        registered_template: Option<&'static str>,
        configuration: Value,
        expected: String,
    }
    let rows: [Page; 4] = [
        Page {
            case: "an S3 source, whose page names no configuration property",
            category: "Source",
            provider: "S3",
            registered_template: None,
            configuration: json!({"S3Bucket": "source-bucket", "S3ObjectKey": "app/source.zip"}),
            expected: format!("{CONSOLE_POINT}/s3/home?region={REGION}#"),
        },
        Page {
            case: "a CodeCommit source, whose page names two of them in its path",
            category: "Source",
            provider: "CodeCommit",
            registered_template: None,
            configuration: json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
            expected: format!(
                "{CONSOLE_POINT}/codesuite/codecommit/repositories/etl-repo/browse/main\
                 ?region={REGION}"
            ),
        },
        Page {
            case: "a Lambda invoke, whose page carries its reference in a fragment",
            category: "Invoke",
            provider: "Lambda",
            registered_template: None,
            configuration: json!({"FunctionName": "transform"}),
            expected: format!("{CONSOLE_POINT}/lambda/home?region={REGION}#/functions/transform"),
        },
        Page {
            case: "a registered action type naming its own host",
            category: "Test",
            provider: "Nightly-Suite_5",
            registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
            configuration: json!({"JobName": "nightly"}),
            expected: "https://ci.example.test/jobs/nightly/runs".to_string(),
        },
    ];

    let emulator = Emulator::served_at(None);
    for (index, page) in rows.into_iter().enumerate() {
        let Page {
            case,
            category,
            provider,
            registered_template,
            configuration,
            expected,
        } = page;
        let row = Row {
            case,
            base: None,
            host: None,
            region: REGION,
            category,
            owner: if registered_template.is_some() {
                "Custom"
            } else {
                "AWS"
            },
            provider,
            configuration,
            input_artifact: false,
            registered_template,
            expected_url: None,
        };
        register_if_custom(&emulator, &row).await;
        let pipeline = format!("console-{index}");
        let (declaration, _stage_index) = declaration_of(&row, &pipeline);
        emulator
            .ok_addressed(
                REGION,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;

        for host in endpoints {
            let link = link_read_at(&emulator, &row, &pipeline, host)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?} at {host:?}: this action type publishes a page, so \
                         the state reports a link"
                    )
                });
            // The emulator of this case is served on no port, so the origin is the endpoint
            // the read itself addressed, and the base it publishes for itself for a read
            // that addressed one of AWS's own hosts or none at all.
            let origin = announced_origin(None, host);
            let expected = expected.replace(CONSOLE_POINT, &origin);
            assert_eq!(
                link, expected,
                "case {case:?} at {host:?}: expected the published page on the origin this \
                 read is answered at ({expected:?}), got {link:?}"
            );
            assert!(
                !link.contains(&console_base(REGION)),
                "case {case:?} at {host:?}: a reported deep link names an origin a follower \
                 of it can dial, never a console host of AWS's own, got {link:?}"
            );
        }
    }
}

/// RULE, read in the other direction: the Region the state is read FOR is the Region the
/// template's own `{Region}` point carries — so one stored action read in several Regions names
/// each Region's own page, while the origin every one of those links opens on is the endpoint
/// the read reached this emulator at, whatever partition the Region belongs to.
#[tokio::test]
async fn the_region_the_state_is_read_for_is_the_one_the_link_names() {
    let emulator = Emulator::served_at(None);
    /// The row under test, read for `region`.
    fn lambda_in(region: &'static str) -> Row {
        Row {
            case: "one pipeline read for several Regions",
            base: None,
            host: None,
            region,
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        }
    }

    // One Region of each partition whose Regions carry a label prefix of their own, and two
    // of the commercial partition.
    for region in ["us-west-2", "eu-central-1", "cn-north-1", "us-gov-west-1"] {
        let in_region = lambda_in(region);
        let pipeline = format!("regional-{region}");
        let (declaration, _stage_index) = declaration_of(&in_region, &pipeline);
        emulator
            .ok_addressed(
                region,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;
        let template = published_template(&emulator, &in_region)
            .await
            .unwrap_or_else(|| {
                panic!("case {region:?}: the Lambda action type publishes a template")
            });
        let console = console_base(region);
        let published = resolved(&template, &in_region.configuration);
        assert!(
            published.starts_with(CONSOLE_POINT)
                && published.contains(REGION_POINT)
                && !published.contains(&console),
            "case {region:?}: the published template names the console and the Region with \
             the two points its reader resolves and no console host of its own, got \
             {published:?}"
        );
        // Every read of this case addresses no endpoint of its own on an emulator served on
        // no port, so the origin is the base this emulator publishes for itself.
        let origin = announced_origin(None, None);
        let expected = reported_from(&template, &in_region.configuration, region, &origin);
        let reported = link_read_at(&emulator, &in_region, &pipeline, None)
            .await
            .unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {region:?}: expected the page the Region's own template lays out \
             ({expected:?}), got {reported:?}"
        );
        assert!(
            reported.starts_with(&origin) && reported.contains(region),
            "case {region:?}: expected the Region's own page on the origin this read is \
             answered at {origin:?}, got {reported:?}"
        );
        assert!(
            !reported.contains(&console),
            "case {region:?}: no part of the reported link is this partition's console host \
             ({console}), got {reported:?}"
        );
    }
}

/// RULE, asserted on the AUTHORITY component alone: the host of the deep link an action's
/// state reports is the endpoint the reading request addressed, so it is never a console host
/// of AWS's own, whichever provider published the template the link resolves from and whatever
/// partition the Region read for belongs to.
///
/// The rows differ along what the rule generalises over: the Region the state is read for —
/// one of every partition whose Regions carry a label prefix of their own plus Regions of the
/// commercial partition, including one past the prefixes AWS's own console hosts are listed
/// by — and the action type whose template the link comes from.
#[tokio::test]
async fn a_reported_deep_links_authority_is_the_endpoint_the_read_arrived_at() {
    // (the Region a state is read for, the console host its partition is administered
    // through — the host the reported link must NOT name).
    // Source: the Region-label prefixes AWS partitions by — `cn-` for the China Regions and
    // `us-gov-` for the GovCloud Regions — with every other Region, `ap-south-2` among them,
    // in the commercial partition.
    let regions: [(&str, &str); 5] = [
        ("us-west-2", "console.aws.amazon.com"),
        ("ap-south-2", "console.aws.amazon.com"),
        ("eu-west-3", "console.aws.amazon.com"),
        ("cn-northwest-1", "console.amazonaws.cn"),
        ("us-gov-east-1", "console.amazonaws-us-gov.com"),
    ];
    // The endpoint every read below addresses: the authority of every link is this.
    let reading_endpoint = "127.0.0.1:44329";
    // The action types the link comes from, with the configuration their templates name.
    let actions: [(&str, &str, Value); 2] = [
        (
            "Source",
            "CodeCommit",
            json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
        ),
        ("Invoke", "Lambda", json!({"FunctionName": "transform"})),
    ];

    let emulator = Emulator::served_at(None);
    for (index, (region, console_host)) in regions.into_iter().enumerate() {
        for (category, provider, configuration) in actions.clone() {
            let row = Row {
                case: "a console deep link read for one partition",
                base: None,
                host: Some(reading_endpoint),
                region,
                category,
                owner: "AWS",
                provider,
                configuration,
                input_artifact: false,
                registered_template: None,
                expected_url: None,
            };
            let pipeline = format!("partitioned-{index}-{provider}");
            let (declaration, _stage_index) = declaration_of(&row, &pipeline);
            emulator
                .ok_addressed(
                    region,
                    row.host,
                    "CreatePipeline",
                    &json!({"pipeline": declaration}),
                )
                .await;
            let link = link_read_at(&emulator, &row, &pipeline, row.host)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {region:?}/{provider}: this action type publishes a deep link, \
                         so the state reports one"
                    )
                });
            // The authority of the reported link: what follows the scheme up to the first
            // path, query or fragment delimiter.
            let authority = link
                .strip_prefix(CONSOLE_SCHEME)
                .and_then(|rest| rest.split(['/', '?', '#']).next());
            assert_eq!(
                authority,
                Some(reading_endpoint),
                "case {region:?}/{provider}: expected the endpoint this read addressed \
                 {reading_endpoint:?}, got {authority:?} in {link:?}"
            );
            assert!(
                !link.contains(console_host),
                "case {region:?}/{provider}: this partition's console host \
                 ({console_host}) is no part of a reported deep link, got {link:?}"
            );
            assert!(
                link.contains(region) && !link.contains('{'),
                "case {region:?}/{provider}: the link names the Region read for and leaves \
                 no reference unresolved, got {link:?}"
            );
        }
    }
}

/// RULE over a WHOLE state response rather than one action: EVERY link the state of a
/// multi-stage pipeline reports \u2014 one per stage, from a different provider's template each \u2014
/// opens on the endpoint that read reached this emulator at, with the repository, branch,
/// function name and Region still taken from the declaration and the request, while an action
/// whose type publishes no template reports no link at all.
///
/// The rows differ along what the rule generalises over: the endpoint the read arrives at (an
/// address with a port, a loopback name, a bracketed IPv6 literal, one of AWS's own hostnames,
/// and an in-process caller that addressed none) and, with it, the origin every link of the
/// same stored pipeline opens on \u2014 so no provider's template keeps a host of its own and the
/// links of one response cannot disagree on their authority.
#[tokio::test]
async fn every_action_state_of_a_pipeline_links_the_endpoint_the_read_arrived_at() {
    // The Region every call is signed for, which each page carries in its own query.
    const REGION: &str = "us-west-2";
    // The declaration under test: a CodeCommit source, a Lambda invoke, and an approval gate
    // whose action type publishes no template \u2014 three stages, three providers, one response.
    const REPOSITORY: &str = "etl-repo";
    const BRANCH: &str = "release-2";
    const FUNCTION: &str = "transform";
    // (the stage's index, the page its action type publishes with the console point standing
    // for the origin the read is answered on, or `None` for an action type publishing none).
    let pages: [(usize, Option<String>); 3] = [
        (
            0,
            Some(format!(
                "{CONSOLE_POINT}/codesuite/codecommit/repositories/{REPOSITORY}/browse/\
                 {BRANCH}?region={REGION}"
            )),
        ),
        (
            1,
            Some(format!(
                "{CONSOLE_POINT}/lambda/home?region={REGION}#/functions/{FUNCTION}"
            )),
        ),
        (2, None),
    ];

    let emulator = Emulator::served_at(None);
    let pipeline = "every-link";
    emulator
        .ok_addressed(
            REGION,
            None,
            "CreatePipeline",
            &json!({"pipeline": {
                "name": pipeline,
                "roleArn": ROLE_ARN,
                "artifactStore": {"type": "S3", "location": "my-bucket"},
                "stages": [
                    {"name": "Source", "actions": [{
                        "name": "Fetch",
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "CodeCommit",
                            "version": "1",
                        },
                        "configuration": {
                            "RepositoryName": REPOSITORY,
                            "BranchName": BRANCH,
                        },
                        "outputArtifacts": [{"name": "SourceOut"}],
                    }]},
                    {"name": "Invoke", "actions": [{
                        "name": "Launch",
                        "actionTypeId": {
                            "category": "Invoke",
                            "owner": "AWS",
                            "provider": "Lambda",
                            "version": "1",
                        },
                        "configuration": {"FunctionName": FUNCTION},
                    }]},
                    {"name": "Gate", "actions": [{
                        "name": "Approve",
                        "actionTypeId": {
                            "category": "Approval",
                            "owner": "AWS",
                            "provider": "Manual",
                            "version": "1",
                        },
                        "configuration": {"CustomData": "ship it"},
                    }]},
                ],
            }}),
        )
        .await;

    for host in [
        Some("127.0.0.1:37915"),
        Some("localhost:9297"),
        Some("[::1]:9297"),
        Some("codepipeline.us-west-2.amazonaws.com"),
        None,
    ] {
        let state = emulator
            .ok_addressed(REGION, host, "GetPipelineState", &json!({"name": pipeline}))
            .await;
        let origin = announced_origin(None, host);
        for (stage, page) in &pages {
            let reported = state["stageStates"][*stage]["actionStates"][0]
                .get("entityUrl")
                .and_then(Value::as_str);
            match page {
                None => assert_eq!(
                    reported, None,
                    "case {host:?}: stage {stage} declares an action whose type publishes no \
                     page, so its state reports no link, got {reported:?}"
                ),
                Some(page) => {
                    let expected = page.replace(CONSOLE_POINT, &origin);
                    assert_eq!(
                        reported,
                        Some(expected.as_str()),
                        "case {host:?}: stage {stage} reports its page on the origin this \
                         read is answered at ({expected:?}), got {reported:?}"
                    );
                }
            }
        }
        assert!(
            !state.to_string().contains(&console_base(REGION)),
            "case {host:?}: no link of the whole state names a console host of AWS's own \
             ({}), got {state}",
            console_base(REGION)
        );
    }
}
