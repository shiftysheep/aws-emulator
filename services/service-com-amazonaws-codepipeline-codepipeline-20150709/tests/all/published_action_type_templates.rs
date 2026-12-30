// SPDX-License-Identifier: CC0-1.0

//! The `ActionTypeSettings` TEXT the action-type catalog the service publishes reports,
//! over the wire the service actually speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListActionTypes`).
//!
//! The rule under test: a listing of the action types the service publishes reports each
//! `ActionTypeSettings` member as the catalog HOLDS it — the member is a URL TEMPLATE
//! (`ActionTypeSettings$entityUrlTemplate` is "[t]he URL returned to the CodePipeline console
//! that provides a deep link to the resources of the external system"), so every substitution
//! point it carries is part of the published text and is resolved by its reader: the console
//! a deep link opens in (`{Console}`), the Region that console is read in (`{Region}`), the
//! action's own configuration (`{Config:<property>}`, which
//! `CreateCustomActionTypeInput$configurationProperties` documents), the revision an action
//! consumed (`{RevisionId}`) and the external system's run of it (`{ExternalExecutionId}`).
//! A member whose provider publishes an absolute page of its own carries that page, host and
//! all. One entry therefore publishes ONE text, the same for every caller in every Region.
//!
//! The other end of that same text is `ActionState$entityUrl`, which reports ONE action's
//! concrete link: that read, and only that read, resolves the console, the Region and the
//! action's configuration.
//!
//! The rows span what the rule generalises over: the category, the owner, how many `settings`
//! members the provider publishes and which, whether the member names a console at all,
//! whether it names the Region in a query or in a fragment, how many per-action references it
//! carries and which (`{Config:*}`, `{RevisionId}`, `{ExternalExecutionId}`), and whether the
//! provider publishes one page for two members or two different pages — and every row is read
//! in five Regions across the three partitions that have consoles of their own. Every
//! assertion goes through the router.

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::BUILT_IN_ACTION_TYPES;

use crate::pipeline_lifecycle::{build_stage, source_stage, Emulator, ROLE_ARN};
use crate::reported_action_links::console_base;

/// The Regions the catalog is read for below: two of the commercial partition, one more of
/// it with a longer label, and one of each partition administered through a console host of
/// its own. A published template is the same text in all of them.
const READ_FOR: [&str; 5] = [
    "us-east-1",
    "us-west-2",
    "ap-southeast-2",
    "cn-north-1",
    "us-gov-west-1",
];

/// An `ActionTypeId` as a row writes it.
type Id = (&'static str, &'static str, &'static str, &'static str);

/// Every action type the listing reports for `body`, read signed for `region`.
async fn listed(emulator: &Emulator, region: &str, body: &Value) -> Vec<Value> {
    let answer = emulator
        .ok_addressed(region, None, "ListActionTypes", body)
        .await;
    assert_eq!(
        answer.get("nextToken"),
        None,
        "the published catalog fits one page, got {answer}"
    );
    answer["actionTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("actionTypes is a list, got {answer}"))
        .clone()
}

/// The one entry the listing reports for `id`, read signed for `region`.
async fn entry(emulator: &Emulator, region: &str, body: &Value, id: Id) -> Value {
    let all = listed(emulator, region, body).await;
    let found: Vec<&Value> = all
        .iter()
        .filter(|entry| {
            entry["id"]["category"] == json!(id.0)
                && entry["id"]["owner"] == json!(id.1)
                && entry["id"]["provider"] == json!(id.2)
                && entry["id"]["version"] == json!(id.3)
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {id:?}: the catalog reports this action type exactly once, got {all:?}"
    );
    found[0].clone()
}

/// One row of [`published_templates`]: a published action type and the whole `settings`
/// structure the catalog must report for it, written out here rather than read off the
/// implementation.
struct Row {
    case: &'static str,
    id: Id,
    settings: Value,
}

/// The `settings` of a SET of published action types, as the catalog must report them.
///
/// Source: the catalog table in `state::built_in_catalog`, which records for each entry
/// where its text comes from — the entries whose detail the service's own catalog is
/// observed to publish carry that text verbatim.
fn published_templates() -> Vec<Row> {
    vec![
        Row {
            case: "a console page named by no configuration value, with the Region in a \
                   query and an empty fragment",
            id: ("Source", "AWS", "S3", "1"),
            settings: json!({"entityUrlTemplate": "{Console}/s3/home?region={Region}#"}),
        },
        Row {
            case: "two different console pages, each naming one configuration value, one \
                   of them inside a fragment",
            id: ("Invoke", "AWS", "Lambda", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "{Console}/lambda/home?region={Region}#/functions/{Config:FunctionName}",
                "executionUrlTemplate":
                    "{Console}/cloudwatch/home?region={Region}\
                     #logStream:group=%252Faws%252Flambda%252F{Config:FunctionName}",
            }),
        },
        Row {
            case: "one console page published as both the resource page and the run page",
            id: ("Deploy", "AWS", "Lambda", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "{Console}/lambda/home?region={Region}#/functions/{Config:FunctionName}",
                "executionUrlTemplate":
                    "{Console}/lambda/home?region={Region}#/functions/{Config:FunctionName}",
            }),
        },
        Row {
            case: "a console page naming two configuration values in its path",
            id: ("Deploy", "AWS", "CodeDeploy", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "{Console}/codesuite/codedeploy/applications/{Config:ApplicationName}\
                     /deployment-groups/{Config:DeploymentGroupName}?region={Region}",
            }),
        },
        Row {
            case: "a partner's own pages, which name no console and no Region, one of them \
                   naming the external system's run, and its sign-up page",
            id: ("Test", "ThirdParty", "GhostInspector", "1"),
            settings: json!({
                "entityUrlTemplate": "https://app.ghostinspector.com/tests/{Config:TestId}",
                "executionUrlTemplate":
                    "https://app.ghostinspector.com/results/{ExternalExecutionId}",
                "thirdPartyConfigurationUrl": "https://app.ghostinspector.com/code-pipeline",
            }),
        },
        Row {
            case: "a partner source integration, whose revision page names the revision \
                   the action consumed and which publishes no sign-up page",
            id: ("Source", "ThirdParty", "GitHub", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "https://github.com/{Config:Owner}/{Config:Repo}/tree/{Config:Branch}",
                "revisionUrlTemplate":
                    "https://github.com/{Config:Owner}/{Config:Repo}/commit/{RevisionId}",
            }),
        },
        Row {
            case: "a partner deploy integration publishing two different pages of its own, \
                   neither naming a configuration value",
            id: ("Deploy", "ThirdParty", "AlexaSkillsKit", "1"),
            settings: json!({
                "entityUrlTemplate": "https://developer.amazon.com/alexa/console/ask/",
                "executionUrlTemplate": "https://developer.amazon.com/alexa-skills-kit/",
            }),
        },
        Row {
            case: "an action type whose provider publishes no page at all",
            id: ("Approval", "AWS", "Manual", "1"),
            settings: json!({}),
        },
    ]
}

/// RULE: each published action type reports exactly the `settings` members its provider
/// publishes, each as the text the catalog holds — every substitution point its reader
/// resolves still in it — whatever Region the catalog is read for.
#[tokio::test]
async fn each_published_action_type_reports_its_pages_as_the_catalog_holds_them() {
    let emulator = Emulator::new();
    for region in READ_FOR {
        for Row { case, id, settings } in published_templates() {
            let reported = entry(&emulator, region, &json!({}), id).await;
            assert_eq!(
                reported["settings"], settings,
                "case {case:?} ({id:?}) read for {region}: expected {settings}, got {}",
                reported["settings"]
            );
        }
    }
}

/// RULE, read as the invariant over the WHOLE published catalog it exists for, so an entry
/// added later cannot break it: every reported member is character for character the text the
/// catalog holds for it — no console base, no Region label and no per-action value is
/// substituted by the listing — and the console the Region read for would be administered
/// through appears in no published member.
#[tokio::test]
async fn no_published_member_is_resolved_by_the_listing() {
    let emulator = Emulator::new();
    for region in READ_FOR {
        let page = listed(&emulator, region, &json!({})).await;
        assert_eq!(
            page.len(),
            BUILT_IN_ACTION_TYPES.len(),
            "the listing reports every published action type, got {page:?}"
        );

        let base = console_base(region);
        let mut consoles = 0_usize;
        let mut partner_pages = 0_usize;
        for reported in &page {
            let id = &reported["id"];
            let case = format!(
                "{}/{}/{}/{} read for {region}",
                id["category"], id["owner"], id["provider"], id["version"]
            );
            // What the catalog HOLDS for this entry, which is what the reported text must
            // be, to the character.
            let held = BUILT_IN_ACTION_TYPES
                .iter()
                .find(|entry| {
                    [entry.category, entry.owner, entry.provider, entry.version]
                        .map(|member| json!(member))
                        == ["category", "owner", "provider", "version"]
                            .map(|member| id[member].clone())
                })
                .unwrap_or_else(|| panic!("case {case}: the listing reports a published entry"));
            let stored = |member: &str| match member {
                "entityUrlTemplate" => held.entity_url_template,
                "executionUrlTemplate" => held.execution_url_template,
                "revisionUrlTemplate" => held.revision_url_template,
                _ => held.third_party_configuration_url,
            };

            let settings = reported["settings"]
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: settings are a structure, got {reported}"));
            for (member, url) in settings {
                let url = url
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: {member} is a string, got {reported}"));
                let text = stored(member)
                    .unwrap_or_else(|| panic!("case {case}: the catalog holds {member}"));
                assert_eq!(
                    url, text,
                    "case {case}: {member} is published as the catalog holds it ({text}), \
                     got {url}"
                );
                assert!(
                    !url.contains(&base),
                    "case {case}: {member} names no console of this listing's choosing \
                     ({base}), got {url}"
                );
                if url.starts_with("{Console}") {
                    consoles += 1;
                } else {
                    assert!(
                        url.starts_with("https://"),
                        "case {case}: a member that opens on no console is the provider's \
                         own absolute page, got {url}"
                    );
                    partner_pages += 1;
                }
            }
        }
        assert!(
            consoles > 0 && partner_pages > 0,
            "the catalog publishes console deep links and providers' own pages, so both \
             branches above are exercised, got {page:?}"
        );
    }
}

/// RULE in the other direction: the published text is a fact about the ENTRY, not about the
/// read, so one entry read in five Regions — and under a `regionFilter` naming another
/// Region — is one text. `ListActionTypes$regionFilter` narrows WHICH entries a page reports,
/// never what one of them says.
#[tokio::test]
async fn one_entry_publishes_one_text_for_every_reader() {
    let emulator = Emulator::new();
    let console: Id = ("Source", "AWS", "S3", "1");
    let partner: Id = ("Source", "ThirdParty", "GitHub", "1");

    let mut pages: Vec<String> = Vec::new();
    let mut partner_pages: Vec<String> = Vec::new();
    for region in READ_FOR {
        let link = |settings: &Value| -> String {
            settings["entityUrlTemplate"]
                .as_str()
                .unwrap_or_else(|| panic!("case {region}: this entry publishes a deep link"))
                .to_string()
        };
        pages.push(link(&entry(&emulator, region, &json!({}), console).await["settings"]));
        partner_pages.push(link(&entry(&emulator, region, &json!({}), partner).await["settings"]));
    }
    for (index, region) in READ_FOR.iter().enumerate() {
        assert_eq!(
            pages[index], pages[0],
            "case {region}: a console page is published as the template its reader resolves, \
             so it is the same text for every reader, got {}",
            pages[index]
        );
        assert_eq!(
            partner_pages[index], partner_pages[0],
            "case {region}: a partner's own page names no console and no Region, so it is \
             the same text for every reader, got {}",
            partner_pages[index]
        );
    }

    // A filter naming the caller's own Region, another Region of its partition, and a Region
    // of a partition with its own console host: none of them changes the text.
    let signed_in = "eu-central-1";
    for filter in [signed_in, "us-west-2", "cn-north-1"] {
        let reported = entry(&emulator, signed_in, &json!({"regionFilter": filter}), console).await;
        assert_eq!(
            reported["settings"],
            json!({"entityUrlTemplate": "{Console}/s3/home?region={Region}#"}),
            "case {filter:?}: expected the catalog's own text, got {}",
            reported["settings"]
        );
    }
}

/// One row of [`an_action_states_link_resolves_the_page_the_catalog_publishes`].
struct LinkRow {
    case: &'static str,
    /// The endpoint the reading request addressed, which the console page the link names is
    /// NOT reported on.
    host: &'static str,
    /// The Region every call of the row is signed for.
    region: &'static str,
    id: Id,
    /// The action's own configuration — what the published page's references resolve to.
    configuration: Value,
}

/// The declaration the row's action is read out of, and the stage the state reports it
/// under: a source action is the pipeline's own source stage, and any other action acts on
/// what a source stage before it fetched.
fn declaration_of(row: &LinkRow, name: &str) -> (Value, usize) {
    let mut action = json!({
        "name": "Subject",
        "actionTypeId": {
            "category": row.id.0,
            "owner": row.id.1,
            "provider": row.id.2,
            "version": row.id.3,
        },
        "configuration": row.configuration.clone(),
    });
    let (stages, stage_index) = if row.id.0 == "Source" {
        action["outputArtifacts"] = json!([{"name": "SourceOut"}]);
        (
            vec![
                json!({"name": "Source", "actions": [action]}),
                build_stage("Build", 1),
            ],
            0,
        )
    } else {
        (
            vec![
                source_stage("Source"),
                json!({"name": "Subject", "actions": [action]}),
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

/// RULE at the other end of the same text: the link an action's state reports is the page the
/// catalog publishes for its action type with every substitution point resolved — the console
/// point to the endpoint the read reached this emulator at, the Region
/// point to the Region read for, and each `{Config:<property>}` to the action's own value — so
/// the two ends carry one text and only this end resolves it.
///
/// The page is read back out of `ListActionTypes` rather than written out here, so what is
/// asserted is that one text is published and the other resolved from it.
#[tokio::test]
async fn an_action_states_link_resolves_the_page_the_catalog_publishes() {
    // The rows differ in the action type (an invoke, a deploy, and a partner source action
    // whose page names no console), the endpoint the read arrives at and the Region it is
    // signed for.
    let rows = [
        LinkRow {
            case: "an invoke action read on the data port",
            host: "127.0.0.1:37915",
            region: "us-west-2",
            id: ("Invoke", "AWS", "Lambda", "1"),
            configuration: json!({"FunctionName": "transform"}),
        },
        LinkRow {
            case: "a deploy action read through a loopback name",
            host: "localhost:9297",
            region: "eu-central-1",
            id: ("Deploy", "AWS", "Lambda", "1"),
            configuration: json!({"FunctionName": "release", "FunctionAlias": "live"}),
        },
        LinkRow {
            case: "a partner source action, whose page names the partner's own host",
            host: "[::1]:9297",
            region: "us-east-2",
            id: ("Source", "ThirdParty", "GitHub", "1"),
            configuration: json!({
                "Owner": "an-org",
                "Repo": "etl",
                "Branch": "release",
                "OAuthToken": "token",
            }),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("resolved-{index}");
        let (declaration, stage_index) = declaration_of(row, &pipeline);
        emulator
            .ok_addressed(
                row.region,
                Some(row.host),
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;

        let published = entry(&emulator, row.region, &json!({}), row.id).await;
        let page = published["settings"]["entityUrlTemplate"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: this action type publishes a deep link, got {published}",
                    row.case
                )
            })
            .to_string();

        // The link the published page resolves to for this action: the console point becomes
        // the endpoint this read arrived at, the Region point the Region read for, and the
        // action's own configuration is filled in.
        let console = console_base(row.region);
        let origin = crate::reported_action_links::announced_origin(None, Some(row.host));
        let expected = crate::reported_action_links::reported_from(
            &page,
            &row.configuration,
            row.region,
            &origin,
        );
        assert!(
            !expected.contains('{') && !expected.contains('}'),
            "case {:?}: the published page's references are all resolved by this end, \
             got {expected:?}",
            row.case
        );

        let state = emulator
            .ok_addressed(
                row.region,
                Some(row.host),
                "GetPipelineState",
                &json!({"name": pipeline}),
            )
            .await;
        let reported = state["stageStates"][stage_index]["actionStates"][0]
            .get("entityUrl")
            .and_then(Value::as_str);
        assert_eq!(
            reported,
            Some(expected.as_str()),
            "case {:?}: expected the published page resolved for this action \
             ({expected:?}), got {reported:?} in {state}",
            row.case
        );
        // And the authority the REPORTED link opens at is the endpoint this read arrived at
        // wherever the published page names the console, never a console host of AWS's own.
        assert!(
            !page.starts_with("{Console}")
                || reported.is_some_and(|link| {
                    link.starts_with(&origin) && !link.contains(&console)
                }),
            "case {:?}: a page named on the console is reported on the endpoint this read \
             arrived at ({origin}) and on no console host of AWS's own ({console}), got \
             {reported:?}",
            row.case
        );
    }
}
