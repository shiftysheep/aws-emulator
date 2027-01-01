// SPDX-License-Identifier: CC0-1.0

//! The task-template plane of one instance: `CreateTaskTemplate`, the `GetTaskTemplate` read
//! behind it and `SearchTaskTemplates` over what it stored, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test:
//!
//! * a create stores the template under the instance its path label names, and the read behind
//!   it reports the members the record carries — the identifier and ARN the create answered, the
//!   fields, constraints and defaults it was given, its status and its tags;
//! * the three rules a template's own members satisfy together — exactly one field of type
//!   `NAME`, that field named in `Constraints.RequiredFields`, and either a `ContactFlowId` or a
//!   field of type `QUICK_CONNECT` — refuse a create with the modelled
//!   `PropertyValidationException` naming the property path it broke;
//! * a search reports the stored templates of its instance that its criteria and its two
//!   attribute filters admit, in ascending identifier order, with `ApproximateTotalCount`
//!   counting every match rather than the page.
//!
//! Each rule is asserted over a TABLE of inputs rather than one call: the four comparisons the
//! model's enum declares over the two fields its own note documents (`name`, `description`),
//! AND and OR nodes over them, a field the resource does not publish, each attribute filter in
//! the three forms it takes, the page walked a page at a time to the end, and the labels a
//! refusal is worded for.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::INVALID_NEXT_TOKEN_MESSAGE;

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// `CreateTaskTemplate`: `PUT /instance/{InstanceId}/task/template`.
async fn create(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer(
            "PUT",
            &format!("/instance/{instance_id}/task/template"),
            Some(body),
        )
        .await
}

/// `GetTaskTemplate`: `GET /instance/{InstanceId}/task/template/{TaskTemplateId}`.
async fn get(connect: &Connect, instance_id: &str, task_template_id: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/instance/{instance_id}/task/template/{task_template_id}"),
            None,
        )
        .await
}

/// `SearchTaskTemplates`: `POST /search-task-templates`, with the whole request in the body.
async fn search(connect: &Connect, body: Value) -> Answer {
    connect
        .send_answer("POST", "/search-task-templates", Some(body))
        .await
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["Message"]
        .as_str()
        .or_else(|| answer.body["message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// A `CreateTaskTemplate` body that satisfies every rule of the plane: one field of type `NAME`,
/// that field required, and a flow for the task to run. `tags` is sent only where it carries an
/// entry: the modelled `TagMap` admits no empty map
/// (`smithy_query(query="shape",shape="TagMap")` -> length min 1).
fn template(name: &str, description: Option<&str>, tags: Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Fields": [
            { "Id": { "Name": "name" }, "Type": "NAME", "Description": "the task's name" },
            { "Id": { "Name": "notes" }, "Type": "TEXT" },
        ],
        "Constraints": { "RequiredFields": [{ "Id": { "Name": "name" } }] },
        // The flow a task created from this template runs. The model asks only that the request
        // carry one or a field of type QUICK_CONNECT, and nothing resolves it here.
        "ContactFlowId": ABSENT_ID,
    });
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    if tags.as_object().is_some_and(|tags| !tags.is_empty()) {
        body["Tags"] = tags;
    }
    body
}

/// The fixture the tables below search: one instance holding four task templates, each differing
/// in the fields a condition names and in the tags a filter names, with their identifiers by
/// name.
async fn instance_with_templates(alias: &str) -> (Connect, String, Vec<(String, String)>) {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let fixtures: [(&str, Option<&str>, Value); 4] = [
        (
            "Escalation to Sales",
            Some("the sales escalation"),
            json!({ "team": "sales", "tier": "gold" }),
        ),
        (
            "Escalation to Support",
            Some("the support escalation"),
            json!({ "team": "support" }),
        ),
        ("Callback request", None, json!({})),
        (
            "Night line follow-up",
            Some("after-hours follow up"),
            json!({ "tier": "gold" }),
        ),
    ];
    let mut created = Vec::new();
    for (name, description, tags) in fixtures {
        let answer = create(
            &connect,
            &instance_id,
            template(name, description, tags.clone()),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {name:?}: CreateTaskTemplate must succeed, got {} {}",
            answer.status, answer.body
        );
        let id = answer.body["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: a create answers an Id, got {}", answer.body))
            .to_string();
        created.push((name.to_string(), id));
    }
    (connect, instance_id, created)
}

/// The `Id` of every template a search answered with, in the order it reported them.
fn searched_ids(answer: &Answer) -> Vec<String> {
    answer.body["TaskTemplates"]
        .as_array()
        .unwrap_or_else(|| panic!("a search answers a TaskTemplates list, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("a summary carries an Id, got {entry}"))
                .to_string()
        })
        .collect()
}

/// RULE: a create stores the template, and the read behind it reports what was stored.
#[tokio::test]
async fn a_created_task_template_is_read_back_as_it_was_stored() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("round-trip")).await;

    let body = template(
        "Escalation to Sales",
        Some("the sales escalation"),
        json!({ "team": "sales" }),
    );
    let created = create(&connect, &instance_id, body.clone()).await;
    assert_eq!(
        created.status, 200,
        "CreateTaskTemplate: got {} {}",
        created.status, created.body
    );
    let id = created.body["Id"].as_str().expect("an Id").to_string();
    let arn = created.body["Arn"].as_str().expect("an Arn").to_string();
    assert_eq!(
        arn,
        format!("{instance_arn}/task-template/{id}"),
        "case \"the ARN form\": expected the instance's own ARN plus the template, got {arn:?}"
    );

    let read = get(&connect, &instance_id, &id).await;
    assert_eq!(
        read.status, 200,
        "GetTaskTemplate: got {} {}",
        read.status, read.body
    );
    let cases: [(&str, Value, Value); 9] = [
        ("Id", read.body["Id"].clone(), json!(id)),
        ("Arn", read.body["Arn"].clone(), json!(arn)),
        ("InstanceId", read.body["InstanceId"].clone(), json!(instance_id)),
        ("Name", read.body["Name"].clone(), body["Name"].clone()),
        (
            "Description",
            read.body["Description"].clone(),
            body["Description"].clone(),
        ),
        (
            "ContactFlowId",
            read.body["ContactFlowId"].clone(),
            body["ContactFlowId"].clone(),
        ),
        ("Fields", read.body["Fields"].clone(), body["Fields"].clone()),
        (
            "Constraints",
            read.body["Constraints"].clone(),
            body["Constraints"].clone(),
        ),
        ("Tags", read.body["Tags"].clone(), body["Tags"].clone()),
    ];
    for (case, actual, expected) in cases {
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected}, got {actual}"
        );
    }
    // A template a create does not mark is one a task may be created from, and the instants the
    // record carries are reported as the numbers the wire form takes.
    assert_eq!(
        read.body["Status"],
        json!("ACTIVE"),
        "case \"Status left out of the create\": expected ACTIVE, got {}",
        read.body["Status"]
    );
    for member in ["CreatedTime", "LastModifiedTime"] {
        assert!(
            read.body[member].is_number(),
            "case {member:?}: expected a timestamp, got {}",
            read.body[member]
        );
    }

    // The status the create names is the status the read reports.
    let mut inactive = template("Callback request", None, json!({}));
    inactive["Status"] = json!("INACTIVE");
    let created = create(&connect, &instance_id, inactive).await;
    assert_eq!(created.status, 200, "CreateTaskTemplate: got {}", created.body);
    let read = get(
        &connect,
        &instance_id,
        created.body["Id"].as_str().expect("an Id"),
    )
    .await;
    assert_eq!(
        read.body["Status"],
        json!("INACTIVE"),
        "case \"Status INACTIVE\": expected INACTIVE, got {}",
        read.body["Status"]
    );
    // An untagged template reports no Tags member at all rather than an empty map.
    assert!(
        read.body.get("Tags").is_none(),
        "case \"no tags\": expected no Tags member, got {}",
        read.body
    );
}

/// RULE: a retried create carrying the same `ClientToken` names the template it already made,
/// rather than storing a second copy of it.
#[tokio::test]
async fn a_repeated_client_token_names_the_template_it_already_created() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("idempotent")).await;
    let mut body = template("Escalation to Sales", None, json!({}));
    body["ClientToken"] = json!("a-token-the-caller-chose");

    let first = create(&connect, &instance_id, body.clone()).await;
    assert_eq!(first.status, 200, "CreateTaskTemplate: got {}", first.body);
    let again = create(&connect, &instance_id, body).await;
    assert_eq!(again.status, 200, "CreateTaskTemplate: got {}", again.body);
    assert_eq!(
        again.body["Id"], first.body["Id"],
        "case \"the same ClientToken\": expected {}, got {}",
        first.body["Id"], again.body["Id"]
    );

    let searched = search(&connect, json!({ "InstanceId": instance_id })).await;
    assert_eq!(
        searched.body["ApproximateTotalCount"],
        json!(1),
        "case \"the same ClientToken\": expected one stored template, got {}",
        searched.body
    );
}

/// RULE: a create whose fields, constraints and flow break one of the plane's three rules is
/// refused with the modelled `PropertyValidationException`, naming the property path it broke.
///
/// The rows are each rule in turn, and the request that satisfies all three.
#[tokio::test]
async fn a_create_is_held_to_the_rules_its_fields_and_constraints_satisfy_together() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("properties")).await;

    let name_field = json!({ "Id": { "Name": "name" }, "Type": "NAME" });
    let text_field = json!({ "Id": { "Name": "notes" }, "Type": "TEXT" });
    let quick_connect_field = json!({ "Id": { "Name": "transfer" }, "Type": "QUICK_CONNECT" });
    let required = |names: &[&str]| {
        json!({
            "RequiredFields": names
                .iter()
                .map(|name| json!({ "Id": { "Name": name } }))
                .collect::<Vec<Value>>()
        })
    };
    let request = |fields: Value, constraints: Value, flow: Option<&str>| {
        let mut body = json!({ "Name": "Escalation to Sales", "Fields": fields });
        if let Some(object) = constraints.as_object() {
            if !object.is_empty() {
                body["Constraints"] = constraints.clone();
            }
        }
        if let Some(flow) = flow {
            body["ContactFlowId"] = json!(flow);
        }
        body
    };

    // (case, request, the property path the refusal names — None where the request is served)
    let cases: [(&str, Value, Option<&str>); 6] = [
        (
            "every rule satisfied",
            request(
                json!([name_field, text_field]),
                required(&["name"]),
                Some(ABSENT_ID),
            ),
            None,
        ),
        (
            "no field of type NAME",
            request(json!([text_field]), required(&["notes"]), Some(ABSENT_ID)),
            Some("Fields"),
        ),
        (
            "two fields of type NAME",
            request(
                json!([
                    name_field,
                    { "Id": { "Name": "title" }, "Type": "NAME" },
                ]),
                required(&["name"]),
                Some(ABSENT_ID),
            ),
            Some("Fields"),
        ),
        (
            "no constraints at all",
            request(json!([name_field, text_field]), json!({}), Some(ABSENT_ID)),
            Some("Constraints.RequiredFields"),
        ),
        (
            "the NAME field not required",
            request(
                json!([name_field, text_field]),
                required(&["notes"]),
                Some(ABSENT_ID),
            ),
            Some("Constraints.RequiredFields"),
        ),
        (
            "neither a flow nor a QUICK_CONNECT field",
            request(json!([name_field, text_field]), required(&["name"]), None),
            Some("ContactFlowId"),
        ),
    ];

    for (case, body, expected) in cases {
        let answer = create(&connect, &instance_id, body).await;
        match expected {
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be served, got {} {}",
                answer.status, answer.body
            ),
            Some(path) => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} {}",
                    answer.status, answer.body
                );
                assert!(
                    answer.error_code.contains("PropertyValidationException"),
                    "case {case:?}: expected a PropertyValidationException, got {:?}",
                    answer.error_code
                );
                assert_eq!(
                    answer.body["PropertyList"][0]["PropertyPath"],
                    json!(path),
                    "case {case:?}: expected the refusal to name {path:?}, got {}",
                    answer.body
                );
            }
        }
    }

    // The rule the flow stands in for: a template carrying a QUICK_CONNECT field needs no
    // ContactFlowId at all.
    let answer = create(
        &connect,
        &instance_id,
        request(
            json!([name_field, quick_connect_field]),
            required(&["name"]),
            None,
        ),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"a QUICK_CONNECT field instead of a flow\": expected the create to be served, got {} {}",
        answer.status, answer.body
    );
}

/// RULE: a search reports the stored templates its criteria admit, read as the comparison each
/// leaf names and joined as the node that carries them says.
///
/// The rows cross the four comparisons the model's enum declares with the two fields its note
/// documents, plus AND and OR nodes over them, a field the templates do not publish, and no
/// criteria at all.
#[tokio::test]
async fn a_search_reports_the_templates_its_criteria_admit() {
    let (connect, instance_id, created) = instance_with_templates("criteria").await;
    let id_of = |name: &str| {
        created
            .iter()
            .find(|(template_name, _)| template_name == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("the fixture holds {name:?}"))
    };
    let leaf = |field: &str, value: &str, comparison: &str| {
        json!({
            "StringCondition": {
                "FieldName": field,
                "Value": value,
                "ComparisonType": comparison,
            }
        })
    };

    let cases: [(&str, Value, Vec<String>); 10] = [
        (
            "no criteria at all",
            json!({}),
            created.iter().map(|(_, id)| id.clone()).collect(),
        ),
        (
            "starts with, on the name",
            leaf("name", "Escalation", "STARTS_WITH"),
            vec![id_of("Escalation to Sales"), id_of("Escalation to Support")],
        ),
        (
            "contains, on the name",
            leaf("name", "to Sales", "CONTAINS"),
            vec![id_of("Escalation to Sales")],
        ),
        (
            "exact, on the name",
            leaf("name", "Callback request", "EXACT"),
            vec![id_of("Callback request")],
        ),
        (
            "exact, on a prefix of the name",
            leaf("name", "Callback", "EXACT"),
            Vec::new(),
        ),
        (
            "relevance, on a whole word of the name",
            leaf("name", "Escalation", "RELEVANCE"),
            vec![id_of("Escalation to Sales"), id_of("Escalation to Support")],
        ),
        (
            "relevance, on part of a word",
            leaf("name", "Escal", "RELEVANCE"),
            Vec::new(),
        ),
        (
            "contains, on the description",
            leaf("description", "support", "CONTAINS"),
            vec![id_of("Escalation to Support")],
        ),
        (
            "AND of a name and a description",
            json!({
                "AndConditions": [
                    leaf("name", "Escalation", "STARTS_WITH"),
                    leaf("description", "sales", "CONTAINS"),
                ]
            }),
            vec![id_of("Escalation to Sales")],
        ),
        (
            "a field the templates do not publish",
            leaf("resourceID", &id_of("Callback request"), "EXACT"),
            Vec::new(),
        ),
    ];

    for (case, criteria, expected) in cases {
        let answer = search(
            &connect,
            json!({ "InstanceId": instance_id, "SearchCriteria": criteria }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status, answer.body
        );
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            searched_ids(&answer),
            want,
            "case {case:?}: expected {want:?}, got {}",
            answer.body
        );
        assert_eq!(
            answer.body["ApproximateTotalCount"],
            json!(want.len()),
            "case {case:?}: expected the count of matches, got {}",
            answer.body
        );
    }

    // An OR node is satisfied by any one of its branches.
    let answer = search(
        &connect,
        json!({
            "InstanceId": instance_id,
            "SearchCriteria": {
                "OrConditions": [
                    leaf("name", "Callback request", "EXACT"),
                    leaf("description", "after-hours", "CONTAINS"),
                ]
            },
        }),
    )
    .await;
    let mut want = vec![id_of("Callback request"), id_of("Night line follow-up")];
    want.sort();
    assert_eq!(
        searched_ids(&answer),
        want,
        "case \"OR of two branches\": expected {want:?}, got {}",
        answer.body
    );
}

/// RULE: a search reports the templates its search filters admit — each of the two attribute
/// filters the request carries read as an OR of ANDs over tag conditions.
#[tokio::test]
async fn a_search_reports_the_templates_its_filters_admit() {
    let (connect, instance_id, created) = instance_with_templates("filters").await;
    let id_of = |name: &str| {
        created
            .iter()
            .find(|(template_name, _)| template_name == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("the fixture holds {name:?}"))
    };

    let gold = vec![id_of("Escalation to Sales"), id_of("Night line follow-up")];
    let sales = vec![id_of("Escalation to Sales")];
    let cases: [(&str, Value, Vec<String>); 7] = [
        (
            "one tag condition, on the shared attribute filter",
            json!({ "AttributeFilter": { "TagCondition": { "TagKey": "tier", "TagValue": "gold" } } }),
            gold.clone(),
        ),
        (
            "one tag condition, on the task-template attribute filter",
            json!({
                "TaskTemplateAttributeFilter": {
                    "TagCondition": { "TagKey": "tier", "TagValue": "gold" }
                }
            }),
            gold.clone(),
        ),
        (
            "an AND node of two tags",
            json!({
                "AttributeFilter": {
                    "AndCondition": {
                        "TagConditions": [
                            { "TagKey": "team", "TagValue": "sales" },
                            { "TagKey": "tier", "TagValue": "gold" },
                        ]
                    }
                }
            }),
            sales.clone(),
        ),
        (
            "an OR of AND nodes",
            json!({
                "AttributeFilter": {
                    "OrConditions": [
                        { "TagConditions": [{ "TagKey": "team", "TagValue": "support" }] },
                        { "TagConditions": [{ "TagKey": "tier", "TagValue": "gold" }] },
                    ]
                }
            }),
            {
                let mut both = gold.clone();
                both.push(id_of("Escalation to Support"));
                both
            },
        ),
        (
            "a key nothing carries",
            json!({ "AttributeFilter": { "TagCondition": { "TagKey": "owner" } } }),
            Vec::new(),
        ),
        (
            "a key alone, without a value",
            json!({ "AttributeFilter": { "TagCondition": { "TagKey": "team" } } }),
            vec![id_of("Escalation to Sales"), id_of("Escalation to Support")],
        ),
        (
            "both filters at once, each admitting",
            json!({
                "AttributeFilter": { "TagCondition": { "TagKey": "tier", "TagValue": "gold" } },
                "TaskTemplateAttributeFilter": {
                    "TagCondition": { "TagKey": "team", "TagValue": "sales" }
                },
            }),
            sales.clone(),
        ),
    ];

    for (case, filter, expected) in cases {
        let answer = search(
            &connect,
            json!({ "InstanceId": instance_id, "SearchFilter": filter }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status, answer.body
        );
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            searched_ids(&answer),
            want,
            "case {case:?}: expected {want:?}, got {}",
            answer.body
        );
    }
}

/// RULE: a search cuts a page out of the matches, reports a cursor only while matches remain
/// beyond it, and counts every match on every page; a cursor this service never issued names no
/// position and is refused.
#[tokio::test]
async fn a_search_pages_through_the_matches_it_counts() {
    let (connect, instance_id, created) = instance_with_templates("pages").await;
    let mut every_id: Vec<String> = created.iter().map(|(_, id)| id.clone()).collect();
    every_id.sort();

    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 1..=3 {
        let mut body = json!({ "InstanceId": instance_id, "MaxResults": 2 });
        if let Some(token) = token.as_deref() {
            body["NextToken"] = json!(token);
        }
        let answer = search(&connect, body).await;
        assert_eq!(
            answer.status, 200,
            "case \"page {page}\": expected HTTP 200, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["ApproximateTotalCount"],
            json!(every_id.len()),
            "case \"page {page}\": expected every match counted, got {}",
            answer.body
        );
        walked.extend(searched_ids(&answer));
        token = answer.body["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            assert_eq!(
                page, 2,
                "case \"page {page}\": four matches at two a page end on the second, got {}",
                answer.body
            );
            break;
        }
    }
    assert_eq!(
        walked, every_id,
        "case \"the whole walk\": expected every template once in identifier order, got {walked:?}"
    );

    let answer = search(
        &connect,
        json!({ "InstanceId": instance_id, "NextToken": "not-a-cursor" }),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "case \"a cursor this service never issued\": expected HTTP 400, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        message_of(&answer),
        INVALID_NEXT_TOKEN_MESSAGE,
        "case \"a cursor this service never issued\": expected the service's own sentence, got {}",
        answer.body
    );
}

/// RULE: the instance and the template a call addresses are resolved before it is answered — a
/// label the service could never have minted is a bad parameter, and one it could have minted but
/// does not hold is a resource that is not there.
#[tokio::test]
async fn the_plane_refuses_a_label_it_cannot_resolve() {
    let (connect, instance_id, created) = instance_with_templates("refusals").await;
    let held = created[0].1.clone();

    // (case, status, error the code names, the answer)
    let cases: [(&str, u16, &str, Answer); 6] = [
        (
            "a search naming an instance label of another form",
            400,
            "InvalidParameterException",
            search(&connect, json!({ "InstanceId": "not-an-instance" })).await,
        ),
        (
            "a search naming an instance this account does not hold",
            404,
            "ResourceNotFoundException",
            search(&connect, json!({ "InstanceId": ABSENT_ID })).await,
        ),
        (
            "a read naming an instance label of another form",
            400,
            "InvalidParameterException",
            get(&connect, "not-an-instance", &held).await,
        ),
        (
            "a read naming a template label of another form",
            400,
            "InvalidParameterException",
            get(&connect, &instance_id, "not-a-template").await,
        ),
        (
            "a read naming a template the instance does not hold",
            404,
            "ResourceNotFoundException",
            get(&connect, &instance_id, ABSENT_ID).await,
        ),
        (
            "a create naming an instance this account does not hold",
            404,
            "ResourceNotFoundException",
            create(
                &connect,
                ABSENT_ID,
                template("Escalation to Sales", None, json!({})),
            )
            .await,
        ),
    ];

    for (case, status, code, answer) in cases {
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code.contains(code),
            "case {case:?}: expected {code}, got {:?} {}",
            answer.error_code,
            answer.body
        );
        if status == 404 {
            assert_eq!(
                message_of(&answer),
                RESOURCE_NOT_FOUND,
                "case {case:?}: expected this plane's own sentence, got {}",
                answer.body
            );
        }
    }
}
