// SPDX-License-Identifier: CC0-1.0

//! The ONE rule every reader of this service resolves the ARN list its request carries by,
//! asserted over the wire for each reader that selects by the identifiers its ARNs resolve to.
//!
//! A reader takes a list of resource ARNs and answers four questions about it, in this order:
//! whether the list NAMES anything at all (a member left out and a member sent empty both name
//! nothing, so both ask about the account's whole analysed inventory), whether it names more
//! resources than one request may name (refused for its LENGTH, before any entry is parsed),
//! whether each entry is an ARN of the resource that member documents (anything else refused
//! with that surface's own sentence, and one naming another account refused with the
//! cross-account sentence the whole service shares), and which of the surviving entries this
//! regional endpoint could report a resource for at all (an entry of another Region, or one
//! naming no account, selects nothing rather than being refused).
//!
//! The rows below are the three readers whose selection is the SET of inventory identifiers
//! their list resolves to — `GetEC2InstanceRecommendations$instanceArns`,
//! `GetEBSVolumeRecommendations$volumeArns` and
//! `GetLambdaFunctionRecommendations$functionArns` — crossed with the spellings the rule
//! generalises over: the two spellings of "names nothing", a list that names one resource, the
//! order and repetition of its entries, entries this endpoint can report nothing for, entries
//! that are not of the member's kind, entries of another account, and the length of the list
//! itself at and past the bound. No reader may answer a list another refuses, or resolve the
//! same list into a different selection.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::MAX_REQUESTED_IDENTIFIERS;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator_with_analysed_services_and_engine, error_code, make_analysis_due, opt_in,
    register_analysed_functions, too_many_identifiers_message,
};

/// The refusal a request about another account is answered with: the constant this service
/// words once for the condition, which names neither the member nor the account.
const CROSS_ACCOUNT_MESSAGE: &str = "Invalid permission to access another account. If this \
     is an organization account, request the management account to enable service access.";

/// A well-formed 12-digit account id that is NOT the one this emulator answers for.
const OTHER_ACCOUNT: &str = "210987654321";

/// A Region other than the endpoint these calls address: a resource of it is one this regional
/// endpoint does not analyse.
const OTHER_REGION: &str = "eu-west-1";

/// One reader whose selection its ARN list resolves to a set of inventory identifiers: how to
/// call it, the member it selects by, where its page lives in the response and what each
/// reported item carries its ARN in, plus an ARN that is well formed but NOT of the kind that
/// member documents and the sentence that surface refuses such an entry with.
struct ArnListReader {
    operation: &'static str,
    member: &'static str,
    page: &'static str,
    arn_member: &'static str,
    /// An ARN of another surface of this same service, which this member therefore does not
    /// take — the "not an ARN of this kind" case, in the form the rule generalises over.
    not_this_kind: &'static str,
    /// The sentence this surface refuses an entry that is not an ARN of its kind with, as its
    /// operation words it (`get_ec2_instance_recommendations.rs`'s
    /// `crate::state::INVALID_INSTANCE_ARN_MESSAGE`, `get_ebs_volume_recommendations.rs`'s
    /// `INVALID_VOLUME_ARN_MESSAGE` and `get_lambda_function_recommendations.rs`'s
    /// `INVALID_FUNCTION_ARN_MESSAGE`).
    invalid_arn_message: &'static str,
}

/// The readers whose answer an identifier list narrows by the identifiers its ARNs RESOLVE to,
/// with the members this service's Smithy model gives them
/// (`smithy_query(query="operation",operation="GetEC2InstanceRecommendations,GetEBSVolumeRecommendations,GetLambdaFunctionRecommendations")`).
const ARN_LIST_READERS: [ArnListReader; 3] = [
    ArnListReader {
        operation: "GetEC2InstanceRecommendations",
        member: "instanceArns",
        page: "instanceRecommendations",
        arn_member: "instanceArn",
        not_this_kind: "arn:aws:ec2:us-east-1:123456789012:volume/vol-0123456789abcdef0",
        invalid_arn_message: "Invalid instance arn.",
    },
    ArnListReader {
        operation: "GetEBSVolumeRecommendations",
        member: "volumeArns",
        page: "volumeRecommendations",
        arn_member: "volumeArn",
        not_this_kind: "arn:aws:ec2:us-east-1:123456789012:instance/i-0123456789abcdef0",
        invalid_arn_message: "Invalid volume ARN.",
    },
    ArnListReader {
        operation: "GetLambdaFunctionRecommendations",
        member: "functionArns",
        page: "lambdaFunctionRecommendations",
        arn_member: "functionArn",
        not_this_kind: "arn:aws:ec2:us-east-1:123456789012:instance/i-0123456789abcdef0",
        invalid_arn_message: "Invalid Lambda function ARN.",
    },
];

impl ArnListReader {
    /// This reader's request with its selecting member spelled as `list` — left out entirely
    /// when `list` is `None` — over a page large enough to carry the whole inventory, so the
    /// sequence reported is the selection itself rather than one page of it.
    fn request(&self, list: Option<&[String]>) -> Value {
        let mut request = json!({ "maxResults": MAX_REQUESTED_IDENTIFIERS });
        if let Some(list) = list {
            request[self.member] = json!(list);
        }
        request
    }

    /// The ARN of every item this reader reports, in the order it reports them.
    fn reported_arns(&self, case: &str, body: &Value) -> Vec<String> {
        body[self.page]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: {} must be a list, got {body}", self.page))
            .iter()
            .map(|item| {
                item[self.arn_member]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: every item must carry {}, got {item}",
                            self.arn_member
                        )
                    })
                    .to_string()
            })
            .collect()
    }
}

/// Compute Optimizer over an account whose Amazon EC2 instances, Amazon EBS volumes and Lambda
/// function versions are all analysed, enrolled and with its analysis already DUE.
///
/// The analysis becomes readable because its stored instant is moved back a span
/// ([`make_analysis_due`]), not because the suite waited for the clock to reach it, so nothing
/// here depends on how fast the host runs.
async fn analysed_emulator() -> MultiServiceRouter {
    let (router, engine): (MultiServiceRouter, Arc<engine::InMemoryEngine>) =
        emulator_with_analysed_services_and_engine();
    register_analysed_functions(&router, &engine).await;
    opt_in(&router).await;
    make_analysis_due(&engine);
    router
}

/// Call `reader` with its member spelled as `list`, asserting the call was SERVED, and report
/// the ARNs of the items it answered with.
async fn selected(
    router: &MultiServiceRouter,
    reader: &ArnListReader,
    case: &str,
    list: Option<&[String]>,
) -> Vec<String> {
    let (status, body) = call(router, reader.operation, reader.request(list)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the list to be answered with 200, got {status}: {body}"
    );
    reader.reported_arns(case, &body)
}

/// Call `reader` with its member spelled as `list`, asserting it was REFUSED with the 400
/// `InvalidParameterValueException` carrying exactly `message`.
async fn assert_refused(
    router: &MultiServiceRouter,
    reader: &ArnListReader,
    case: &str,
    list: &[String],
    message: &str,
) {
    let (status, body) = call(router, reader.operation, reader.request(Some(list))).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValueException",
        "case {case:?}: expected InvalidParameterValueException, got {body}"
    );
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        message,
        "case {case:?}: expected the refusal {message:?}, got {body}"
    );
}

/// `arn` with one of its six colon-separated fields replaced, leaving every other field — the
/// resource's own identity included — as it was.
fn arn_field(case: &str, arn: &str, field: usize, value: &str) -> String {
    let mut fields: Vec<String> = arn.splitn(6, ':').map(str::to_string).collect();
    assert_eq!(
        fields.len(),
        6,
        "case {case:?}: an ARN has six fields, got {arn:?}"
    );
    fields[field] = value.to_string();
    fields.join(":")
}

/// The same resource's ARN as the endpoint of `region` would report it.
fn in_region(case: &str, arn: &str, region: &str) -> String {
    arn_field(case, arn, 3, region)
}

/// The same ARN with its ACCOUNT field replaced — `""` for the form an ARN takes when it names
/// no account at all.
fn of_account(case: &str, arn: &str, account_id: &str) -> String {
    arn_field(case, arn, 4, account_id)
}

/// TWO SPELLINGS OF "NAMES NOTHING" ARE ONE REQUEST: every reader reads an identifier list it
/// was not sent and one it was sent EMPTY as naming no resource, so both ask about the
/// account's whole analysed inventory — never as "no resource matches".
#[tokio::test]
async fn an_absent_and_an_empty_arn_list_both_name_the_whole_inventory() {
    let router = analysed_emulator().await;

    for reader in &ARN_LIST_READERS {
        let case = format!("{} absent", reader.operation);
        let whole = selected(&router, reader, &case, None).await;
        assert!(
            !whole.is_empty(),
            "case {case:?}: the fixture must analyse at least one resource for this reader, \
             got {whole:?}"
        );

        let case = format!("{}${} sent empty", reader.operation, reader.member);
        let empty = selected(&router, reader, &case, Some(&[])).await;
        assert_eq!(
            empty, whole,
            "case {case:?}: an empty list names no resource, so it asks about the whole \
             inventory {whole:?}, got {empty:?}"
        );
    }
}

/// A LIST THAT NAMES RESOURCES SELECTS EXACTLY THEM, AS A SET: every reader admits a resource
/// whose identifier its list resolves to, so the order the entries arrived in and a repeated
/// entry name the same selection, and an entry this regional endpoint can report nothing for —
/// another Region's resource, or an ARN naming no account at all — selects nothing rather than
/// narrowing or widening what the rest of the list named.
#[tokio::test]
async fn an_arn_list_selects_the_set_of_resources_its_entries_resolve_to() {
    let router = analysed_emulator().await;

    for reader in &ARN_LIST_READERS {
        let case = format!("{} absent", reader.operation);
        let whole = selected(&router, reader, &case, None).await;
        let first = whole.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: the fixture must analyse at least one resource for this reader")
        });
        let second = whole.get(1).cloned();

        // The spellings of ONE selection, and what each must report: the list differs along
        // what membership in a set generalises over — which entries it holds, in what order,
        // how often, and entries that resolve to no resource of this endpoint.
        let mut spellings: Vec<(String, Vec<String>, Vec<String>)> = vec![
            (
                "one named resource".to_string(),
                vec![first.clone()],
                vec![first.clone()],
            ),
            (
                "the same resource twice".to_string(),
                vec![first.clone(), first.clone()],
                vec![first.clone()],
            ),
            (
                "another Region's resource".to_string(),
                vec![in_region(&case, &first, OTHER_REGION)],
                Vec::new(),
            ),
            (
                "an ARN naming no account".to_string(),
                vec![of_account(&case, &first, "")],
                Vec::new(),
            ),
            (
                "a named resource beside one of another Region".to_string(),
                vec![first.clone(), in_region(&case, &first, OTHER_REGION)],
                vec![first.clone()],
            ),
        ];
        if let Some(second) = second {
            spellings.push((
                "two named resources".to_string(),
                vec![first.clone(), second.clone()],
                vec![first.clone(), second.clone()],
            ));
            spellings.push((
                "the same two in the other order".to_string(),
                vec![second.clone(), first.clone()],
                vec![first.clone(), second.clone()],
            ));
        }

        for (spelling, list, expected) in spellings {
            let case = format!("{}${}: {spelling}", reader.operation, reader.member);
            let reported = selected(&router, reader, &case, Some(&list)).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: the list {list:?} names {expected:?}, got {reported:?}"
            );
        }
    }
}

/// EVERY READER REFUSES THE SAME ENTRIES: an entry that is not an ARN of the kind its member
/// documents is refused with that surface's own sentence, and an entry whose account field
/// names another account with the one cross-account sentence the whole service shares —
/// whichever position in the list it arrived in, and never answered as a selection resolved
/// under that other account.
#[tokio::test]
async fn an_entry_of_the_wrong_kind_or_of_another_account_is_refused_by_every_reader() {
    let router = analysed_emulator().await;

    for reader in &ARN_LIST_READERS {
        let case = format!("{} absent", reader.operation);
        let whole = selected(&router, reader, &case, None).await;
        let first = whole.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: the fixture must analyse at least one resource for this reader")
        });
        let foreign = of_account(&case, &first, OTHER_ACCOUNT);
        let wrong_kind = reader.not_this_kind.to_string();

        let rows: [(&str, Vec<String>, &str); 4] = [
            (
                "an entry that is not an ARN of this kind",
                vec![wrong_kind.clone()],
                reader.invalid_arn_message,
            ),
            (
                "one of this kind followed by one that is not",
                vec![first.clone(), wrong_kind.clone()],
                reader.invalid_arn_message,
            ),
            (
                "an entry naming another account",
                vec![foreign.clone()],
                CROSS_ACCOUNT_MESSAGE,
            ),
            (
                "one of this account followed by one of another",
                vec![first.clone(), foreign.clone()],
                CROSS_ACCOUNT_MESSAGE,
            ),
        ];

        for (spelling, list, message) in rows {
            let case = format!("{}${}: {spelling}", reader.operation, reader.member);
            assert_refused(&router, reader, &case, &list, message).await;
        }
    }
}

/// EVERY READER BOUNDS ITS LIST AT THE SAME CEILING: a list of at most
/// [`MAX_REQUESTED_IDENTIFIERS`] entries is answered and one entry past it is refused, naming
/// the member and the bound — and the length is judged BEFORE any entry is parsed, so a list
/// past the bound is refused for its length even when its entries are not ARNs of the member's
/// kind at all.
#[tokio::test]
async fn an_arn_list_longer_than_the_bound_is_refused_by_every_reader() {
    let router = analysed_emulator().await;

    for reader in &ARN_LIST_READERS {
        let case = format!("{} absent", reader.operation);
        let whole = selected(&router, reader, &case, None).await;
        let first = whole.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: the fixture must analyse at least one resource for this reader")
        });

        let bound = MAX_REQUESTED_IDENTIFIERS;
        let at_bound: Vec<String> = (0..bound).map(|_| first.clone()).collect();
        let case = format!("{}${}: {bound} entries", reader.operation, reader.member);
        let reported = selected(&router, reader, &case, Some(&at_bound)).await;
        assert_eq!(
            reported,
            vec![first.clone()],
            "case {case:?}: a list at the bound names the resources its entries resolve to, \
             got {reported:?}"
        );

        let past_bound: Vec<String> = (0..=bound).map(|_| first.clone()).collect();
        let case = format!("{}${}: {} entries", reader.operation, reader.member, bound + 1);
        assert_refused(
            &router,
            reader,
            &case,
            &past_bound,
            &too_many_identifiers_message(reader.member, bound + 1),
        )
        .await;

        // The length is judged before the entries are: the same over-long list of entries that
        // are not ARNs of this member's kind is refused for its LENGTH, not for their form.
        let past_bound_wrong_kind: Vec<String> = (0..=bound)
            .map(|_| reader.not_this_kind.to_string())
            .collect();
        let case = format!(
            "{}${}: {} entries that are not ARNs of this kind",
            reader.operation,
            reader.member,
            bound + 1
        );
        assert_refused(
            &router,
            reader,
            &case,
            &past_bound_wrong_kind,
            &too_many_identifiers_message(reader.member, bound + 1),
        )
        .await;
    }
}
