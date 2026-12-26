// SPDX-License-Identifier: CC0-1.0

//! What a `ValidationException`'s `fieldList` says about the request, end to end.
//!
//! RULE: every entry names a REQUEST member — `ValidationExceptionField$name` is "the name of
//! the request member that failed validation … a path from the request root, with the segments
//! separated by periods" — and states that member's requirement, never the value the caller
//! sent. Four things follow from that and are the subject of this suite:
//!
//! * a constraint one ELEMENT of a collection broke is stated at the collection member the
//!   request carries, with the element shape's whole declared requirement set nested in the one
//!   sentence a collection's clause states, because the position the validating walk steps into
//!   an element by names a member of the list shape and no member of the request;
//! * a `@pattern` requirement quotes the expression a value has to satisfy, which is the
//!   model's text without the pair of anchors its whole-value wrapping adds;
//! * one member's own entries state the EXPRESSION it must match before the bounds on it, the
//!   expression being the shape of the value and each bound a measure of it;
//! * a member modelled as the whole-value alternation of one of this service's resource ARNs
//!   and that resource's bare id states ONE requirement — be a valid ARN or id of that resource
//!   — whichever of its constraints the value broke.
//!
//! The message counts the failed members and states nothing else, with its count word agreeing
//! in number.

use serde_json::{json, Value};

use crate::payments_harness::{error_code, list, text, Emulator};

/// The operations whose request members this suite drives.
const GET_INSTRUMENT: &str = "GetPaymentInstrument";
const GET_RECORD: &str = "GetFinancialRecord";
const LIST_RECORDS: &str = "ListFinancialRecords";

/// The modelled refusal of a request whose own members failed validation.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The one requirement `GetPaymentInstrumentRequest$identifier` carries: its modelled
/// expression admits either this service's instrument ARN or the instrument's bare id
/// (`smithy_query(query="shape",shape="PaymentInstrumentIdentifier")`).
const INSTRUMENT_RULE: &str = "Member must be a valid payment instrument ARN or id";

/// The requirements `FinancialRecordIdentifier` and `InvoiceId` declare, as a refusal quotes
/// them: the modelled expression without the anchors of its whole-value wrapping, and the
/// modelled `@length` bounds
/// (`smithy_query(query="shape",shape="FinancialRecordIdentifier,InvoiceId")`).
const RECORD_ID_EXPRESSION: &str = "Member must satisfy regular expression pattern: \
                                    [A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?";
const RECORD_ID_FLOOR: &str = "Member must have length greater than or equal to 17";
const RECORD_ID_CEILING: &str = "Member must have length less than or equal to 23";
const INVOICE_ID_EXPRESSION: &str = r"Member must satisfy regular expression pattern: \S(.*\S)?";

/// The requirement set `FinancialRecordTypeList`'s elements declare, as a clause states it at
/// the list member: `FinancialRecordType`'s value set, listed in this front door's own order
/// (`smithy_query(query="shape",shape="FinancialRecordType")` declares `INVOICE` and
/// `CREDIT_MEMO`).
const RECORD_TYPE_SET: &str = "Member must satisfy constraint: [Member must satisfy enum value \
                               set: [CREDIT_MEMO, INVOICE]]";

/// One `fieldList` entry a case expects: the request member it names, and the requirement it
/// states.
type Entry = (&'static str, &'static str);

/// Which layer refused the request, and so which count sentence its message opens with.
#[derive(Debug, Clone, Copy)]
enum Counted {
    /// The layer that checks a request against the constraints the MODEL declares: the count
    /// word parenthesised whatever the count.
    ModelledConstraints,
    /// This service's own check of what a member that names a resource has to BE: AWS's own
    /// validation sentence, the count word agreeing in number.
    ItsOwnRule,
}

impl Counted {
    /// The message a refusal of `failed` members opens with.
    fn sentence(self, failed: usize) -> String {
        match self {
            Self::ModelledConstraints => format!("{failed} validation error(s) detected"),
            Self::ItsOwnRule if failed == 1 => "1 validation error detected".to_string(),
            Self::ItsOwnRule => format!("{failed} validation errors detected"),
        }
    }
}

/// Call `operation` with `body` and assert the refusal it answers: the modelled 400
/// `ValidationException`, the modelled reason, `fields` as its whole `fieldList` in order,
/// `counted` as its message, and nothing of `withheld` quoted anywhere in it.
///
/// `counted` is the count sentence of the LAYER that refused the request — the parenthesised
/// plural for the modelled constraints, the inflected one for this service's own check of
/// what a value has to be — with the count itself read off the entries, so a case states which
/// layer answered rather than restating the number.
async fn assert_refusal(
    case: &str,
    operation: &str,
    body: &Value,
    fields: &[(&str, &str)],
    counted: Counted,
    withheld: &[&str],
) {
    let emulator = Emulator::new();
    let (status, payload) = emulator.call(operation, body).await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, VALIDATION_EXCEPTION),
        "case {case:?}: expected the modelled 400 refusal, got {status} with {payload}"
    );
    assert_eq!(
        text(&payload, "reason"),
        FIELD_VALIDATION_FAILED,
        "case {case:?}: a member failed validation, so the model gives that reason, got {payload}"
    );
    let listed: Vec<(String, String)> = list(&payload, "fieldList")
        .iter()
        .map(|field| (text(field, "name"), text(field, "message")))
        .collect();
    let expected: Vec<(String, String)> = fields
        .iter()
        .map(|(name, message)| ((*name).to_string(), (*message).to_string()))
        .collect();
    assert_eq!(
        listed, expected,
        "case {case:?}: expected those fieldList entries in that order, got {listed:?}"
    );
    assert_eq!(
        text(&payload, "message"),
        counted.sentence(fields.len()),
        "case {case:?}: expected the count of the failed members alone, got {payload}"
    );
    let rendered = payload.to_string();
    for quoted in withheld.iter().filter(|quoted| !quoted.is_empty()) {
        assert!(
            !rendered.contains(quoted),
            "case {case:?}: the refusal must quote no submitted value, got {quoted:?} in \
             {rendered}"
        );
    }
}

#[tokio::test]
async fn a_member_that_names_a_resource_states_the_one_rule_it_carries() {
    // Every way `GetPaymentInstrumentRequest$identifier` can fail: absent, outside its length
    // bounds, and outside the ARN-or-id expression — one rule about one value, so one entry.
    let over_long = "a".repeat(200);
    let rows: &[(&str, Value, &[&str])] = &[
        ("an absent identifier", json!({}), &[]),
        ("an empty identifier", json!({ "identifier": "" }), &[]),
        (
            "an identifier past its length maximum",
            json!({ "identifier": over_long }),
            &[],
        ),
        (
            "an identifier that is neither an ARN nor an id",
            json!({ "identifier": "NOT AN INSTRUMENT" }),
            &["NOT AN INSTRUMENT"],
        ),
        (
            "an ARN of another service",
            json!({ "identifier": "arn:aws:s3:::a-bucket" }),
            &["a-bucket"],
        ),
    ];
    for (case, body, withheld) in rows {
        assert_refusal(
            case,
            GET_INSTRUMENT,
            body,
            &[("identifier", INSTRUMENT_RULE)],
            Counted::ItsOwnRule,
            withheld,
        )
        .await;
    }
}

#[tokio::test]
async fn a_members_expression_is_quoted_unanchored_and_stated_before_its_bounds() {
    // (case, the identifier submitted, the entries it is refused with)
    let rows: &[(&str, &str, &[Entry])] = &[
        (
            "an identifier under its length floor and outside its expression",
            "AB-1",
            &[
                ("identifier", RECORD_ID_EXPRESSION),
                ("identifier", RECORD_ID_FLOOR),
            ],
        ),
        (
            "an identifier past its length ceiling and outside its expression",
            "ABCD-1234-1234-1234-1234-1234",
            &[
                ("identifier", RECORD_ID_EXPRESSION),
                ("identifier", RECORD_ID_CEILING),
            ],
        ),
        (
            "an identifier within its bounds and outside its expression",
            "ABCD-1234-1234-1234",
            &[("identifier", RECORD_ID_EXPRESSION)],
        ),
        (
            "an identifier within its bounds whose groups are mis-sized",
            "AB-12345-123-12345",
            &[("identifier", RECORD_ID_EXPRESSION)],
        ),
    ];
    for (case, identifier, fields) in rows {
        assert_refusal(
            case,
            GET_RECORD,
            &json!({ "identifier": identifier }),
            fields,
            Counted::ModelledConstraints,
            &[identifier],
        )
        .await;
    }

    // The same rendering on the other member of the same request, whose expression is the
    // whitespace-trim one and which breaks no bound alongside it.
    for (case, invoice_id) in [
        ("an invoice id opening with whitespace", " 123456789"),
        ("an invoice id closing with whitespace", "123456789\t"),
        ("an invoice id of whitespace alone", " "),
    ] {
        assert_refusal(
            case,
            GET_RECORD,
            &json!({ "invoiceIdentifier": invoice_id }),
            &[("invoiceIdentifier", INVOICE_ID_EXPRESSION)],
            Counted::ModelledConstraints,
            &[invoice_id.trim()],
        )
        .await;
    }
}

#[tokio::test]
async fn an_elements_constraint_is_stated_at_the_request_member_that_holds_it() {
    // A value outside `FinancialRecordType`'s set, wherever in the list it sits and however
    // many of them there are: the constraint is the element shape's, and the member a client
    // corrects is the list.
    let rows: &[(&str, Value, &[&str])] = &[
        (
            "one element outside the set",
            json!({ "types": ["RECEIPT"] }),
            &["RECEIPT"],
        ),
        (
            "an element outside the set after a declared one",
            json!({ "types": ["INVOICE", "RECEIPT"] }),
            &["RECEIPT"],
        ),
        (
            "every element outside the set",
            json!({ "types": ["RECEIPT", "REFUND", "STATEMENT"] }),
            &["RECEIPT", "REFUND", "STATEMENT"],
        ),
        (
            "a declared value in the wrong case",
            json!({ "types": ["invoice"] }),
            &["invoice"],
        ),
    ];
    for (case, body, withheld) in rows {
        assert_refusal(
            case,
            LIST_RECORDS,
            body,
            &[("types", RECORD_TYPE_SET)],
            Counted::ModelledConstraints,
            withheld,
        )
        .await;
    }
}

#[tokio::test]
async fn the_request_member_a_list_belongs_to_is_named_for_its_own_constraints_too() {    // The list's OWN constraints are stated at the same member with the member's own
    // requirement, not with the element set: `@required`, `@length 1..20` and `@uniqueItems`
    // (`smithy_query(query="shape",shape="FinancialRecordTypeList")`).
    let rows: &[(&str, Value, &str)] = &[
        ("an absent required list", json!({}), "Member must not be null"),
        (
            "an empty list",
            json!({ "types": [] }),
            "Member must have length greater than or equal to 1",
        ),
        (
            "a repeated element",
            json!({ "types": ["INVOICE", "INVOICE"] }),
            "Member must have unique values",
        ),
    ];
    for (case, body, requirement) in rows {
        assert_refusal(
            case,
            LIST_RECORDS,
            body,
            &[("types", requirement)],
            Counted::ModelledConstraints,
            &[],
        )
        .await;
    }
}

#[tokio::test]
async fn a_rule_about_two_members_together_names_each_of_them() {
    // "Specify exactly one member … If you specify both or neither, the request fails with
    // ValidationException": the rule is about the two members together, so each one's entry
    // states it and the message counts both.
    const BOTH_MEMBERS: &str = "Exactly one of identifier or invoiceIdentifier must be set";
    // An identifier and an invoice id each within their own modelled constraints, so the rule
    // about the two of them is the only thing left to refuse.
    let identifier = "AB-1234-5678-9012";
    let invoice_id = "INV-2026-0001";
    for (case, body) in [
        ("neither member", json!({})),
        (
            "both members",
            json!({ "identifier": identifier, "invoiceIdentifier": invoice_id }),
        ),
    ] {
        assert_refusal(
            case,
            GET_RECORD,
            &body,
            &[
                ("identifier", BOTH_MEMBERS),
                ("invoiceIdentifier", BOTH_MEMBERS),
            ],
            Counted::ModelledConstraints,
            &[identifier, invoice_id],
        )
        .await;
    }
}
