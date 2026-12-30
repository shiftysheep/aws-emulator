// SPDX-License-Identifier: CC0-1.0

//! Safety rules, end to end over HTTP: created in a control panel, read back, listed,
//! updated and deleted.
//!
//! Every assertion goes through the router the production emulator mounts, so these
//! exercise routing, restJson1 (de)serialization, the handlers and the shared engine
//! together.
//!
//! The rules under test, each asserted over a table that spans what it generalises over
//! rather than the one request that exposed it:
//!
//! * a created safety rule is PERSISTED: every member of the created rule is the one the
//!   request asked for, and a later read projects the same record. The table spans both
//!   kinds of rule, every `RuleType` the model declares, both values of `Inverted`,
//!   several thresholds, control lists of one to three entries and several wait periods;
//! * a safety rule's controls are the routing controls of the ONE control panel it is
//!   scoped to, so a control of another panel is refused like one that is not stored;
//! * a control panel's rules are listed together in creation order, each under the `Rule`
//!   member its own kind fills, and paged by `MaxResults`/`NextToken`;
//! * the rule configuration is stored as the request sends it: the control plane does not
//!   couple the threshold to how many controls the rule names, so a threshold below, at
//!   and above that number is served and read back unchanged;
//! * an update changes the name and the wait period of the rule it addresses and nothing
//!   else, and is refused for the other kind of rule, for an ARN holding no rule, for a
//!   name another rule of the same control panel already holds, and — by the front door
//!   ahead of it, because such a request names no resource for the call to be authorized
//!   against — for an update carrying neither kind;
//! * a deleted rule is gone, and neither the control panel that scopes a rule nor a
//!   routing control the rule references is deletable while the rule is there;
//! * a cluster is only deletable once the safety rules scoped to its control panels are
//!   gone — the rules of the default control panel, which is removed with the cluster,
//!   included;
//! * every delete a safety rule blocks states the SAME dependent sentence, whichever
//!   resource it addresses: the control panel the rules are scoped to, the cluster whose
//!   panels hold them, or the routing control they name;
//! * a write that leaves a `@required` member of its rule out — the wait period included,
//!   whose documentation names a default — is refused by the request validator ahead of the
//!   operation and changes nothing, and a wait period the request does specify is stored
//!   as it was given, whatever its value.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    answered, call, create_cluster, create_routing_control, default_control_panel_arn, enc,
    error_code, panel_with_controls, router,
};

/// The values `RuleType` declares, in the order the model declares them
/// (`smithy_query(query="shape",shape="RuleType")`).
const RULE_TYPES: &[&str] = &["ATLEAST", "AND", "OR"];

/// The `Status` a resource reports before its deployment is due, of the set
/// `smithy_query(query="shape",shape="Status")` declares.
const STATUS_PENDING: &str = "PENDING";

/// The account id every emulated ARN carries, which is also every resource's `Owner`.
const ACCOUNT: &str = "000000000000";

/// The ARN prefix AWS documents for recovery-control resources.
const ARN_PREFIX: &str = "arn:aws:route53-recovery-control::000000000000:";

/// The `message` of an error body, under the `message` jsonName the model gives this
/// service's error shapes (`smithy_query(query="shape",shape="ValidationException")`).
fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// The sentence a request carrying both kinds of rule is refused with: one fixed sentence
/// with no part taken from the request.
fn invalid_rule() -> String {
    "Invalid Rule provided.".to_string()
}

/// The fixed sentence an ARN that resolves to no safety rule is refused with.
fn not_found(arn: &str) -> String {
    format!("No record corresponding to safety rule Arn({arn})")
}

/// The sentence a create that references a resource this service does not hold is refused
/// with.
fn does_not_exist(resource: &str, arn: &str) -> String {
    format!("{resource} {arn} does not exist.")
}

/// The sentence an update addressed to a rule of the other kind is refused with.
fn wrong_kind(arn: &str, stored: &str, requested: &str) -> String {
    format!("Safety Rule {arn} is a {stored} rule, not a {requested} rule.")
}

/// The sentence a delete is refused with while the addressed resource still owns, or is
/// referenced by, dependents.
fn cannot_delete(resource: &str, dependents: &str) -> String {
    format!("Cannot delete a {resource} with {dependents}.")
}

/// The sentence a create or a rename whose name is already taken in its control panel is
/// refused with: the colliding rule's own id, then the name the request asked for.
fn already_exists(existing_arn: &str, name: &str) -> String {
    let existing_id = existing_arn
        .rsplit_once('/')
        .map_or(existing_arn, |(_, id)| id);
    format!("A safety rule with the specified name already exists: {existing_id}, {name}")
}

/// A `RuleConfig` body.
fn rule_config(rule_type: &str, inverted: bool, threshold: i32) -> Value {
    json!({ "Inverted": inverted, "Threshold": threshold, "Type": rule_type })
}

/// Read one safety rule back, answering the whole `DescribeSafetyRule` body.
async fn describe(router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, body) = call(router, "GET", &format!("/safetyrule/{}", enc(arn)), None).await;
    assert_eq!(
        status, 200,
        "case describe {arn}: expected 200, got {status} {body:?}"
    );
    body
}

/// Create one safety rule, answering the whole `CreateSafetyRule` body.
async fn create_rule(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/safetyrule", Some(body)).await
}

/// The thresholds to try against a rule that evaluates `evaluated` controls: the lowest
/// value, one, the published upper bound (the number of controls itself), one past it and
/// one well past it — each distinct value once.
fn thresholds(evaluated: usize) -> Vec<i32> {
    let count = evaluated as i32;
    let mut all = vec![0, 1, count, count + 1, count + 5];
    all.sort_unstable();
    all.dedup();
    all
}

/// One created-rule row: which kind, with which rule configuration and controls.
struct Case {
    label: String,
    /// `"ASSERTION"` or `"GATING"` — the member of `Rule` this kind fills.
    kind: &'static str,
    rule_type: &'static str,
    inverted: bool,
    threshold: i32,
    /// How many of the panel's routing controls the rule evaluates.
    evaluated: usize,
    wait_period_ms: i32,
}

/// RULE: a created safety rule is persisted as asked — control panel, name, wait period,
/// rule configuration and controls — and `DescribeSafetyRule` projects the same record,
/// under the member of the kind created and no other.
#[tokio::test]
async fn a_created_safety_rule_is_persisted_and_read_back() {
    let router = router();
    // Four controls: three to evaluate and one more to be a gating rule's target, so the
    // target list is demonstrably its own member and not a copy of the evaluated one.
    let (panel_arn, controls) = panel_with_controls(&router, "persisted", 4).await;

    // Rows differ along every value the projection is read off: the kind of rule, the rule
    // type, `Inverted`, the threshold, how many controls the rule evaluates and the wait
    // period.
    let mut cases: Vec<Case> = Vec::new();
    for kind in ["ASSERTION", "GATING"] {
        for (index, rule_type) in RULE_TYPES.iter().enumerate() {
            let evaluated = index + 1;
            cases.push(Case {
                label: format!("{kind} {rule_type} over {evaluated}"),
                kind,
                rule_type,
                inverted: index % 2 == 0,
                threshold: evaluated as i32,
                evaluated,
                wait_period_ms: 5000 + (index as i32) * 1500,
            });
        }
    }
    // The threshold a rule evaluating every control can still be met by one control, and
    // the wait period AWS documents as the default
    // (`smithy_query(query="doc",shape="NewAssertionRule",member="WaitPeriodMs")`).
    cases.push(Case {
        label: "ASSERTION ATLEAST 1 of 3".to_string(),
        kind: "ASSERTION",
        rule_type: "ATLEAST",
        inverted: false,
        threshold: 1,
        evaluated: 3,
        wait_period_ms: 5000,
    });
    cases.push(Case {
        label: "GATING OR with a zero threshold".to_string(),
        kind: "GATING",
        rule_type: "OR",
        inverted: true,
        threshold: 0,
        evaluated: 2,
        wait_period_ms: 1,
    });

    for case in &cases {
        let name = case.label.replace(' ', "-");
        let evaluated: Vec<String> = controls[..case.evaluated].to_vec();
        let targets: Vec<String> = controls[controls.len() - 1..].to_vec();
        let config = rule_config(case.rule_type, case.inverted, case.threshold);
        let body = if case.kind == "ASSERTION" {
            json!({
                "AssertionRule": {
                    "AssertedControls": evaluated,
                    "ControlPanelArn": panel_arn,
                    "Name": name,
                    "RuleConfig": config,
                    "WaitPeriodMs": case.wait_period_ms
                },
                "Tags": { "suite": "safety-rules" }
            })
        } else {
            json!({
                "GatingRule": {
                    "ControlPanelArn": panel_arn,
                    "GatingControls": evaluated,
                    "Name": name,
                    "RuleConfig": config,
                    "TargetControls": targets,
                    "WaitPeriodMs": case.wait_period_ms
                },
                "Tags": { "suite": "safety-rules" }
            })
        };

        let (status, created) = create_rule(&router, body).await;
        assert_eq!(
            status, 200,
            "case {}: expected CreateSafetyRule 200, got {status} {created:?}",
            case.label
        );
        let other = if case.kind == "ASSERTION" {
            "GatingRule"
        } else {
            "AssertionRule"
        };
        assert_eq!(
            created[other],
            Value::Null,
            "case {}: a rule of one kind fills only its own member, got {:?}",
            case.label,
            created[other]
        );

        let projected = if case.kind == "ASSERTION" {
            created["AssertionRule"].clone()
        } else {
            created["GatingRule"].clone()
        };
        let arn = projected["SafetyRuleArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            arn.starts_with(&format!("{panel_arn}/safetyrule/")),
            "case {}: expected an ARN nested under the control panel's, got {arn:?}",
            case.label
        );
        assert!(
            arn.starts_with(ARN_PREFIX),
            "case {}: expected a recovery-control ARN, got {arn:?}",
            case.label
        );
        assert_eq!(
            projected["ControlPanelArn"],
            json!(panel_arn),
            "case {}: expected the panel the request named, got {:?}",
            case.label,
            projected["ControlPanelArn"]
        );
        assert_eq!(
            projected["Name"],
            json!(name),
            "case {}: expected the requested name, got {:?}",
            case.label,
            projected["Name"]
        );
        assert_eq!(
            projected["WaitPeriodMs"],
            json!(case.wait_period_ms),
            "case {}: expected the requested wait period, got {:?}",
            case.label,
            projected["WaitPeriodMs"]
        );
        assert_eq!(
            projected["RuleConfig"],
            rule_config(case.rule_type, case.inverted, case.threshold),
            "case {}: expected the requested rule configuration, got {:?}",
            case.label,
            projected["RuleConfig"]
        );
        assert_eq!(
            projected["Owner"],
            json!(ACCOUNT),
            "case {}: expected owner {ACCOUNT}, got {:?}",
            case.label,
            projected["Owner"]
        );
        assert_eq!(
            projected["Status"],
            json!(STATUS_PENDING),
            "case {}: a freshly created rule is {STATUS_PENDING}, got {:?}",
            case.label,
            projected["Status"]
        );
        if case.kind == "ASSERTION" {
            assert_eq!(
                projected["AssertedControls"],
                json!(evaluated),
                "case {}: expected the asserted controls as sent, got {:?}",
                case.label,
                projected["AssertedControls"]
            );
        } else {
            assert_eq!(
                projected["GatingControls"],
                json!(evaluated),
                "case {}: expected the gating controls as sent, got {:?}",
                case.label,
                projected["GatingControls"]
            );
            assert_eq!(
                projected["TargetControls"],
                json!(targets),
                "case {}: expected the target controls as sent, got {:?}",
                case.label,
                projected["TargetControls"]
            );
        }

        // The round trip: the read answers from the stored record, so the whole body is
        // the created one again — only the derived `Status` may have moved on.
        let read = describe(&router, &arn).await;
        let mut expected = created.clone();
        let mut read_normalised = read.clone();
        for body in [&mut expected, &mut read_normalised] {
            for member in ["AssertionRule", "GatingRule"] {
                if body[member].is_object() {
                    body[member]["Status"] = Value::Null;
                }
            }
        }
        assert_eq!(
            read_normalised, expected,
            "case {}: expected DescribeSafetyRule to project the created record, got {read:?}",
            case.label
        );
    }
}

/// RULE: a control panel's safety rules are listed together in creation order, each under
/// the `Rule` member its own kind fills, and a page is cut by `MaxResults` with a
/// `NextToken` that resumes after it.
#[tokio::test]
async fn safety_rules_of_both_kinds_are_listed_in_creation_order() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "listed", 2).await;

    // Interleaved kinds, so the order under test is creation order and not kind order.
    let plan: &[(&str, &str)] = &[
        ("ASSERTION", "listed-assertion-1"),
        ("GATING", "listed-gating-1"),
        ("ASSERTION", "listed-assertion-2"),
        ("GATING", "listed-gating-2"),
    ];
    let mut created: Vec<(&str, String)> = Vec::new();
    for (kind, name) in plan {
        let body = if *kind == "ASSERTION" {
            json!({
                "AssertionRule": {
                    "AssertedControls": [controls[0]],
                    "ControlPanelArn": panel_arn,
                    "Name": name,
                    "RuleConfig": rule_config("ATLEAST", false, 1),
                    "WaitPeriodMs": 5000
                }
            })
        } else {
            json!({
                "GatingRule": {
                    "ControlPanelArn": panel_arn,
                    "GatingControls": [controls[0]],
                    "Name": name,
                    "RuleConfig": rule_config("AND", false, 1),
                    "TargetControls": [controls[1]],
                    "WaitPeriodMs": 5000
                }
            })
        };
        let (status, answer) = create_rule(&router, body).await;
        assert_eq!(
            status, 200,
            "case create {name}: expected 200, got {status} {answer:?}"
        );
        let member = if *kind == "ASSERTION" {
            "AssertionRule"
        } else {
            "GatingRule"
        };
        created.push((
            kind,
            answer[member]["SafetyRuleArn"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ));
    }

    // Rows: a page smaller than the list, each exact size, and one past it. `MaxResults`
    // is modelled `range 1..1000` (`smithy_query(query="operation",
    // operation="ListSafetyRules")`), so 1 is its published minimum.
    for page_size in [1_usize, 2, 3, 4, 5] {
        let mut walked: Vec<(String, String)> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut path = format!(
                "/controlpanel/{}/safetyrules?MaxResults={page_size}",
                enc(&panel_arn)
            );
            if let Some(token) = &next {
                path.push_str(&format!("&NextToken={}", enc(token)));
            }
            let (status, body) = call(&router, "GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case MaxResults={page_size}: expected 200, got {status} {body:?}"
            );
            let rules = body["SafetyRules"].as_array().cloned().unwrap_or_default();
            assert!(
                rules.len() <= page_size,
                "case MaxResults={page_size}: a page holds at most that many, got {}",
                rules.len()
            );
            for rule in &rules {
                let kind = if rule["ASSERTION"].is_object() {
                    "ASSERTION"
                } else {
                    "GATING"
                };
                let other = if kind == "ASSERTION" {
                    "GATING"
                } else {
                    "ASSERTION"
                };
                assert!(
                    rule[kind].is_object() && rule[other].is_null(),
                    "case MaxResults={page_size}: a listed rule fills exactly one member, got \
                     {rule:?}"
                );
                walked.push((
                    kind.to_string(),
                    rule[kind]["SafetyRuleArn"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ));
            }
            next = body["NextToken"].as_str().map(str::to_string);
            if next.is_none() {
                break;
            }
        }
        let expected: Vec<(String, String)> = created
            .iter()
            .map(|(kind, arn)| ((*kind).to_string(), arn.clone()))
            .collect();
        assert_eq!(
            walked, expected,
            "case MaxResults={page_size}: expected every rule once, in creation order, got \
             {walked:?}"
        );
    }

    // A list of a control panel that holds no rule is an empty page, not a refusal.
    let (empty_panel, _) = panel_with_controls(&router, "empty", 0).await;
    let (status, body) = call(
        &router,
        "GET",
        &format!("/controlpanel/{}/safetyrules", enc(&empty_panel)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case a panel with no rules: expected 200, got {status} {body:?}"
    );
    assert_eq!(
        body["SafetyRules"],
        json!([]),
        "case a panel with no rules: expected an empty page, got {:?}",
        body["SafetyRules"]
    );
}

/// RULE: the rule configuration is stored as the request sends it. The control plane does
/// not couple `RuleConfig$Threshold` to how many controls the rule names — the threshold is
/// how many of them must be set, and it is the DATA plane that evaluates that — so a
/// threshold below, at and above the number of controls is served and read back unchanged.
#[tokio::test]
async fn the_rule_configuration_is_stored_as_sent_whatever_the_threshold() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "threshold", 3).await;

    // Rows: both kinds, control lists of one to three entries, and every threshold from
    // the lowest to one past the number of controls and well past it.
    let mut stored = 0_usize;
    for kind in ["ASSERTION", "GATING"] {
        for evaluated in 1..=3_usize {
            for threshold in thresholds(evaluated) {
                let label = format!("{kind} threshold {threshold} over {evaluated} controls");
                let name = format!("threshold-{kind}-{evaluated}-{threshold}");
                let set: Vec<String> = controls[..evaluated].to_vec();
                let config = rule_config("ATLEAST", false, threshold);
                let member = if kind == "ASSERTION" {
                    "AssertionRule"
                } else {
                    "GatingRule"
                };
                let body = if kind == "ASSERTION" {
                    json!({
                        "AssertionRule": {
                            "AssertedControls": set,
                            "ControlPanelArn": panel_arn,
                            "Name": name,
                            "RuleConfig": config,
                            "WaitPeriodMs": 5000
                        }
                    })
                } else {
                    json!({
                        "GatingRule": {
                            "ControlPanelArn": panel_arn,
                            "GatingControls": set,
                            "Name": name,
                            "RuleConfig": config,
                            "TargetControls": [controls[0]],
                            "WaitPeriodMs": 5000
                        }
                    })
                };
                let (status, answer) = create_rule(&router, body).await;
                assert_eq!(
                    status, 200,
                    "case {label}: the control plane serves any threshold, got {status} \
                     {answer:?}"
                );
                assert_eq!(
                    answer[member]["RuleConfig"], config,
                    "case {label}: expected the configuration as sent, got {:?}",
                    answer[member]["RuleConfig"]
                );
                stored += 1;

                // And the read answers the same configuration, so it was stored rather
                // than echoed.
                let arn = answer[member]["SafetyRuleArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let read = describe(&router, &arn).await;
                assert_eq!(
                    read[member]["RuleConfig"], config,
                    "case {label}: expected the stored configuration, got {:?}",
                    read[member]["RuleConfig"]
                );
            }
        }
    }

    // Every one of them is in the control panel's own list.
    let (status, body) = call(
        &router,
        "GET",
        &format!(
            "/controlpanel/{}/safetyrules?MaxResults=1000",
            enc(&panel_arn)
        ),
        None,
    )
    .await;
    assert_eq!(status, 200, "case list: expected 200, got {status} {body:?}");
    let listed = body["SafetyRules"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        listed.len(),
        stored,
        "case after the whole table: expected every created rule stored, got {}",
        listed.len()
    );
}

/// RULE: a create that only REFERENCES a resource this service does not hold is refused on
/// its input with `ValidationException` (400) naming that resource, and a request carrying
/// both kinds of rule is refused the same way.
#[tokio::test]
async fn a_create_naming_an_unstored_resource_or_both_kinds_is_refused() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "referenced", 1).await;
    let unstored_panel = format!("{ARN_PREFIX}controlpanel/00000000-0000-0000-0000-000000000000");
    let unstored_control = format!("{panel_arn}/routingcontrol/00000000-0000-0000-0000-000000000000");

    let assertion = |panel: &str, control: &str, name: &str| {
        json!({
            "AssertionRule": {
                "AssertedControls": [control],
                "ControlPanelArn": panel,
                "Name": name,
                "RuleConfig": rule_config("ATLEAST", false, 1),
                "WaitPeriodMs": 5000
            }
        })
    };
    let gating = |panel: &str, gating_control: &str, target: &str, name: &str| {
        json!({
            "GatingRule": {
                "ControlPanelArn": panel,
                "GatingControls": [gating_control],
                "Name": name,
                "RuleConfig": rule_config("AND", false, 1),
                "TargetControls": [target],
                "WaitPeriodMs": 5000
            }
        })
    };

    // (case, body, the sentence it must be refused with)
    let rows: Vec<(String, Value, String)> = vec![
        (
            "an assertion rule in an unstored control panel".to_string(),
            assertion(&unstored_panel, &controls[0], "unstored-panel"),
            does_not_exist("Control Panel", &unstored_panel),
        ),
        (
            "a gating rule in an unstored control panel".to_string(),
            gating(&unstored_panel, &controls[0], &controls[0], "unstored-panel-gating"),
            does_not_exist("Control Panel", &unstored_panel),
        ),
        (
            "an assertion rule over an unstored routing control".to_string(),
            assertion(&panel_arn, &unstored_control, "unstored-control"),
            does_not_exist("Routing Control", &unstored_control),
        ),
        (
            "a gating rule whose TARGET control is unstored".to_string(),
            gating(&panel_arn, &controls[0], &unstored_control, "unstored-target"),
            does_not_exist("Routing Control", &unstored_control),
        ),
        (
            "both kinds of rule at once".to_string(),
            json!({
                "AssertionRule": assertion(&panel_arn, &controls[0], "both-assertion")["AssertionRule"],
                "GatingRule": gating(&panel_arn, &controls[0], &controls[0], "both-gating")["GatingRule"]
            }),
            invalid_rule(),
        ),
    ];

    for (case, body, expected) in &rows {
        let (status, answer) = create_rule(&router, body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case}: expected ValidationException, got {answer:?}"
        );
        let actual = message(&answer);
        assert_eq!(
            &actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
    }

    // A name already taken inside the control panel that scopes it is refused the same
    // way: 400, not a transient class a retry could win.
    let (status, answer) = create_rule(
        &router,
        assertion(&panel_arn, &controls[0], "taken-name"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the first rule under a name: expected 200, got {status} {answer:?}"
    );
    let taken_arn = answer["AssertionRule"]["SafetyRuleArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, answer) =
        create_rule(&router, assertion(&panel_arn, &controls[0], "taken-name")).await;
    assert_eq!(
        status, 400,
        "case a second rule under the same name: expected 400, got {status} {answer:?}"
    );
    let actual = message(&answer);
    assert_eq!(
        actual,
        already_exists(&taken_arn, "taken-name"),
        "case a second rule under the same name: expected the already-exists sentence, got \
         {actual:?}"
    );

    // A routing control of ANOTHER control panel is not referenceable either: a rule's
    // controls are the controls of the panel it is scoped to.
    let (other_panel, other_controls) = panel_with_controls(&router, "other", 1).await;
    for (case, body, refused_arn) in [
        (
            "an asserted control of another control panel",
            assertion(&panel_arn, &other_controls[0], "foreign-asserted"),
            other_controls[0].clone(),
        ),
        (
            "a gating control of another control panel",
            gating(&panel_arn, &other_controls[0], &controls[0], "foreign-gating"),
            other_controls[0].clone(),
        ),
        (
            "a target control of another control panel",
            gating(&panel_arn, &controls[0], &other_controls[0], "foreign-target"),
            other_controls[0].clone(),
        ),
        (
            // And the other way round, so the rule is about the panel the rule names and
            // not about which panel came first.
            "a control of the first panel, in a rule scoped to the second",
            assertion(&other_panel, &controls[0], "foreign-reversed"),
            controls[0].clone(),
        ),
    ] {
        let (status, answer) = create_rule(&router, body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {answer:?}"
        );
        let actual = message(&answer);
        assert_eq!(
            actual,
            does_not_exist("Routing Control", &refused_arn),
            "case {case}: expected the does-not-exist sentence, got {actual:?}"
        );
    }
}

/// RULE: an update moves the rule it addresses onto the name and wait period it carries
/// and changes nothing else; the kinds do not cross, and an ARN holding no rule is
/// `ResourceNotFoundException` (404).
#[tokio::test]
async fn an_update_persists_the_name_and_wait_period_of_the_rule_it_addresses() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "updated", 2).await;

    let assertion_body = json!({
        "AssertionRule": {
            "AssertedControls": [controls[0], controls[1]],
            "ControlPanelArn": panel_arn,
            "Name": "updated-assertion",
            "RuleConfig": rule_config("ATLEAST", false, 2),
            "WaitPeriodMs": 5000
        }
    });
    let gating_body = json!({
        "GatingRule": {
            "ControlPanelArn": panel_arn,
            "GatingControls": [controls[0]],
            "Name": "updated-gating",
            "RuleConfig": rule_config("AND", true, 1),
            "TargetControls": [controls[1]],
            "WaitPeriodMs": 5000
        }
    });
    let (status, assertion) = create_rule(&router, assertion_body).await;
    assert_eq!(status, 200, "case create assertion: got {status} {assertion:?}");
    let assertion_arn = assertion["AssertionRule"]["SafetyRuleArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, gating) = create_rule(&router, gating_body).await;
    assert_eq!(status, 200, "case create gating: got {status} {gating:?}");
    let gating_arn = gating["GatingRule"]["SafetyRuleArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // Rows: both kinds, and wait periods spanning a shorter one, a longer one and the
    // value the rule already carries (which changes nothing).
    let rows: Vec<(&str, &str, &str, &str, i32)> = vec![
        ("assertion renamed and slowed", "ASSERTION", &assertion_arn, "assertion-renamed", 60_000),
        ("assertion hurried", "ASSERTION", &assertion_arn, "assertion-renamed", 1),
        ("assertion unchanged", "ASSERTION", &assertion_arn, "assertion-renamed", 1),
        ("gating renamed and slowed", "GATING", &gating_arn, "gating-renamed", 7_500),
        ("gating hurried", "GATING", &gating_arn, "gating-renamed", 250),
    ];

    for (case, kind, arn, name, wait_period_ms) in &rows {
        let member = if *kind == "ASSERTION" {
            "AssertionRule"
        } else {
            "GatingRule"
        };
        let update_member = if *kind == "ASSERTION" {
            "AssertionRuleUpdate"
        } else {
            "GatingRuleUpdate"
        };
        let before = describe(&router, arn).await;
        let (status, updated) = call(
            &router,
            "PUT",
            "/safetyrule",
            Some(json!({
                update_member: {
                    "Name": name,
                    "SafetyRuleArn": arn,
                    "WaitPeriodMs": wait_period_ms
                }
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected UpdateSafetyRule 200, got {status} {updated:?}"
        );
        assert_eq!(
            updated[member]["Name"],
            json!(name),
            "case {case}: expected the requested name, got {:?}",
            updated[member]["Name"]
        );
        assert_eq!(
            updated[member]["WaitPeriodMs"],
            json!(wait_period_ms),
            "case {case}: expected the requested wait period, got {:?}",
            updated[member]["WaitPeriodMs"]
        );
        // Everything an update does not touch is the stored value still.
        for untouched in ["RuleConfig", "ControlPanelArn", "SafetyRuleArn", "Owner"] {
            assert_eq!(
                updated[member][untouched], before[member][untouched],
                "case {case}: an update changes only the name and the wait period, but \
                 {untouched} became {:?}",
                updated[member][untouched]
            );
        }
        // And the read answers the update, so it was persisted rather than echoed.
        let read = describe(&router, arn).await;
        assert_eq!(
            read[member]["Name"],
            json!(name),
            "case {case}: expected the stored name, got {:?}",
            read[member]["Name"]
        );
        assert_eq!(
            read[member]["WaitPeriodMs"],
            json!(wait_period_ms),
            "case {case}: expected the stored wait period, got {:?}",
            read[member]["WaitPeriodMs"]
        );
    }

    // The kinds do not cross, and neither does an ARN holding no rule.
    let unstored = format!("{panel_arn}/safetyrule/00000000-0000-0000-0000-000000000000");
    let refusals: Vec<(String, Value, u16, &str, String)> = vec![
        (
            "a gating update addressed to an assertion rule".to_string(),
            json!({ "GatingRuleUpdate": { "Name": "crossed", "SafetyRuleArn": assertion_arn, "WaitPeriodMs": 5000 } }),
            400,
            "ValidationException",
            wrong_kind(&assertion_arn, "ASSERTION", "GATING"),
        ),
        (
            "an assertion update addressed to a gating rule".to_string(),
            json!({ "AssertionRuleUpdate": { "Name": "crossed", "SafetyRuleArn": gating_arn, "WaitPeriodMs": 5000 } }),
            400,
            "ValidationException",
            wrong_kind(&gating_arn, "GATING", "ASSERTION"),
        ),
        (
            "an update addressed to an ARN holding no rule".to_string(),
            json!({ "AssertionRuleUpdate": { "Name": "absent", "SafetyRuleArn": unstored, "WaitPeriodMs": 5000 } }),
            404,
            "ResourceNotFoundException",
            not_found(&unstored),
        ),
        (
            "an update carrying neither kind".to_string(),
            json!({}),
            401,
            "UnauthorizedException",
            // An update carries the ARN it addresses INSIDE one of its two optional
            // members, so a request carrying neither names no resource for the call to be
            // authorized against and is refused by the front door ahead of this operation
            // (`tests/all/create_safety_rule_rule_choice.rs` spans that rule).
            "Unauthorized".to_string(),
        ),
        (
            "a rename onto a name the panel's other rule holds".to_string(),
            json!({ "AssertionRuleUpdate": { "Name": "gating-renamed", "SafetyRuleArn": assertion_arn, "WaitPeriodMs": 5000 } }),
            400,
            "ValidationException",
            already_exists(&gating_arn, "gating-renamed"),
        ),
    ];

    for (case, body, expected_status, expected_code, expected_message) in &refusals {
        // The error code is read off `x-amzn-errortype`, which every refusal here names it
        // in — a modelled error of this service and the front door's own refusal alike;
        // only the modelled ones also carry it in the body's `__type`.
        let (status, code, answer) = answered(&router, "PUT", "/safetyrule", Some(body.clone())).await;
        assert_eq!(
            status, *expected_status,
            "case {case}: expected {expected_status}, got {status} {answer:?}"
        );
        assert_eq!(
            code, *expected_code,
            "case {case}: expected {expected_code}, got {code:?} in {answer:?}"
        );
        let actual = message(&answer);
        assert_eq!(
            &actual, expected_message,
            "case {case}: expected {expected_message:?}, got {actual:?}"
        );
    }
}

/// RULE: a deleted safety rule is gone — a later read of its ARN is refused with the
/// not-found sentence — and a control panel is only deletable once the rules scoped to it
/// are gone.
#[tokio::test]
async fn a_deleted_safety_rule_is_gone_and_blocks_its_panel_until_it_is() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "deleted", 1).await;

    let mut arns: Vec<String> = Vec::new();
    for (kind, name) in [("ASSERTION", "deleted-assertion"), ("GATING", "deleted-gating")] {
        let body = if kind == "ASSERTION" {
            json!({
                "AssertionRule": {
                    "AssertedControls": [controls[0]],
                    "ControlPanelArn": panel_arn,
                    "Name": name,
                    "RuleConfig": rule_config("ATLEAST", false, 1),
                    "WaitPeriodMs": 5000
                }
            })
        } else {
            json!({
                "GatingRule": {
                    "ControlPanelArn": panel_arn,
                    "GatingControls": [controls[0]],
                    "Name": name,
                    "RuleConfig": rule_config("OR", false, 1),
                    "TargetControls": [controls[0]],
                    "WaitPeriodMs": 5000
                }
            })
        };
        let (status, created) = create_rule(&router, body).await;
        assert_eq!(status, 200, "case create {name}: got {status} {created:?}");
        let member = if kind == "ASSERTION" {
            "AssertionRule"
        } else {
            "GatingRule"
        };
        arns.push(
            created[member]["SafetyRuleArn"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
    }

    // The panel still holds both rules, so it is not deletable yet — and neither is the
    // routing control the rules reference.
    let (status, refused) = call(
        &router,
        "DELETE",
        &format!("/controlpanel/{}", enc(&panel_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case a panel still holding rules: expected 400, got {status} {refused:?}"
    );
    // Its only routing control is the one both rules name, so the dependent rule is what
    // the refusal reports — the panel's routing controls are what a panel delete reports.
    let (status, refused) = call(
        &router,
        "DELETE",
        &format!("/routingcontrol/{}", enc(&controls[0])),
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case a routing control a rule references: expected 400, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case a routing control a rule references: expected ValidationException, got \
         {refused:?}"
    );
    let actual = message(&refused);
    assert_eq!(
        actual,
        cannot_delete("Routing Control", "Safety Rules"),
        "case a routing control a rule references: expected the cannot-delete sentence, got \
         {actual:?}"
    );

    for arn in &arns {
        let (status, deleted) = call(
            &router,
            "DELETE",
            &format!("/safetyrule/{}", enc(arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case delete {arn}: expected 200, got {status} {deleted:?}"
        );

        // Gone: the read of the same ARN is refused with the fixed sentence, and so is a
        // second delete.
        for (case, method) in [("read", "GET"), ("second delete", "DELETE")] {
            let (status, gone) = call(
                &router,
                method,
                &format!("/safetyrule/{}", enc(arn)),
                None,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case} of the deleted {arn}: expected 404, got {status} {gone:?}"
            );
            assert_eq!(
                error_code(&gone),
                "ResourceNotFoundException",
                "case {case} of the deleted {arn}: expected ResourceNotFoundException, got \
                 {gone:?}"
            );
            let actual = message(&gone);
            assert_eq!(
                actual,
                not_found(arn),
                "case {case} of the deleted {arn}: expected the not-found sentence, got \
                 {actual:?}"
            );
        }
    }

    // With both rules gone the panel's own list is empty again, and the routing control
    // they referenced is deletable.
    let (status, body) = call(
        &router,
        "GET",
        &format!("/controlpanel/{}/safetyrules", enc(&panel_arn)),
        None,
    )
    .await;
    assert_eq!(status, 200, "case list after deletes: got {status} {body:?}");
    assert_eq!(
        body["SafetyRules"],
        json!([]),
        "case list after deletes: expected an empty page, got {:?}",
        body["SafetyRules"]
    );
    let (status, deleted) = call(
        &router,
        "DELETE",
        &format!("/routingcontrol/{}", enc(&controls[0])),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case the routing control once no rule references it: expected 200, got {status} \
         {deleted:?}"
    );
}

/// The members of a new rule that name a routing control, by kind
/// (`smithy_query(query="shape",shape="NewAssertionRule,NewGatingRule")`): a rule
/// EVALUATES controls through `AssertedControls`, and GATES them through `GatingControls`
/// and `TargetControls`.
const ASSERTED_CONTROLS: &str = "AssertedControls";
const GATING_CONTROLS: &str = "GatingControls";
const TARGET_CONTROLS: &str = "TargetControls";

/// A `CreateSafetyRule` body of either kind, scoped to `panel_arn` and naming `controls` —
/// which a rule of either kind may name none of, because neither
/// `NewAssertionRule$AssertedControls` nor `NewGatingRule$GatingControls`/`TargetControls`
/// carries a length constraint
/// (`smithy_query(query="shape",shape="NewAssertionRule,NewGatingRule")`).
///
/// `names_control` picks WHICH of those members carries `controls`: `None` puts them under
/// every control member the kind has, and naming one of them leaves the other member of a
/// gating rule empty — which is how a case says the way its rule reaches a routing control.
fn new_rule_body(
    kind: &str,
    panel_arn: &str,
    name: &str,
    config: Value,
    controls: &[String],
    wait_period_ms: i32,
    names_control: Option<&str>,
) -> Value {
    let named = |member: &str| -> Vec<String> {
        if names_control.is_none_or(|chosen| chosen == member) {
            controls.to_vec()
        } else {
            Vec::new()
        }
    };
    if kind == "ASSERTION" {
        json!({
            "AssertionRule": {
                "AssertedControls": named(ASSERTED_CONTROLS),
                "ControlPanelArn": panel_arn,
                "Name": name,
                "RuleConfig": config,
                "WaitPeriodMs": wait_period_ms
            }
        })
    } else {
        json!({
            "GatingRule": {
                "ControlPanelArn": panel_arn,
                "GatingControls": named(GATING_CONTROLS),
                "Name": name,
                "RuleConfig": config,
                "TargetControls": named(TARGET_CONTROLS),
                "WaitPeriodMs": wait_period_ms
            }
        })
    }
}

/// One cluster-teardown row: the safety rules the cluster's DEFAULT control panel holds
/// when the delete of the cluster is attempted, and the kind of dependent the refusal
/// names.
struct ClusterCase {
    label: &'static str,
    /// `"ASSERTION"` or `"GATING"` — the member of `Rule` this kind fills.
    kind: &'static str,
    rule_type: &'static str,
    inverted: bool,
    threshold: i32,
    wait_period_ms: i32,
    /// How many rules of this shape the default panel holds.
    rules: usize,
    /// How many routing controls the default panel holds, all of which every rule of the
    /// row names.
    controls: usize,
    /// The dependents the refusal reports: a cluster states the routing controls it still
    /// owns ahead of the rules that reference them.
    dependents: &'static str,
}

/// RULE: a resource is only deletable once every dependent stored under it is gone,
/// including the dependents held by the resource it is removed together with — so a
/// cluster whose control panels still hold safety rules is refused with the same
/// cannot-delete sentence a control panel holding rules is refused with, and no safety
/// rule is ever left naming a control panel that has been removed.
#[tokio::test]
async fn a_cluster_is_not_deletable_while_its_panels_still_hold_safety_rules() {
    let router = router();

    // Rows differ along the kind of rule, its rule configuration, how many rules the panel
    // holds and whether those rules name any routing control at all.
    let cases: &[ClusterCase] = &[
        ClusterCase {
            label: "one assertion rule naming no control",
            kind: "ASSERTION",
            rule_type: "ATLEAST",
            inverted: false,
            threshold: 1,
            wait_period_ms: 5000,
            rules: 1,
            controls: 0,
            dependents: "Safety Rules",
        },
        ClusterCase {
            label: "one gating rule naming no control",
            kind: "GATING",
            rule_type: "OR",
            inverted: true,
            threshold: 0,
            wait_period_ms: 1,
            rules: 1,
            controls: 0,
            dependents: "Safety Rules",
        },
        ClusterCase {
            label: "three assertion rules naming no control",
            kind: "ASSERTION",
            rule_type: "AND",
            inverted: false,
            threshold: 3,
            wait_period_ms: 60000,
            rules: 3,
            controls: 0,
            dependents: "Safety Rules",
        },
        ClusterCase {
            label: "an assertion rule over the panel's two routing controls",
            kind: "ASSERTION",
            rule_type: "ATLEAST",
            inverted: false,
            threshold: 2,
            wait_period_ms: 5000,
            rules: 1,
            controls: 2,
            dependents: "Routing Controls",
        },
        ClusterCase {
            label: "a gating rule over the panel's routing control",
            kind: "GATING",
            rule_type: "OR",
            inverted: false,
            threshold: 1,
            wait_period_ms: 5000,
            rules: 1,
            controls: 1,
            dependents: "Routing Controls",
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        let cluster = create_cluster(&router, json!({ "ClusterName": format!("teardown-{index}") }))
            .await;
        let cluster_arn = cluster["ClusterArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let panel_arn = default_control_panel_arn(&router, &cluster_arn).await;

        let mut control_arns: Vec<String> = Vec::new();
        for n in 0..case.controls {
            let control = create_routing_control(
                &router,
                json!({
                    "ClusterArn": cluster_arn,
                    "ControlPanelArn": panel_arn,
                    "RoutingControlName": format!("teardown-{index}-control-{n}")
                }),
            )
            .await;
            control_arns.push(
                control["RoutingControlArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
        }

        let member = if case.kind == "ASSERTION" {
            "AssertionRule"
        } else {
            "GatingRule"
        };
        let mut rule_arns: Vec<String> = Vec::new();
        for n in 0..case.rules {
            let body = new_rule_body(
                case.kind,
                &panel_arn,
                &format!("teardown-{index}-rule-{n}"),
                rule_config(case.rule_type, case.inverted, case.threshold),
                &control_arns,
                case.wait_period_ms,
                None,
            );
            let (status, created) = create_rule(&router, body).await;
            assert_eq!(
                status, 200,
                "case {label}: expected CreateSafetyRule 200, got {status} {created:?}"
            );
            rule_arns.push(
                created[member]["SafetyRuleArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
        }

        // The cluster still owns dependents, so its delete is refused rather than taking
        // the default control panel — and the rules scoped to it — down with it.
        let (status, refused) = call(
            &router,
            "DELETE",
            &format!("/cluster/{}", enc(&cluster_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {label}: expected 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {label}: expected ValidationException, got {refused:?}"
        );
        let actual = message(&refused);
        assert_eq!(
            actual,
            cannot_delete("Cluster", case.dependents),
            "case {label}: expected the cannot-delete sentence, got {actual:?}"
        );

        // Nothing moved: the cluster, its default panel and every rule under it are still
        // served.
        let (status, read) = call(
            &router,
            "GET",
            &format!("/cluster/{}", enc(&cluster_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label} after the refusal: expected the cluster to still be served, got \
             {status} {read:?}"
        );
        let (status, listed) = call(
            &router,
            "GET",
            &format!("/controlpanel/{}/safetyrules", enc(&panel_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label} after the refusal: expected the panel's rules to still list, got \
             {status} {listed:?}"
        );
        let listed_count = listed["SafetyRules"].as_array().map_or(0, Vec::len);
        assert_eq!(
            listed_count, case.rules,
            "case {label} after the refusal: expected {} rules, got {listed_count} in \
             {listed:?}",
            case.rules
        );

        // Tear down from the leaves up: the rules, then the controls they named, then the
        // cluster, which only now succeeds.
        for arn in &rule_arns {
            let (status, deleted) =
                call(&router, "DELETE", &format!("/safetyrule/{}", enc(arn)), None).await;
            assert_eq!(
                status, 200,
                "case {label}: expected DeleteSafetyRule 200 for {arn}, got {status} \
                 {deleted:?}"
            );
        }
        for arn in &control_arns {
            let (status, deleted) = call(
                &router,
                "DELETE",
                &format!("/routingcontrol/{}", enc(arn)),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label}: expected DeleteRoutingControl 200 for {arn}, got {status} \
                 {deleted:?}"
            );
        }
        let (status, deleted) = call(
            &router,
            "DELETE",
            &format!("/cluster/{}", enc(&cluster_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label} once nothing is left under it: expected 200, got {status} \
             {deleted:?}"
        );

        // The cluster and its default panel are gone together, and no rule outlived them.
        for (what, path) in [
            ("cluster", format!("/cluster/{}", enc(&cluster_arn))),
            (
                "default control panel",
                format!("/controlpanel/{}", enc(&panel_arn)),
            ),
        ] {
            let (status, gone) = call(&router, "GET", &path, None).await;
            assert_eq!(
                status, 404,
                "case {label}: expected the deleted {what} to answer 404, got {status} \
                 {gone:?}"
            );
        }
        for arn in &rule_arns {
            let (status, gone) =
                call(&router, "GET", &format!("/safetyrule/{}", enc(arn)), None).await;
            assert_eq!(
                status, 404,
                "case {label}: expected no rule to outlive the cluster, got {status} {gone:?} \
                 for {arn}"
            );
            let actual = message(&gone);
            assert_eq!(
                actual,
                not_found(arn),
                "case {label}: expected the not-found sentence for {arn}, got {actual:?}"
            );
        }
    }
}

/// One row of the safety-rule dependent refusal: the fixture to build, which resource the
/// delete addresses, and the kind of resource its refusal names.
struct DependentCase {
    label: &'static str,
    /// `"ASSERTION"` or `"GATING"` — the member of `Rule` this kind fills.
    kind: &'static str,
    rule_type: &'static str,
    /// How many rules of that kind the control panel holds.
    rules: usize,
    /// The member those rules name the panel's one routing control under, or `None` for
    /// rules that name no control at all.
    names_control: Option<&'static str>,
    /// Which resource the delete addresses: `"cluster"`, `"controlpanel"` or
    /// `"routingcontrol"`.
    addressed: &'static str,
    /// The resource its refusal states, in the title case the sentence writes it with.
    resource: &'static str,
}

/// RULE: every delete this service refuses because safety rules still depend on the
/// resource it addresses states ONE sentence — the shared cannot-delete sentence with the
/// safety rules as the dependents — whichever resource that is: the control panel the
/// rules are scoped to, the cluster whose control panels hold them, or the routing control
/// they name. Once those rules are gone the same delete succeeds, so the refusal is about
/// the rules and nothing else.
#[tokio::test]
async fn every_delete_a_safety_rule_blocks_states_the_one_dependent_sentence() {
    let router = router();

    // Rows differ along which resource the delete addresses, the kind and configuration of
    // the depending rules, how many of them there are, and — for a routing control — which
    // member of the rule reaches it.
    let cases: &[DependentCase] = &[
        DependentCase {
            label: "a control panel holding one assertion rule",
            kind: "ASSERTION",
            rule_type: "ATLEAST",
            rules: 1,
            names_control: None,
            addressed: "controlpanel",
            resource: "Control Panel",
        },
        DependentCase {
            label: "a control panel holding three gating rules",
            kind: "GATING",
            rule_type: "OR",
            rules: 3,
            names_control: None,
            addressed: "controlpanel",
            resource: "Control Panel",
        },
        DependentCase {
            label: "a cluster whose default panel holds one gating rule",
            kind: "GATING",
            rule_type: "AND",
            rules: 1,
            names_control: None,
            addressed: "cluster",
            resource: "Cluster",
        },
        DependentCase {
            label: "a cluster whose default panel holds two assertion rules",
            kind: "ASSERTION",
            rule_type: "ATLEAST",
            rules: 2,
            names_control: None,
            addressed: "cluster",
            resource: "Cluster",
        },
        DependentCase {
            label: "a routing control an assertion rule evaluates",
            kind: "ASSERTION",
            rule_type: "ATLEAST",
            rules: 1,
            names_control: Some(ASSERTED_CONTROLS),
            addressed: "routingcontrol",
            resource: "Routing Control",
        },
        DependentCase {
            label: "a routing control a gating rule gates",
            kind: "GATING",
            rule_type: "OR",
            rules: 1,
            names_control: Some(GATING_CONTROLS),
            addressed: "routingcontrol",
            resource: "Routing Control",
        },
        DependentCase {
            label: "a routing control a gating rule targets",
            kind: "GATING",
            rule_type: "OR",
            rules: 2,
            names_control: Some(TARGET_CONTROLS),
            addressed: "routingcontrol",
            resource: "Routing Control",
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        let fixture = format!("dependent-{index}");

        // A cluster row has to be refused for its RULES rather than for a panel or a
        // control it still owns, so its rules live in the default control panel the
        // cluster is removed together with and name no routing control.
        let (cluster_arn, panel_arn, controls) = if case.addressed == "cluster" {
            let cluster =
                create_cluster(&router, json!({ "ClusterName": format!("{fixture}-cluster") }))
                    .await;
            let cluster_arn = cluster["ClusterArn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let panel_arn = default_control_panel_arn(&router, &cluster_arn).await;
            (cluster_arn, panel_arn, Vec::new())
        } else {
            let (panel_arn, controls) = panel_with_controls(
                &router,
                &fixture,
                usize::from(case.names_control.is_some()),
            )
            .await;
            (String::new(), panel_arn, controls)
        };

        let member = if case.kind == "ASSERTION" {
            "AssertionRule"
        } else {
            "GatingRule"
        };
        let mut rule_arns: Vec<String> = Vec::new();
        for n in 0..case.rules {
            let (status, created) = create_rule(
                &router,
                new_rule_body(
                    case.kind,
                    &panel_arn,
                    &format!("{fixture}-rule-{n}"),
                    rule_config(case.rule_type, false, 1),
                    &controls,
                    5000,
                    case.names_control,
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label}: expected CreateSafetyRule 200, got {status} {created:?}"
            );
            rule_arns.push(
                created[member]["SafetyRuleArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
        }

        let path = match case.addressed {
            "cluster" => format!("/cluster/{}", enc(&cluster_arn)),
            "controlpanel" => format!("/controlpanel/{}", enc(&panel_arn)),
            _ => format!("/routingcontrol/{}", enc(&controls[0])),
        };

        let (status, refused) = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            status, 400,
            "case {label}: expected 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {label}: expected ValidationException, got {refused:?}"
        );
        let actual = message(&refused);
        assert_eq!(
            actual,
            cannot_delete(case.resource, "Safety Rules"),
            "case {label}: expected the cannot-delete sentence naming the safety rules, got \
             {actual:?}"
        );

        // The refusal left the tree alone: every rule that blocked it is still served.
        for arn in &rule_arns {
            let (status, read) =
                call(&router, "GET", &format!("/safetyrule/{}", enc(arn)), None).await;
            assert_eq!(
                status, 200,
                "case {label} after the refusal: expected {arn} to still be served, got \
                 {status} {read:?}"
            );
        }

        // With the rules gone, the very same delete succeeds — so what it was refused for
        // is the rules.
        for arn in &rule_arns {
            let (status, deleted) =
                call(&router, "DELETE", &format!("/safetyrule/{}", enc(arn)), None).await;
            assert_eq!(
                status, 200,
                "case {label}: expected DeleteSafetyRule 200 for {arn}, got {status} \
                 {deleted:?}"
            );
        }
        let (status, deleted) = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case {label} once no rule depends on it: expected 200, got {status} {deleted:?}"
        );
    }
}

/// The member a create carries the rules of `kind` in, and the member an update carries
/// them in (`smithy_query(query="operation",operation="CreateSafetyRule,UpdateSafetyRule")`).
fn write_carrier(kind: &str, write: &str) -> &'static str {
    match (kind, write) {
        ("ASSERTION", "POST") => "AssertionRule",
        ("ASSERTION", _) => "AssertionRuleUpdate",
        (_, "POST") => "GatingRule",
        (_, _) => "GatingRuleUpdate",
    }
}

/// A `CreateSafetyRule` body carrying every member the model declares for a rule of
/// `kind`, with the wait period `wait_period_ms`.
fn whole_create_body(
    kind: &str,
    panel_arn: &str,
    control: &str,
    name: &str,
    wait_period_ms: i32,
) -> Value {
    let member = if kind == "ASSERTION" {
        json!({
            ASSERTED_CONTROLS: [control],
            "ControlPanelArn": panel_arn,
            "Name": name,
            "RuleConfig": rule_config("ATLEAST", false, 1),
            "WaitPeriodMs": wait_period_ms
        })
    } else {
        json!({
            "ControlPanelArn": panel_arn,
            GATING_CONTROLS: [control],
            "Name": name,
            "RuleConfig": rule_config("AND", false, 1),
            TARGET_CONTROLS: [control],
            "WaitPeriodMs": wait_period_ms
        })
    };
    json!({ write_carrier(kind, "POST"): member })
}

/// An `UpdateSafetyRule` body carrying every member the model declares for an update of a
/// rule of `kind`.
fn whole_update_body(kind: &str, rule_arn: &str, name: &str, wait_period_ms: i32) -> Value {
    json!({
        write_carrier(kind, "PUT"): {
            "Name": name,
            "SafetyRuleArn": rule_arn,
            "WaitPeriodMs": wait_period_ms
        }
    })
}

/// `body` without the member `member` of the structure it carries at `carrier` — one
/// request that leaves exactly one `@required` member out.
fn without(body: &Value, carrier: &str, member: &str) -> Value {
    let mut stripped = body.clone();
    stripped[carrier]
        .as_object_mut()
        .unwrap_or_else(|| panic!("the {carrier} member of {body:?} is a structure"))
        .remove(member);
    stripped
}

/// The position in the body the validator names a member by: each member name with its
/// initial letter lowered, joined with `.` — the body member the rule travels in, then the
/// member inside it.
fn member_path(carrier: &str, member: &str) -> String {
    format!("{}.{}", lowered(carrier), lowered(member))
}

/// `name` with its initial letter lowered.
fn lowered(name: &str) -> String {
    let mut characters = name.chars();
    characters.next().map_or_else(String::new, |first| {
        format!("{}{}", first.to_lowercase(), characters.as_str())
    })
}

/// The clause the request validator states ONE absent member with, written out here rather
/// than read off the crate under test: the count of violations, then the position the
/// member sits at in the body.
fn absent_member_message(path: &str) -> String {
    format!(
        "1 validation error detected: Value null at '{path}' failed to satisfy constraint: \
         Member must not be null"
    )
}

/// RULE: every member of a safety-rule write the model marks `@required` has to be in the
/// request — `@clientOptional` beside it is Smithy's statement that a CLIENT does not
/// enforce presence, not that the service admits the member's absence — so a write that
/// leaves one out is refused ahead of the operation by the request validator, with
/// `ValidationException` (400) and the framework's clause for an absent member naming the
/// position that member sits at in the body, and nothing is created or changed. A wait
/// period, documented with a default of 5000 ms for the rules that carry one, is no
/// exception: the member is `@required`
/// (`smithy_query(query="shape",shape="NewAssertionRule,NewGatingRule,AssertionRuleUpdate,GatingRuleUpdate")`),
/// so no request creates or updates a rule without naming one.
///
/// The rows span what the rule generalises over: both writes (the create and the update),
/// both kinds of safety rule, and every `@required` member inside the carrier — the wait
/// period, the name, the rule configuration and each kind's own control lists — except the
/// control panel ARN, whose absence names no resource for the front door ahead of this
/// layer and is answered there instead (`tests/all/create_safety_rule_rule_choice.rs`).
#[tokio::test]
async fn a_safety_rule_write_that_leaves_a_required_member_out_is_refused_before_the_operation() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "absent", 1).await;
    let control = controls[0].clone();

    // One stored rule of each kind, so every row can be shown to have changed nothing.
    let mut stored: Vec<(&str, String)> = Vec::new();
    for kind in ["ASSERTION", "GATING"] {
        let carrier = write_carrier(kind, "POST");
        let (status, created) = create_rule(
            &router,
            whole_create_body(
                kind,
                &panel_arn,
                &control,
                &format!("absent-{kind}-baseline"),
                5_000,
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case the {kind} baseline rule: expected 200, got {status} {created:?}"
        );
        stored.push((
            kind,
            created[carrier]["SafetyRuleArn"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ));
    }
    let listed_before = call(
        &router,
        "GET",
        &format!("/controlpanel/{}/safetyrules", enc(&panel_arn)),
        None,
    )
    .await;

    // `(the member each row leaves out, which kind of rule it belongs to)`, for the create
    // and then for the update of the rule of that kind.
    let created_members: Vec<(&str, &str)> = vec![
        ("WaitPeriodMs", "ASSERTION"),
        ("WaitPeriodMs", "GATING"),
        ("Name", "ASSERTION"),
        ("Name", "GATING"),
        ("RuleConfig", "ASSERTION"),
        ("RuleConfig", "GATING"),
        (ASSERTED_CONTROLS, "ASSERTION"),
        (GATING_CONTROLS, "GATING"),
        (TARGET_CONTROLS, "GATING"),
    ];
    let updated_members: Vec<(&str, &str)> = vec![
        ("WaitPeriodMs", "ASSERTION"),
        ("WaitPeriodMs", "GATING"),
        ("Name", "ASSERTION"),
        ("Name", "GATING"),
    ];

    let mut rows: Vec<(String, &str, Value, String)> = Vec::new();
    for (member, kind) in created_members {
        let carrier = write_carrier(kind, "POST");
        let whole = whole_create_body(
            kind,
            &panel_arn,
            &control,
            &format!("absent-{kind}-{member}"),
            5_000,
        );
        rows.push((
            format!("a {kind} create with no {member}"),
            "POST",
            without(&whole, carrier, member),
            member_path(carrier, member),
        ));
    }
    for (member, kind) in updated_members {
        let carrier = write_carrier(kind, "PUT");
        let arn = stored
            .iter()
            .find(|(stored_kind, _)| *stored_kind == kind)
            .map(|(_, arn)| arn.clone())
            .unwrap_or_default();
        let whole = whole_update_body(kind, &arn, &format!("absent-{kind}-{member}"), 60_000);
        rows.push((
            format!("a {kind} update with no {member}"),
            "PUT",
            without(&whole, carrier, member),
            member_path(carrier, member),
        ));
    }

    for (case, method, body, path) in &rows {
        let (status, refused) = call(&router, method, "/safetyrule", Some(body.clone())).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: expected ValidationException, got {refused:?}"
        );
        let actual = message(&refused);
        assert_eq!(
            actual,
            absent_member_message(path),
            "case {case}: expected the absent-member clause naming {path}, got {actual:?}"
        );

        // The refusal left the store as it was: the panel's page is the same one, and each
        // baseline rule still carries what it was created with.
        let listed_after = call(
            &router,
            "GET",
            &format!("/controlpanel/{}/safetyrules", enc(&panel_arn)),
            None,
        )
        .await;
        assert_eq!(
            listed_after, listed_before,
            "case {case}: expected the panel's rules unchanged at {listed_before:?}, got \
             {listed_after:?}"
        );
        for (kind, arn) in &stored {
            let carrier = write_carrier(kind, "POST");
            let read = describe(&router, arn).await;
            assert_eq!(
                (
                    read[carrier]["Name"].clone(),
                    read[carrier]["WaitPeriodMs"].clone()
                ),
                (json!(format!("absent-{kind}-baseline")), json!(5_000)),
                "case {case}: expected the stored {kind} rule unchanged, got {read:?}"
            );
        }
    }
}

/// RULE: the wait period a safety-rule write DOES specify is the one the rule carries and
/// a later read projects, whatever its value: `WaitPeriodMs` targets a plain integer with
/// no `@range` (`smithy_query(query="shape",shape="NewAssertionRule")`), so the control
/// plane stores what the request asked for rather than holding it to a floor, a ceiling or
/// a value of its own.
///
/// The rows span what the rule generalises over: both kinds of rule, both writes, and
/// values from zero — the one that asks for no wait at all — through the one the member's
/// documentation names as the service's default, to the largest the member's type holds.
#[tokio::test]
async fn a_safety_rule_write_stores_the_wait_period_it_specifies_whatever_its_value() {
    let router = router();
    let (panel_arn, controls) = panel_with_controls(&router, "specified", 1).await;
    let control = controls[0].clone();

    // The values a row asks for, each created with and then updated onto.
    let wait_periods: [i32; 5] = [0, 1, 5_000, 60_000, i32::MAX];

    for kind in ["ASSERTION", "GATING"] {
        let carrier = write_carrier(kind, "POST");
        for (index, specified) in wait_periods.iter().enumerate() {
            let case = format!("a {kind} rule created with a wait period of {specified}");
            let name = format!("specified-{kind}-{index}");
            let (status, created) = create_rule(
                &router,
                whole_create_body(kind, &panel_arn, &control, &name, *specified),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: expected CreateSafetyRule 200, got {status} {created:?}"
            );
            assert_eq!(
                created[carrier]["WaitPeriodMs"],
                json!(specified),
                "case {case}: expected the answer to carry {specified}, got {:?}",
                created[carrier]["WaitPeriodMs"]
            );

            // Read back through the reader a caller would use, so the value was PERSISTED
            // rather than answered once.
            let arn = created[carrier]["SafetyRuleArn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let read = describe(&router, &arn).await;
            assert_eq!(
                read[carrier]["WaitPeriodMs"],
                json!(specified),
                "case {case}: expected the stored rule to carry {specified}, got {:?}",
                read[carrier]["WaitPeriodMs"]
            );

            // And the update of that same rule moves it onto the next value in the table,
            // so the update path stores what it is given too.
            let next = wait_periods[(index + 1) % wait_periods.len()];
            let case = format!("a {kind} rule updated to a wait period of {next}");
            let (status, updated) = call(
                &router,
                "PUT",
                "/safetyrule",
                Some(whole_update_body(kind, &arn, &name, next)),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: expected UpdateSafetyRule 200, got {status} {updated:?}"
            );
            let read = describe(&router, &arn).await;
            assert_eq!(
                (
                    updated[carrier]["WaitPeriodMs"].clone(),
                    read[carrier]["WaitPeriodMs"].clone()
                ),
                (json!(next), json!(next)),
                "case {case}: expected the answer and the stored rule to carry {next}, got \
                 {updated:?} and {read:?}"
            );
        }
    }
}
