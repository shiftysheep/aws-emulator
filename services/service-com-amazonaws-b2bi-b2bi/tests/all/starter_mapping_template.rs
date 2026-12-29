// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `CreateStarterMappingTemplate`, driven over the wire
//! (awsJson1_0, `x-amz-target: B2BI.CreateStarterMappingTemplate`) through the same
//! router the emulator boots.
//!
//! The rule under test: a starter mapping template is a document in the requested
//! `mappingType` (a JSON document for `JSONATA`, an XSLT stylesheet for `XSLT`) whose
//! X12 envelope carries the value the X12 standard or the request fixes for each of its
//! elements — ST01 the transaction set code, ST03 the implementation convention reference
//! when the transaction set names one, GS01 the functional identifier code of the group the
//! transaction set is sent in, GS08 the six-digit version/release code followed by that
//! convention, the interchange header's own standard codes and the control numbers of the
//! one interchange, group and transaction it describes — with a placeholder wherever the
//! caller must supply an expression (its own trading parties, dates and times, and every
//! element of the transaction set's own segments), and with nothing an EDI writer derives
//! itself (no envelope trailer, no ISA16); and it persists nothing, so the same request
//! always answers with the same template. A request that names an `outputSampleLocation` is
//! answered with that same template DERIVED FROM THE SAMPLE: the envelope's element values
//! are the sample's verbatim, and an element position of the requested transaction set's
//! table that the sample filled carries the placeholder token with the sampled value behind
//! it, while every position it did not fill keeps the bare token.
//!
//! Each test asserts that rule over a TABLE whose rows differ along what it generalises
//! over: mapping type, transaction set (with and without an implementation guide) and
//! version release.

use quick_xml::events::Event;
use serde_json::{json, Value};
// `PLACEHOLDER` is the handler's own constant, so this test cannot drift from the value it
// asserts on; `MAPPING_TYPE_VALUES` is the model's own member list.
use service_com_amazonaws_b2bi_b2bi::ops::create_starter_mapping_template::PLACEHOLDER;
use service_com_amazonaws_b2bi_b2bi::ops::types::MAPPING_TYPE_VALUES;
use service_com_amazonaws_b2bi_b2bi::ops::types::X12_VERSION_VALUES;
use service_com_amazonaws_b2bi_b2bi::scaffolded::NOT_FOUND_STATUS;

// The wire harness this test target shares: one b2bi service on one shared engine, a
// signed awsJson1_0 call, and the `__type` of an error body.
use crate::edi_parsing::{given_object, X12_850 as X12_850_SAMPLE, BUCKET};
use crate::onboarding_loop::{b2bi_router, call, error_code, s3, SIGNING_REGION};

/// The request body for one starter template.
fn request(mapping_type: &str, transaction_set: &str, version: &str) -> Value {
    json!({
        "mappingType": mapping_type,
        "templateDetails": { "x12": { "transactionSet": transaction_set, "version": version } }
    })
}

/// The `mappingTemplate` a successful call answered with.
fn mapping_template(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
    );
    body["mappingTemplate"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a mappingTemplate, got {body:?}"))
        .to_string()
}

/// The transaction, functional group and interchange objects of a JSONATA template,
/// which is a JSON document. Each one carries its own HEADER segment's elements directly:
/// the transaction its ST elements, the group its GS elements, the interchange its ISA
/// elements.
fn segments(case: &str, template: &str) -> (Value, Value, Value) {
    let document: Value = serde_json::from_str(template).unwrap_or_else(|error| {
        panic!("case {case:?}: a JSONATA template must be a JSON document, got {error}: {template}")
    });
    let interchange = &document["interchanges"][0];
    let group = &interchange["functional_groups"][0];
    let transaction = &group["transactions"][0];
    (transaction.clone(), group.clone(), interchange.clone())
}

/// Every element of `xml` in document order as `(name, text)`, the text empty for an
/// element with children. Panics when `xml` is not well-formed, which is how a generated
/// stylesheet is asserted to parse.
fn xml_elements(case: &str, xml: &str) -> Vec<(String, String)> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut elements: Vec<(String, String)> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) => {
                let name = String::from_utf8_lossy(start.name().into_inner()).to_string();
                elements.push((name, String::new()));
                open.push(elements.len() - 1);
            }
            Ok(Event::Empty(start)) => {
                let name = String::from_utf8_lossy(start.name().into_inner()).to_string();
                elements.push((name, String::new()));
            }
            Ok(Event::Text(text)) => {
                if let Some(&index) = open.last() {
                    let decoded = String::from_utf8_lossy(text.into_inner().as_ref()).to_string();
                    elements[index].1.push_str(decoded.trim());
                }
            }
            Ok(Event::End(_)) => {
                open.pop();
            }
            Ok(_) => {}
            Err(error) => panic!(
                "case {case:?}: an XSLT template must be well-formed XML, got {error}: {xml}"
            ),
        }
    }
    elements
}

/// The text of the one element named `name` in a generated stylesheet, AS WRITTEN: the
/// padding of a fixed-width X12 element belongs to the element's value, so this reading
/// trims nothing (unlike [`xml_elements`], which trims for the tests that compare codes).
fn xml_raw_text(case: &str, xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml
        .find(&open)
        .unwrap_or_else(|| panic!("case {case:?}: the stylesheet carries no <{name}>: {xml}"));
    let rest = &xml[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("case {case:?}: <{name}> is not closed: {xml}"));
    rest[..end].to_string()
}

/// The text of the one element named `name`.
fn xml_text(case: &str, elements: &[(String, String)], name: &str) -> String {
    let matching: Vec<&(String, String)> = elements.iter().filter(|(key, _)| key == name).collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: expected exactly one <{name}> element, got {}",
        matching.len()
    );
    matching[0].1.clone()
}

/// One row of the template table: the case name, the `mappingType`, the
/// `X12TransactionSet` and `X12Version` values, and what the request determines — the
/// ST01 transaction set code, the GS08 version/release/industry identifier code, the
/// ST03 implementation convention reference (absent when the transaction set names none)
/// and the name ISA11 takes at that version.
type TemplateCase<'a> = (
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    &'a str,
);

/// Element 11 of the interchange control header before X12 release 004020, in the
/// service's short form of the X12 title "Interchange Control Standards Identifier".
const ISA11_PRE_4020: &str = "ISA_11_StandardsId";
/// Element 11 of the interchange control header from X12 release 004020 on.
const ISA11_FROM_4020: &str = "ISA_11_RepetitionSeparator";

/// The table every template test below spans. Transaction sets and versions are
/// `X12TransactionSet` / `X12Version` values
/// (`smithy_query(query="shape",shape="X12TransactionSet,X12Version")`), and include
/// transaction sets the issue did not cite as well as HIPAA implementation guides.
fn template_cases() -> Vec<TemplateCase<'static>> {
    vec![
        (
            "jsonata 850 release 4010",
            "JSONATA",
            "X12_850",
            "VERSION_4010",
            "850",
            "004010",
            None,
            ISA11_PRE_4020,
        ),
        (
            "jsonata 810 release 4030",
            "JSONATA",
            "X12_810",
            "VERSION_4030",
            "810",
            "004030",
            None,
            ISA11_FROM_4020,
        ),
        (
            "jsonata 204 release 4060",
            "JSONATA",
            "X12_204",
            "VERSION_4060",
            "204",
            "004060",
            None,
            ISA11_FROM_4020,
        ),
        (
            "jsonata 837 implementation guide X222, release 5010 HIPAA",
            "JSONATA",
            "X12_837_X222",
            "VERSION_5010_HIPAA",
            "837",
            "005010X222",
            Some("X222"),
            ISA11_FROM_4020,
        ),
        (
            "xslt 850 release 4010",
            "XSLT",
            "X12_850",
            "VERSION_4010",
            "850",
            "004010",
            None,
            ISA11_PRE_4020,
        ),
        (
            "xslt 856 release 5010",
            "XSLT",
            "X12_856",
            "VERSION_5010",
            "856",
            "005010",
            None,
            ISA11_FROM_4020,
        ),
        (
            "xslt 270 implementation guide X279, release 5010 HIPAA",
            "XSLT",
            "X12_270_X279",
            "VERSION_5010_HIPAA",
            "270",
            "005010X279",
            Some("X279"),
            ISA11_FROM_4020,
        ),
    ]
}

#[tokio::test]
async fn starter_template_carries_the_values_the_request_determines() {
    let router = b2bi_router();

    for (case, mapping_type, transaction_set, version, st01, gs08, st03, isa11) in template_cases()
    {
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request(mapping_type, transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);

        if mapping_type == "JSONATA" {
            let (st, gs, isa) = segments(case, &template);
            assert_eq!(
                st["ST_01_TransactionSetIdentifierCode"].as_str(),
                Some(st01),
                "case {case:?}: ST01 must be the requested transaction set code, got {st:?}"
            );
            assert_eq!(
                st["ST_03_ImplementationConventionReference"].as_str(),
                st03,
                "case {case:?}: ST03 must be the transaction set's implementation convention, got {st:?}"
            );
            assert_eq!(
                gs["GS_08_Version"].as_str(),
                Some(gs08),
                "case {case:?}: GS08 must be the requested version/release code, got {gs:?}"
            );
            assert_eq!(
                gs["GS_07_ResponsibleAgencyCode"].as_str(),
                Some("X"),
                "case {case:?}: GS07 must be the X12 responsible agency code, got {gs:?}"
            );
            assert!(
                isa.get(isa11).is_some(),
                "case {case:?}: ISA11 must be <{isa11}> at this version, got {isa:?}"
            );
            let sender = isa["ISA_06_SenderId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !sender.contains(PLACEHOLDER) && sender.chars().count() == 15,
                "case {case:?}: ISA06 must be an interchange sender id at its fixed width of \
                 15, got {sender:?}"
            );
        } else {
            let elements = xml_elements(case, &template);
            assert_eq!(
                elements.first().map(|(name, _)| name.as_str()),
                Some("xsl:stylesheet"),
                "case {case:?}: the stylesheet's root element must be xsl:stylesheet, got {:?}",
                elements.first()
            );
            assert!(
                template.contains("version=\"1.0\""),
                "case {case:?}: the stylesheet must declare its XSLT version, got {template}"
            );
            assert!(
                template.contains("http://www.w3.org/1999/XSL/Transform"),
                "case {case:?}: the stylesheet must declare the XSLT namespace, got {template}"
            );
            assert_eq!(
                xml_text(case, &elements, "ST_01_TransactionSetIdentifierCode"),
                st01,
                "case {case:?}: ST01 must be the requested transaction set code"
            );
            assert_eq!(
                xml_text(case, &elements, "GS_08_Version"),
                gs08,
                "case {case:?}: GS08 must be the requested version/release code"
            );
            assert_eq!(
                xml_text(case, &elements, "GS_07_ResponsibleAgencyCode"),
                "X",
                "case {case:?}: GS07 must be the X12 responsible agency code"
            );
            let convention: Vec<&(String, String)> = elements
                .iter()
                .filter(|(name, _)| name == "ST_03_ImplementationConventionReference")
                .collect();
            match st03 {
                Some(expected) => assert!(
                    convention.len() == 1 && convention[0].1 == expected,
                    "case {case:?}: ST03 must be {expected:?}, got {convention:?}"
                ),
                None => assert!(
                    convention.is_empty(),
                    "case {case:?}: ST03 must be absent, got {convention:?}"
                ),
            }
            assert!(
                elements.iter().any(|(name, _)| name == isa11),
                "case {case:?}: ISA11 must be <{isa11}> at this version, got {:?}",
                elements.iter().map(|(name, _)| name).collect::<Vec<_>>()
            );
            let sender = xml_raw_text(case, &template, "ISA_06_SenderId");
            assert!(
                !sender.contains(PLACEHOLDER) && sender.chars().count() == 15,
                "case {case:?}: ISA06 must be an interchange sender id at its fixed width of \
                 15, got {sender:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_template_carries_the_transaction_sets_body_segments() {
    let router = b2bi_router();

    // Each row: the case, the `X12TransactionSet` and `X12Version` values, and the X12
    // segment id that opens that transaction set's heading table — `None` for a
    // transaction set this emulator has no segment table for, whose template carries the
    // envelope and the ST header alone.
    let cases: Vec<(&str, &str, &str, Option<&str>)> = vec![
        ("850 purchase order", "X12_850", "VERSION_4010", Some("BEG")),
        ("810 invoice", "X12_810", "VERSION_4010", Some("BIG")),
        ("856 ship notice", "X12_856", "VERSION_5010", Some("BSN")),
        (
            "837 health care claim",
            "X12_837_X222",
            "VERSION_5010_HIPAA",
            Some("BHT"),
        ),
        (
            "997 functional acknowledgment",
            "X12_997",
            "VERSION_4010",
            Some("AK1"),
        ),
        (
            "100 insurance plan description",
            "X12_100",
            "VERSION_4010",
            None,
        ),
    ];

    for (case, transaction_set, version, segment) in cases {
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request("JSONATA", transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);
        let (transaction, _, _) = segments(case, &template);
        let keys: Vec<String> = transaction
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the transaction must be an object"))
            .keys()
            .cloned()
            .collect();

        match segment {
            Some(id) => {
                // The body segments sit in the transaction's `segments` list, each one an
                // object whose elements are keyed by segment and position — which is what
                // names the segment, so the object carries no further member.
                let body_segment = &transaction["segments"][0];
                let elements = body_segment.as_object().unwrap_or_else(|| {
                    panic!("case {case:?}: a segment is an object, got {body_segment}")
                });
                let first = format!("{id}_01");
                assert_eq!(
                    body_segment[&first].as_str(),
                    Some(PLACEHOLDER),
                    "case {case:?}: {first} must be a placeholder, got {body_segment:?}"
                );
                for (position, key) in elements.keys().enumerate() {
                    assert_eq!(
                        key,
                        &format!("{id}_{:02}", position + 1),
                        "case {case:?}: the body's first segment carries the elements of {id} \
                         keyed by position, got {body_segment}"
                    );
                }
            }
            None => assert!(
                keys.iter().all(|key| key.starts_with("ST_")),
                "case {case:?}: with no segment table the transaction carries its ST header \
                 alone, got {keys:?}"
            ),
        }
    }
}

#[tokio::test]
async fn template_elements_keep_their_positional_order() {
    let router = b2bi_router();

    // The ISA elements, in the positional order an X12 interchange control header has
    // them in; a template that sorted its members would interleave these.
    for (case, mapping_type, transaction_set, version, _, _, _, isa11) in template_cases() {
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request(mapping_type, transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);

        let positions: Vec<usize> = [
            "ISA_01_AuthorizationQualifier",
            "ISA_02_AuthorizationInformation",
            "ISA_03_SecurityQualifier",
            "ISA_04_SecurityInformation",
            "ISA_05_SenderQualifier",
            "ISA_06_SenderId",
            "ISA_07_ReceiverQualifier",
            "ISA_08_ReceiverId",
            "ISA_09_Date",
            "ISA_10_Time",
            isa11,
            "ISA_12_Version",
            "ISA_13_InterchangeControlNumber",
            "ISA_14_AcknowledgmentRequested",
            "ISA_15_TestIndicator",
        ]
        .iter()
        .map(|element| {
            template.find(element).unwrap_or_else(|| {
                panic!("case {case:?}: the template must carry {element}, got {template}")
            })
        })
        .collect();

        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: ISA elements must appear in positional order, got offsets {positions:?}"
        );
        // ISA16 declares the component element separator the interchange is written with — a
        // delimiter of the file rather than data in it — so a template asks for no
        // expression there.
        assert!(
            !template.contains("ISA_16"),
            "case {case:?}: a template carries no ISA16, got {template}"
        );
    }
}

#[tokio::test]
async fn the_same_request_always_answers_with_the_same_template() {
    let router = b2bi_router();

    // The operation mints nothing and persists nothing, so it is a pure function of the
    // request: a repeat cannot differ, and the templates of two DIFFERENT requests must.
    let mut seen: Vec<(&str, String)> = Vec::new();
    for (case, mapping_type, transaction_set, version, _, _, _, _) in template_cases() {
        let body = request(mapping_type, transaction_set, version);
        let (first_status, first_body) = call(&router, "CreateStarterMappingTemplate", body.clone()).await;
        let (second_status, second_body) = call(&router, "CreateStarterMappingTemplate", body).await;
        let first = mapping_template(case, first_status, &first_body);
        let second = mapping_template(case, second_status, &second_body);
        assert_eq!(
            first, second,
            "case {case:?}: a repeated request must answer with the same template"
        );
        if let Some((earlier, _)) = seen.iter().find(|(_, template)| *template == first) {
            panic!("case {case:?}: must not answer the template case {earlier:?} answered with");
        }
        seen.push((case, first));
    }
}

/// A sample 810 invoice at release 005010, written with `|` between elements — the sample's
/// own delimiters, transaction set and release, none of them any request's.
const SAMPLE_810: &str = concat!(
    "ISA|00|          |00|          |ZZ|INVSENDER      |ZZ|INVRECEIVER    ",
    "|240201|0900|^|00501|000000009|0|P|>\n",
    "GS|IN|INVSENDER|INVRECEIVER|20240201|0900|9|X|005010\n",
    "ST|810|0009\n",
    "BIG|20240201|INV-42|20240101|PO-77\n",
    "SE|3|0009\n",
    "GE|1|9\n",
    "IEA|1|000000009\n",
);

/// A sample 850 whose detail table REPEATS: two line items, a description inside the first
/// one, a reference whose value is a composite (two components, `>` between them, as this
/// interchange's own ISA16 declares) and a transaction-totals summary.
const SAMPLE_850_LINE_ITEMS: &str = concat!(
    "ISA*00*          *00*          *ZZ*ITEMSENDER     *ZZ*ITEMRECEIVER   ",
    "*240301*0800*U*00401*000000011*0*P*>~",
    "GS*PO*ITEMSENDER*ITEMRECEIVER*20240301*0800*11*X*004010~",
    "ST*850*0011~",
    "BEG*00*SA*PO-ITEMS**20240301~",
    "REF*DP*DEPT>01~",
    "PO1*1*10*EA*25.00**BP*WIDGET001*VN*WIDGET-A~",
    "PID*F****First widget~",
    "PO1*2*5*EA*30.00**BP*WIDGET002*VN*WIDGET-B~",
    "CTT*2~",
    "SE*8*0011~",
    "GE*1*11~",
    "IEA*1*000000011~",
);

/// A sample 850 whose transaction holds NO body segment at all: its ST is closed by SE with
/// nothing in between, so the sample describes no body for a template to be derived from.
const SAMPLE_850_NO_BODY: &str = concat!(
    "ISA*00*          *00*          *ZZ*BARESENDER     *ZZ*BARERECEIVER   ",
    "*240401*0700*U*00401*000000013*0*P*>~",
    "GS*PO*BARESENDER*BARERECEIVER*20240401*0700*13*X*004010~",
    "ST*850*0013~",
    "SE*2*0013~",
    "GE*1*13~",
    "IEA*1*000000013~",
);

/// The `mappingTemplate` the named request is answered with, taking the envelope's values
/// from the sample at `sample_key` when one is given.
async fn template_for(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    mapping_type: &str,
    transaction_set: &str,
    version: &str,
    sample_key: Option<&str>,
) -> String {
    let mut body = request(mapping_type, transaction_set, version);
    if let Some(key) = sample_key {
        body["outputSampleLocation"] = json!({ "bucketName": BUCKET, "key": key });
    }
    let (status, response) = call(router, "CreateStarterMappingTemplate", body).await;
    mapping_template(case, status, &response)
}

/// One row of the sample table.
struct SampleCase<'a> {
    /// What this row is.
    case: &'a str,
    /// The object key the sample is stored at, and its content.
    key: &'a str,
    sample: &'a str,
    /// The `mappingType`, `X12TransactionSet` and `X12Version` the request names.
    mapping_type: &'a str,
    transaction_set: &'a str,
    version: &'a str,
    /// Envelope values of the sample the template must carry verbatim.
    envelope: &'a [&'a str],
    /// Body element positions of the REQUESTED transaction set's table the sample FILLED,
    /// with the value it holds there: the template must carry the placeholder token with
    /// that value behind it.
    derived: &'a [(&'a str, &'a str)],
    /// Body element positions of the REQUESTED transaction set's table the template must
    /// offer the BARE token at whatever the sample holds: positions the sample leaves empty,
    /// positions past the ones it fills, and positions of segments it does not hold at all.
    offered: &'a [&'a str],
    /// Values the sample holds that reach no part of the template: a value past the ONE
    /// occurrence of the detail loop a template names, and a value of a segment the
    /// requested transaction set's table does not name.
    body_values: &'a [&'a str],
    /// Text no part of the template may carry: the reader's own members, and a segment the
    /// sample holds that the requested transaction set's table does not name.
    absent: &'a [&'a str],
}

/// The value a JSONATA template's transaction body carries at the element position `key`.
///
/// The body's segments are searched in document order, and the occurrences of a detail loop
/// with them, so a position inside the loop is found as readily as one beside it.
fn body_element(transaction: &Value, key: &str) -> Option<String> {
    fn found(node: &Value, key: &str) -> Option<String> {
        match node {
            Value::Array(items) => items.iter().find_map(|item| found(item, key)),
            Value::Object(members) => members.iter().find_map(|(member, child)| {
                if member == key {
                    child.as_str().map(str::to_string)
                } else {
                    found(child, key)
                }
            }),
            _ => None,
        }
    }
    found(&transaction["segments"], key)
}

/// Every element value a JSONATA template's transaction body carries, keyed by the element
/// position it sits at, in document order — the occurrences of a repeating segment included.
fn body_elements(body: &Value) -> Vec<(String, String)> {
    fn walk(node: &Value, found: &mut Vec<(String, String)>) {
        match node {
            Value::Array(items) => items.iter().for_each(|item| walk(item, found)),
            Value::Object(members) => {
                for (member, child) in members {
                    match child.as_str() {
                        Some(text) => found.push((member.clone(), text.to_string())),
                        None => walk(child, found),
                    }
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(body, &mut found);
    found
}

/// The element positions of an XSLT template's transaction body: a body element is keyed by
/// its segment id and two-digit position alone (`BEG_01`), while an envelope element's key
/// also carries the element's name (`ISA_01_AuthorizationQualifier`).
fn is_body_position(name: &str) -> bool {
    let mut parts = name.split('_');
    let segment = parts.next().unwrap_or_default();
    let position = parts.next().unwrap_or_default();
    parts.next().is_none()
        && !segment.is_empty()
        && position.len() == 2
        && position.chars().all(|digit| digit.is_ascii_digit())
}

/// Whether `key` is a body element's key: a segment id, the element's two-digit position and
/// — for a component of a composite element — that component's own two-digit position
/// (`BEG_01`, `REF_02_01`).
pub(crate) fn is_element_key(key: &str) -> bool {
    let two_digits =
        |part: &str| part.len() == 2 && part.chars().all(|digit| digit.is_ascii_digit());
    let mut parts = key.split('_');
    let segment = parts.next().unwrap_or_default();
    !segment.is_empty()
        && segment.chars().all(|character| character.is_ascii_alphanumeric())
        && parts.next().is_some_and(two_digits)
        && parts.all(two_digits)
}

/// The element positions the body's object for the segment `id` carries, in document order,
/// or `None` when the body names no such segment.
///
/// The body's segments are searched in document order and the occurrences of a detail loop
/// with them, so a segment the body GROUPS into its detail table is found as readily as one
/// beside it.
fn segment_positions(body: &Value, id: &str) -> Option<Vec<String>> {
    fn walk(node: &Value, id: &str) -> Option<Vec<String>> {
        match node {
            Value::Array(items) => items.iter().find_map(|item| walk(item, id)),
            Value::Object(members) => {
                let positions: Vec<String> = members
                    .keys()
                    .filter(|key| is_element_key(key) && key.split('_').next() == Some(id))
                    .cloned()
                    .collect();
                if !positions.is_empty() {
                    return Some(positions);
                }
                members
                    .iter()
                    .filter(|(member, _)| !is_element_key(member))
                    .find_map(|(_, child)| walk(child, id))
            }
            _ => None,
        }
    }
    walk(body, id)
}

/// Each segment id a derived body names, in document order, one entry per SEGMENT the body
/// holds — the occurrences of a grouped segment and the segments inside them included.
///
/// A body element's key is its segment id and position (`BEG_01`), so the object that holds
/// those elements is the segment and the id is the key's prefix.
pub(crate) fn body_segment_ids(body: &Value) -> Vec<String> {
    fn walk(node: &Value, ids: &mut Vec<String>) {
        match node {
            Value::Array(items) => items.iter().for_each(|item| walk(item, ids)),
            Value::Object(members) => {
                if let Some(id) = members
                    .keys()
                    .find(|key| is_element_key(key))
                    .and_then(|key| key.split('_').next())
                {
                    ids.push(id.to_string());
                }
                for (member, child) in members {
                    if !is_element_key(member) {
                        walk(child, ids);
                    }
                }
            }
            _ => {}
        }
    }
    let mut ids: Vec<String> = Vec::new();
    walk(body, &mut ids);
    ids
}

/// RULE: a request that names an `outputSampleLocation` is answered with a template DERIVED
/// FROM THAT SAMPLE at both levels of the document — an X12 ENVELOPE element carries the
/// value the sample holds at that element position verbatim, while an element position of the
/// REQUESTED transaction set's table that the sample filled carries the placeholder token
/// with that value behind it (`PLACEHOLDER: <the sampled value>`) and every position the
/// sample did not fill keeps the bare token — so a caller recovers which value of its own
/// specimen belongs at each field it must still map, while the template's keying and grouping
/// stay the ones the request determines and every element position the transaction set defines
/// is offered, not only the ones one sample happened to fill. None of the reader's own members
/// (a `segment_id`, an envelope trailer) reaches the template either.
///
/// The rows differ along what the rule generalises over: the requested mapping type and
/// transaction set, the sample's own transaction set and release, the delimiters it is
/// written with, which element positions it fills, whether its detail table repeats, whether
/// the value it holds at a position is one element or a composite, and whether its
/// transaction holds a body at all.
#[tokio::test]
async fn a_sample_derives_the_envelope_verbatim_and_the_body_behind_the_token() {
    let router = b2bi_router();

    let cases: Vec<SampleCase<'_>> = vec![
        SampleCase {
            case: "an 850 sample, JSONATA",
            key: "samples/sample-850.edi",
            sample: X12_850_SAMPLE,
            mapping_type: "JSONATA",
            transaction_set: "X12_850",
            version: "VERSION_4010",
            envelope: &["SENDER", "000000001", "0001", "004010"],
            // Each position the sample's own BEG and N1 segments fill, carried behind the
            // token: the purchase order number, the codes beside it and the date.
            derived: &[
                ("BEG_01", "00"),
                ("BEG_02", "SA"),
                ("BEG_03", "PO12345"),
                ("BEG_05", "20240101"),
                ("N1_01", "ST"),
                ("N1_02", "Acme Receiving"),
            ],
            // The purchase order's own table: the element the sample leaves empty (BEG04),
            // the ones past what it fills (BEG12, N1_06) and the segments it does not hold
            // at all (currency, line item, totals) are all offered, bare.
            offered: &[
                "BEG_04", "BEG_12", "CUR_01", "CUR_09", "N1_06", "PO1_25", "CTT_07",
            ],
            // A template names ONE N1, so the SECOND one the sample holds reaches nothing.
            body_values: &["Acme Billing"],
            absent: &[],
        },
        SampleCase {
            case: "an 850 sample, XSLT",
            key: "samples/sample-850.edi",
            sample: X12_850_SAMPLE,
            mapping_type: "XSLT",
            transaction_set: "X12_850",
            version: "VERSION_4010",
            envelope: &["SENDER", "000000001", "0001", "004010"],
            derived: &[("BEG_03", "PO12345"), ("N1_02", "Acme Receiving")],
            offered: &["BEG_04", "BEG_12", "CUR_01", "PO1_25"],
            body_values: &["Acme Billing"],
            absent: &[],
        },
        SampleCase {
            case: "an 850 sample whose detail table repeats, JSONATA",
            key: "samples/sample-850-items.edi",
            sample: SAMPLE_850_LINE_ITEMS,
            mapping_type: "JSONATA",
            transaction_set: "X12_850",
            version: "VERSION_4010",
            envelope: &["ITEMSENDER", "000000011", "0011"],
            // A position INSIDE the detail loop is derived like one beside it: the first
            // line item's own elements, the description segment inside that occurrence, and
            // the transaction-totals summary that closes the table.
            derived: &[
                ("BEG_03", "PO-ITEMS"),
                ("REF_01", "DP"),
                ("PO1_01", "1"),
                ("PO1_07", "WIDGET001"),
                ("PO1_09", "WIDGET-A"),
                ("PID_01", "F"),
                ("PID_05", "First widget"),
                ("CTT_01", "2"),
            ],
            // The table's own positions are offered bare wherever the sample holds no single
            // value: a position it leaves empty (PO1_05), one past what it fills, a segment
            // it does not hold, and the COMPOSITE the reader reports as its components
            // (REF02), where the sample holds no one value at the position.
            offered: &[
                "BEG_04", "BEG_12", "CUR_01", "REF_02", "REF_04", "PO1_05", "PO1_10",
                "PO1_25", "PID_09", "CTT_07",
            ],
            // A template names ONE occurrence of the loop, so the second line item's values
            // reach no part of it.
            body_values: &["WIDGET002", "WIDGET-B"],
            absent: &[],
        },
        SampleCase {
            case: "an 850 sample whose detail table repeats, XSLT",
            key: "samples/sample-850-items.edi",
            sample: SAMPLE_850_LINE_ITEMS,
            mapping_type: "XSLT",
            transaction_set: "X12_850",
            version: "VERSION_4010",
            envelope: &["ITEMSENDER", "000000011", "0011"],
            derived: &[("BEG_03", "PO-ITEMS"), ("PO1_09", "WIDGET-A")],
            offered: &["BEG_12", "CUR_01", "PO1_10", "PO1_25"],
            body_values: &["WIDGET-B"],
            absent: &[],
        },
        SampleCase {
            case: "an 810 sample at release 5010 with pipe delimiters, requested as an 810",
            key: "samples/sample-810.edi",
            sample: SAMPLE_810,
            mapping_type: "JSONATA",
            transaction_set: "X12_810",
            version: "VERSION_5010",
            envelope: &["INVSENDER", "000000009", "0009", "005010"],
            // The sample's delimiters are its own, so a value read behind the token proves
            // the body was derived from the file the reader read, not from its text.
            derived: &[
                ("BIG_01", "20240201"),
                ("BIG_02", "INV-42"),
                ("BIG_04", "PO-77"),
            ],
            offered: &["BIG_08", "CUR_01", "IT1_25", "TDS_04", "CTT_07"],
            body_values: &[],
            absent: &[],
        },
        SampleCase {
            // The body is the REQUESTED transaction set's, so an invoice sample against a
            // request for a purchase order is answered with the purchase order's table —
            // which names no segment the invoice filled, so nothing is derived into it.
            case: "an 810 sample against a request for an 850, JSONATA",
            key: "samples/sample-810.edi",
            sample: SAMPLE_810,
            mapping_type: "JSONATA",
            transaction_set: "X12_850",
            version: "VERSION_4010",
            envelope: &["INVSENDER", "000000009", "0009", "005010"],
            derived: &[],
            offered: &["BEG_01", "BEG_03", "BEG_12", "CUR_01", "PO1_25", "CTT_07"],
            body_values: &["INV-42", "PO-77"],
            // The invoice's beginning segment belongs to no table the request named.
            absent: &["BIG_"],
        },
        SampleCase {
            case: "an 850 sample whose transaction holds no segment, JSONATA",
            key: "samples/sample-850-bodyless.edi",
            sample: SAMPLE_850_NO_BODY,
            mapping_type: "JSONATA",
            transaction_set: "X12_850",
            version: "VERSION_4010",
            envelope: &["BARESENDER", "000000013", "0013"],
            derived: &[],
            offered: &["BEG_01", "BEG_12", "CUR_01", "PO1_25", "CTT_07"],
            body_values: &[],
            absent: &[],
        },
    ];

    for row in cases {
        let case = row.case;
        given_object(&router, row.key, row.sample).await;
        let sampled = template_for(
            &router,
            case,
            row.mapping_type,
            row.transaction_set,
            row.version,
            Some(row.key),
        )
        .await;
        // The very same request with no sample at all: the two must carry the same body.
        let plain = template_for(
            &router,
            case,
            row.mapping_type,
            row.transaction_set,
            row.version,
            None,
        )
        .await;

        // The envelope values come from the SAMPLE, not from the request: a sample at
        // another release, written with other delimiters, proves the envelope was filled
        // from the file.
        for expected in row.envelope {
            assert!(
                sampled.contains(expected),
                "case {case:?}: the template's envelope must carry the sample's \
                 {expected:?}, got {sampled}"
            );
        }
        // None of the X12 reader's OWN members, and no segment of the sample the requested
        // transaction set's table does not name, travels with them.
        for absent in ["segment_id", "SE_01", "GE_01", "IEA_01"]
            .iter()
            .chain(row.absent)
        {
            assert!(
                !sampled.contains(absent),
                "case {case:?}: a template carries no {absent:?}, got {sampled}"
            );
        }
        // A value the sample holds that no position of the template is derived from reaches
        // no part of it.
        for value in row.body_values {
            assert!(
                !sampled.contains(value),
                "case {case:?}: the sample's {value:?} belongs to no position this template \
                 is derived from, so no part of it carries that value, got {sampled}"
            );
        }
        let derived_token = format!("{PLACEHOLDER}: ");

        if row.mapping_type == "JSONATA" {
            let (transaction, _, _) = segments(case, &sampled);
            let (plain_transaction, _, _) = segments(case, &plain);
            let body = body_elements(&transaction["segments"]);
            let plain_body = body_elements(&plain_transaction["segments"]);
            assert!(
                !body.is_empty(),
                "case {case:?}: the transaction must carry a body, got {transaction}"
            );
            // The template's keying and grouping are what the REQUEST determines: a sample
            // derives the body's VALUES, so the element positions it offers are exactly the
            // ones the same request without a sample offers, in the same order.
            let positions = |body: &[(String, String)]| -> Vec<String> {
                body.iter().map(|(position, _)| position.clone()).collect()
            };
            assert_eq!(
                positions(&body),
                positions(&plain_body),
                "case {case:?}: a sample derives the body's values, so its element positions \
                 stay the requested table's, got {transaction} against {plain_transaction}"
            );
            // Every body element is still the token a caller greps for: bare, or with the
            // sampled value behind it.
            for (position, value) in &body {
                assert!(
                    value == PLACEHOLDER || value.starts_with(&derived_token),
                    "case {case:?}: body element {position} must carry the placeholder \
                     token, got {value:?}"
                );
            }
            // A sample that derives nothing into the requested table's body is answered with
            // exactly the body the same request without a sample is answered with.
            if row.derived.is_empty() {
                assert_eq!(
                    transaction["segments"], plain_transaction["segments"],
                    "case {case:?}: the sample fills no position of the requested table, so \
                     the body stays that table's, got {transaction} against \
                     {plain_transaction}"
                );
            }
            for (position, value) in row.derived {
                let expected = format!("{derived_token}{value}");
                let actual = body_element(&transaction, position);
                assert_eq!(
                    actual.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: the sample fills {position}, so the template must carry \
                     {expected:?} there, got {actual:?} in {transaction}"
                );
            }
            for position in row.offered {
                let actual = body_element(&transaction, position);
                assert_eq!(
                    actual.as_deref(),
                    Some(PLACEHOLDER),
                    "case {case:?}: the requested transaction set's table asks for \
                     {position} and the sample fills it with nothing, got {actual:?} in \
                     {transaction}"
                );
            }
        } else {
            let body_of = |template: &str| -> Vec<(String, String)> {
                xml_elements(case, template)
                    .into_iter()
                    .filter(|(element, _)| is_body_position(element))
                    .collect()
            };
            let elements = body_of(&sampled);
            let plain_elements = body_of(&plain);
            assert!(
                !elements.is_empty(),
                "case {case:?}: the stylesheet must carry a body, got {sampled}"
            );
            let positions = |body: &[(String, String)]| -> Vec<String> {
                body.iter().map(|(position, _)| position.clone()).collect()
            };
            assert_eq!(
                positions(&elements),
                positions(&plain_elements),
                "case {case:?}: a sample derives the body's values, so its element positions \
                 stay the requested table's, got {elements:?}"
            );
            for (position, value) in &elements {
                assert!(
                    value == PLACEHOLDER || value.starts_with(&derived_token),
                    "case {case:?}: body element <{position}> must carry the placeholder \
                     token, got {value:?}"
                );
            }
            if row.derived.is_empty() {
                assert_eq!(
                    elements, plain_elements,
                    "case {case:?}: the sample fills no position of the requested table, so \
                     the body stays that table's, got {elements:?}"
                );
            }
            for (position, value) in row.derived {
                let expected = format!("{derived_token}{value}");
                let actual = elements
                    .iter()
                    .find(|(element, _)| element.as_str() == *position)
                    .map(|(_, text)| text.clone());
                assert_eq!(
                    actual.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: the sample fills <{position}>, so the stylesheet must \
                     carry {expected:?} there, got {actual:?} in {elements:?}"
                );
            }
            for position in row.offered {
                let actual = elements
                    .iter()
                    .find(|(element, _)| element.as_str() == *position)
                    .map(|(_, text)| text.clone());
                assert_eq!(
                    actual.as_deref(),
                    Some(PLACEHOLDER),
                    "case {case:?}: the requested transaction set's table asks for \
                     <{position}> and the sample fills it with nothing, got {actual:?}"
                );
            }
        }
    }
}

/// One row of the mapped-document table: the case, the sample's key and content, the
/// envelope values the mapped document must carry from the sample, and the body element
/// positions it must carry the placeholder at, each with the sampled value the token carries
/// behind it (empty where the sample fills that position with nothing).
type MappedCase<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Vec<(&'a str, &'a str)>,
    Vec<(&'a str, &'a str)>,
);

/// RULE: a starter template is a document the mapping operations evaluate, so a caller handing
/// the generated template straight to `TestMapping` gets back a `mappedFileContent` whose
/// envelope is the sample's and whose body element positions carry the placeholder token the
/// template was derived with — the sampled value behind it where the sample filled the
/// position, bare where it did not — the fields the caller has still to replace with its own
/// expressions.
///
/// The rows differ along the sample's values and whether its detail table repeats, so a
/// position inside the table's repeating segment is asserted beside one outside it.
#[tokio::test]
async fn the_generated_template_maps_to_the_sampled_document() {
    let router = b2bi_router();

    // Each row: the case, the sample's key and content, the (envelope member, the sample's
    // value) pairs the MAPPED document must carry, and the (body position, sampled value)
    // pairs of the requested transaction set's table it must carry the token at — positions
    // the sample fills and positions it does not, since the body offers the table's either
    // way.
    let cases: Vec<MappedCase<'_>> = vec![
        (
            "an 850 sample",
            "mapped/sample-850.edi",
            X12_850_SAMPLE,
            vec![
                ("ISA_06_SenderId", "SENDER"),
                ("ST_02_TransactionSetControlNumber", "0001"),
            ],
            vec![
                ("BEG_03", "PO12345"),
                ("N1_02", "Acme Receiving"),
                ("CUR_01", ""),
                ("PO1_25", ""),
            ],
        ),
        (
            "an 850 sample whose detail table repeats",
            "mapped/sample-850-items.edi",
            SAMPLE_850_LINE_ITEMS,
            vec![
                ("ISA_06_SenderId", "ITEMSENDER"),
                ("ISA_13_InterchangeControlNumber", "000000011"),
            ],
            vec![
                ("BEG_03", "PO-ITEMS"),
                ("BEG_12", ""),
                ("PO1_09", "WIDGET-A"),
                ("CTT_01", "2"),
            ],
        ),
    ];

    for (case, key, sample, envelope, body) in cases {
        given_object(&router, key, sample).await;
        let mut template_request = request("JSONATA", "X12_850", "VERSION_4010");
        template_request["outputSampleLocation"] = json!({ "bucketName": BUCKET, "key": key });
        let (status, response) =
            call(&router, "CreateStarterMappingTemplate", template_request).await;
        let template = mapping_template(case, status, &response);

        // The generated template, applied to an empty input document the way a caller tries
        // one out.
        let (status, mapped) = call(
            &router,
            "TestMapping",
            json!({
                "fileFormat": "JSON",
                "inputFileContent": "{}",
                "mappingTemplate": template,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the generated template must map, got {status} {mapped}"
        );
        // `mappedFileContent` carries the mapped file's TEXT as a JSON string, so the
        // document takes two parses — the way a client reads it.
        let member = mapped["mappedFileContent"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected a mappedFileContent, got {mapped}")
        });
        let text: String = serde_json::from_str(member).unwrap_or_else(|failure| {
            panic!("case {case:?}: mappedFileContent must hold the mapped text: {failure}")
        });
        let document: Value = serde_json::from_str(&text).unwrap_or_else(|failure| {
            panic!("case {case:?}: the mapped file must be a JSON document: {failure}: {text}")
        });
        let interchange = &document["interchanges"][0];
        let group = &interchange["functional_groups"][0];
        let transaction = &group["transactions"][0];
        for (member, sampled) in envelope {
            let actual = interchange[member]
                .as_str()
                .or_else(|| group[member].as_str())
                .or_else(|| transaction[member].as_str());
            // An ISA element is fixed-width in the interchange it was read from, so the
            // value is compared without the padding X12 writes it with.
            assert_eq!(
                actual.map(str::trim),
                Some(sampled),
                "case {case:?}: the mapped document's {member} must carry the sample's \
                 {sampled:?}, got {actual:?} in {text}"
            );
        }
        for (position, sampled) in body {
            // The value the generated template carries: the token alone where the sample
            // fills the position with nothing, the token and that value where it fills it.
            let expected = if sampled.is_empty() {
                PLACEHOLDER.to_string()
            } else {
                format!("{PLACEHOLDER}: {sampled}")
            };
            let actual = body_element(transaction, position);
            assert_eq!(
                actual.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: the mapped document must carry {expected:?} at {position}, \
                 got {actual:?} in {text}"
            );
        }
    }
}
type BodyTableCase<'a> = (&'a str, &'a str, &'a str, Vec<(&'a str, usize)>);

/// RULE: every element of a segment INSIDE the transaction is the bare placeholder, one per
/// element position of that segment's X12 table — the beginning segment of a purchase order
/// carries BEG_01 through BEG_12 — so a caller's mapping can address every field the standard
/// defines for the segment, not only the ones a sample happened to fill.
///
/// The rows are the segments of the requested transaction set's table, with the count the
/// X12 segment directory gives each one — a segment the body groups into its detail loop
/// (the line-item segment and what sits inside its occurrence) among them, since a segment
/// carries its table's element positions wherever the body places it.
#[tokio::test]
async fn a_body_segment_carries_every_element_position_of_its_table() {
    let router = b2bi_router();

    // Each row: the case, the `X12TransactionSet`, and the (segment id, element count)
    // pairs the segments of its body carry. Counts: the ASC X12 segment directory.
    let cases: Vec<BodyTableCase<'_>> = vec![
        (
            "850 purchase order",
            "X12_850",
            "VERSION_4010",
            vec![
                ("BEG", 12),
                ("CUR", 21),
                ("REF", 4),
                // The line-item segment and the description inside its occurrence.
                ("PO1", 25),
                ("PID", 9),
                // …and the summary segment beside the loop.
                ("CTT", 7),
            ],
        ),
        (
            "997 functional acknowledgment",
            "X12_997",
            "VERSION_4010",
            vec![("AK1", 3), ("AK2", 3), ("AK9", 9)],
        ),
    ];

    for (case, transaction_set, version, expected) in cases {
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request("JSONATA", transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);
        let (transaction, _, _) = segments(case, &template);
        for (segment, count) in expected.iter() {
            let positions = segment_positions(&transaction["segments"], segment)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the body must carry the {segment} segment, got {transaction}")
                });
            let wanted: Vec<String> = (1..=*count)
                .map(|position| format!("{segment}_{position:02}"))
                .collect();
            assert_eq!(
                positions, wanted,
                "case {case:?}: segment {segment} must carry every element position of its \
                 table, got {positions:?}"
            );
            for position in &positions {
                let value = body_element(&transaction, position);
                assert_eq!(
                    value.as_deref(),
                    Some(PLACEHOLDER),
                    "case {case:?}: {position} must be the bare placeholder, got {value:?}"
                );
            }
        }
    }
}

/// What one envelope element of a generated template must carry.
///
/// Source: the element tables of the ASC X12 interchange control header (ISA) and functional
/// group header (GS) — the codes those tables fix, the fixed width of each element, and the
/// `YYMMDD`/`CCYYMMDD` date and `HHMM` time forms the headers are stamped with.
#[derive(Debug)]
enum EnvelopeValue {
    /// Exactly this text: a code the standard or the request fixes.
    Exact(String),
    /// Exactly this many digits: a date, a time or a control number at the width the element
    /// that carries it is given.
    Digits(usize),
    /// An id at the element's fixed width: that many characters, with a value under the
    /// trailing padding.
    Padded(usize),
    /// That many spaces: an information element whose qualifier says none is present.
    Blank(usize),
    /// A code of the interchange's own, which the standard constrains only to be present.
    NonBlank,
}

impl EnvelopeValue {
    /// Asserts a generated envelope element's value is of this form.
    fn assert_carried(&self, case: &str, member: &str, actual: &str) {
        let width = actual.chars().count();
        match self {
            EnvelopeValue::Exact(expected) => assert_eq!(
                actual, expected,
                "case {case:?}: {member} must carry {expected:?}, got {actual:?}"
            ),
            EnvelopeValue::Digits(digits) => assert!(
                width == *digits && actual.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: {member} must be {digits} digits, got {actual:?}"
            ),
            EnvelopeValue::Padded(chars) => assert!(
                width == *chars && !actual.trim().is_empty(),
                "case {case:?}: {member} must be a value padded to {chars} characters, \
                 got {actual:?}"
            ),
            EnvelopeValue::Blank(chars) => assert!(
                width == *chars && actual.trim().is_empty(),
                "case {case:?}: {member} must be {chars} spaces, got {actual:?}"
            ),
            EnvelopeValue::NonBlank => assert!(
                !actual.trim().is_empty(),
                "case {case:?}: {member} must carry a value, got {actual:?}"
            ),
        }
        if !matches!(self, EnvelopeValue::Exact(_)) {
            assert!(
                !actual.contains(PLACEHOLDER),
                "case {case:?}: {member} is an envelope element, so it carries a value and \
                 not the placeholder, got {actual:?}"
            );
        }
    }
}

/// One row of the envelope table: the case, the `mappingType`, the `X12TransactionSet` and
/// `X12Version` values, the functional identifier code (GS01) of the group that transaction
/// set is sent in, the interchange control version number (ISA12) of that release, and the
/// ISA11 member name with the value it must carry.
type EnvelopeCase<'a> = (
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
);

/// RULE: a generated template's X12 envelope is a COMPLETE interchange — every element of
/// the interchange, functional group and transaction set headers carries a value of that
/// element's own X12 form and fixed width (the codes the standard fixes, the codes the
/// request determines, the trading-party ids padded to fifteen characters, the interchange's
/// date as `YYMMDD` in ISA09 and `CCYYMMDD` in GS04 with its `HHMM` time beside each, and
/// the control numbers at nine digits for the interchange and six for the group and the
/// transaction set) — so the placeholder a caller replaces appears at element positions
/// inside the transaction alone and the envelope needs no repair to be written as EDI.
///
/// The rows differ along what the rule generalises over: the mapping type (both renderings
/// describe the same envelope), the transaction set (and so its functional group), including
/// one this emulator has no group for, and the release (and so the interchange control
/// version number and whether ISA11 is data at all).
#[tokio::test]
async fn the_envelope_is_a_complete_interchange_at_every_elements_x12_width() {
    let router = b2bi_router();

    // Each row: the case, the `mappingType`, the `X12TransactionSet` and `X12Version`
    // values, the functional identifier code (GS01) of the group that transaction set is
    // sent in, the interchange control version number (ISA12) of that release, and the ISA11
    // member name with the value it must carry. GS01 codes: the ASC X12 code list of the
    // functional identifier code element; the 810 invoice's `IN` is not a code the issue
    // cited.
    let cases: Vec<EnvelopeCase<'static>> = vec![
        (
            "850 purchase order at release 4010",
            "JSONATA",
            "X12_850",
            "VERSION_4010",
            "PO",
            "00401",
            ISA11_PRE_4020,
            "U",
        ),
        (
            "810 invoice at release 5010",
            "JSONATA",
            "X12_810",
            "VERSION_5010",
            "IN",
            "00501",
            ISA11_FROM_4020,
            PLACEHOLDER,
        ),
        (
            "997 functional acknowledgment at release 4030",
            "JSONATA",
            "X12_997",
            "VERSION_4030",
            "FA",
            "00403",
            ISA11_FROM_4020,
            PLACEHOLDER,
        ),
        (
            "100 insurance plan description, a transaction set with no group here",
            "JSONATA",
            "X12_100",
            "VERSION_4010",
            PLACEHOLDER,
            "00401",
            ISA11_PRE_4020,
            "U",
        ),
        (
            "856 ship notice at release 4060, as a stylesheet",
            "XSLT",
            "X12_856",
            "VERSION_4060",
            "SH",
            "00406",
            ISA11_FROM_4020,
            PLACEHOLDER,
        ),
    ];

    for (case, mapping_type, transaction_set, version, gs01, isa12, isa11, isa11_value) in cases {
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request(mapping_type, transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);

        // The envelope element a member names, read from whichever rendering the row asks
        // for — and read WITHOUT trimming, because the padding of a fixed-width X12 element
        // belongs to its value.
        let carried = |member: &str| -> String {
            if mapping_type != "JSONATA" {
                return xml_raw_text(case, &template, member);
            }
            let (transaction, group, interchange) = segments(case, &template);
            for object in [&interchange, &group, &transaction] {
                if let Some(text) = object.get(member).and_then(Value::as_str) {
                    return text.to_string();
                }
            }
            panic!("case {case:?}: the template carries no {member}: {template}")
        };

        let expected: Vec<(&str, EnvelopeValue)> = vec![
            (
                "ISA_01_AuthorizationQualifier",
                EnvelopeValue::Exact("00".to_string()),
            ),
            ("ISA_02_AuthorizationInformation", EnvelopeValue::Blank(10)),
            (
                "ISA_03_SecurityQualifier",
                EnvelopeValue::Exact("00".to_string()),
            ),
            ("ISA_04_SecurityInformation", EnvelopeValue::Blank(10)),
            (
                "ISA_05_SenderQualifier",
                EnvelopeValue::Exact("ZZ".to_string()),
            ),
            ("ISA_06_SenderId", EnvelopeValue::Padded(15)),
            (
                "ISA_07_ReceiverQualifier",
                EnvelopeValue::Exact("ZZ".to_string()),
            ),
            ("ISA_08_ReceiverId", EnvelopeValue::Padded(15)),
            ("ISA_09_Date", EnvelopeValue::Digits(6)),
            ("ISA_10_Time", EnvelopeValue::Digits(4)),
            (isa11, EnvelopeValue::Exact(isa11_value.to_string())),
            (
                "ISA_12_Version",
                EnvelopeValue::Exact(isa12.to_string()),
            ),
            ("ISA_13_InterchangeControlNumber", EnvelopeValue::Digits(9)),
            (
                "ISA_14_AcknowledgmentRequested",
                EnvelopeValue::Exact("0".to_string()),
            ),
            (
                "ISA_15_TestIndicator",
                EnvelopeValue::Exact("P".to_string()),
            ),
            (
                "GS_01_FunctionalIdentifierCode",
                EnvelopeValue::Exact(gs01.to_string()),
            ),
            ("GS_02_ApplicationSenderCode", EnvelopeValue::NonBlank),
            ("GS_03_ApplicationReceiverCode", EnvelopeValue::NonBlank),
            ("GS_04_Date", EnvelopeValue::Digits(8)),
            ("GS_05_Time", EnvelopeValue::Digits(4)),
            ("GS_06_GroupControlNumber", EnvelopeValue::Digits(6)),
            (
                "GS_07_ResponsibleAgencyCode",
                EnvelopeValue::Exact("X".to_string()),
            ),
            (
                "ST_02_TransactionSetControlNumber",
                EnvelopeValue::Digits(6),
            ),
        ];
        for (member, form) in &expected {
            form.assert_carried(case, member, &carried(member));
        }

        // ISA09 and GS04 stamp the SAME interchange, so they are one date written with and
        // without its century, and ISA10 and GS05 are its one time.
        let (isa09, gs04) = (carried("ISA_09_Date"), carried("GS_04_Date"));
        assert_eq!(
            isa09,
            gs04.get(2..).unwrap_or_default(),
            "case {case:?}: ISA09 must be GS04's date without its century, got {isa09:?} \
             against {gs04:?}"
        );
        let (isa10, gs05) = (carried("ISA_10_Time"), carried("GS_05_Time"));
        assert_eq!(
            isa10, gs05,
            "case {case:?}: ISA10 and GS05 must be the one interchange's time, got {isa10:?} \
             against {gs05:?}"
        );
    }
}

#[tokio::test]
async fn every_modelled_mapping_type_generates_a_template() {
    let router = b2bi_router();

    // The model's own member list, so a mapping type the model gains cannot silently stay
    // unimplemented (it would be refused as not one of the formats the handler accepts).
    for mapping_type in MAPPING_TYPE_VALUES {
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request(mapping_type, "X12_850", "VERSION_4010"),
        )
        .await;
        let template = mapping_template(mapping_type, status, &body);
        assert!(
            template.contains("850"),
            "case {mapping_type:?}: the template must carry the requested transaction set code, got {template}"
        );
    }
}

#[tokio::test]
async fn a_request_the_model_does_not_declare_is_refused() {
    let router = b2bi_router();

    // Each row: the case, the request, and the member the refusal must name (`None` where
    // the refusal may come from the boundary validator, whose wording is its own).
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "no transactionSet",
            json!({
                "mappingType": "JSONATA",
                "templateDetails": { "x12": { "version": "VERSION_4010" } }
            }),
            Some("transactionSet"),
        ),
        (
            "no version",
            json!({
                "mappingType": "XSLT",
                "templateDetails": { "x12": { "transactionSet": "X12_850" } }
            }),
            Some("version"),
        ),
        (
            "neither",
            json!({ "mappingType": "JSONATA", "templateDetails": { "x12": {} } }),
            Some("transactionSet"),
        ),
        (
            // Shaped like a modelled X12TransactionSet but not one of its values.
            "transaction set the model does not declare",
            json!({
                "mappingType": "JSONATA",
                "templateDetails": { "x12": { "transactionSet": "X12_999_ZZZZ", "version": "VERSION_4010" } }
            }),
            None,
        ),
        (
            // Shaped like a modelled X12Version but not one of its values.
            "version the model does not declare",
            json!({
                "mappingType": "JSONATA",
                "templateDetails": { "x12": { "transactionSet": "X12_850", "version": "VERSION_9999" } }
            }),
            None,
        ),
        (
            "mapping type the model does not declare",
            json!({
                "mappingType": "jsonata",
                "templateDetails": { "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" } }
            }),
            None,
        ),
    ];

    for (case, body, member) in cases {
        let (status, response) = call(&router, "CreateStarterMappingTemplate", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {response:?}"
        );
        if let Some(member) = member {
            let message = response["message"].as_str().unwrap_or_default();
            assert!(
                message.contains(member),
                "case {case:?}: the refusal must name {member:?}, got {message:?}"
            );
        }
    }
}

/// RULE: `outputSampleLocation` is resolved through Amazon S3, and only a sample that
/// genuinely does not resolve is the modelled `ResourceNotFoundException`: a missing
/// bucket and a missing key both are. A location that names no object at all — no bucket,
/// or no key — is instead the caller's own `ValidationException` (400), because it
/// addresses nothing to look for.
#[tokio::test]
async fn a_sample_edi_file_that_cannot_be_read_is_refused_as_not_found() {
    let router = b2bi_router();

    // One bucket really exists, so the rows separate "this bucket holds no such object"
    // from "there is no such bucket". The create names its `LocationConstraint`, which a
    // create sent to a regional endpoint must.
    let (status, _) = s3(
        &router,
        "PUT",
        "/edi-samples",
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{SIGNING_REGION}</LocationConstraint>\
             </CreateBucketConfiguration>"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(status, 200, "the sample bucket must be created, got {status}");

    // (case, the outputSampleLocation, the expected status and error code)
    let cases: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a key that bucket does not hold",
            json!({ "bucketName": "edi-samples", "key": "outbound/850.edi" }),
            NOT_FOUND_STATUS,
            "ResourceNotFoundException",
        ),
        (
            "a bucket that does not exist",
            json!({ "bucketName": "no-such-samples", "key": "outbound/850.edi" }),
            NOT_FOUND_STATUS,
            "ResourceNotFoundException",
        ),
        (
            "bucket only",
            json!({ "bucketName": "edi-samples" }),
            400,
            "ValidationException",
        ),
        ("empty location", json!({}), 400, "ValidationException"),
    ];

    for (case, location, expected_status, expected_code) in cases {
        let mut body = request("JSONATA", "X12_850", "VERSION_4010");
        body["outputSampleLocation"] = location;
        let (status, response) = call(&router, "CreateStarterMappingTemplate", body).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with body {response:?}"
        );
        assert_eq!(
            error_code(&response),
            expected_code,
            "case {case:?}: expected a {expected_code}, got {response:?}"
        );
    }
}

/// RULE: a transaction set whose X12 detail table REPEATS a segment has that segment offered
/// in the generated template as one loop entry of the transaction's `segments`, keyed by the
/// segment id, the position the canonical document gives the detail table and `_loop`, with
/// that segment's own element positions inside it — so a caller's mapping has a line item,
/// shipment or acknowledged transaction set to write an expression for at all.
///
/// Source of which segment each transaction set's detail table repeats, and of the loop's
/// member name: the detail table of each transaction set in the ASC X12 standard, as this
/// service's X12 reader records it (`ops::test_parsing`'s detail-loop table), which is the
/// grouping the template has to share with the document it describes. The rows cover each
/// transaction set this emulator carries a table for whose detail table repeats, including
/// ones the issue did not cite, and two releases, since the grouping is the transaction set's
/// and not one release's.
#[tokio::test]
async fn a_repeating_detail_segment_is_offered_as_the_loop_the_document_groups_it_under() {
    let router = b2bi_router();

    // Each row: the `X12TransactionSet`, the `X12Version`, the segment its detail table
    // repeats and how many element positions that segment carries.
    let cases: Vec<(&str, &str, &str, usize)> = vec![
        ("X12_850", "VERSION_4010", "PO1", 25),
        ("X12_855", "VERSION_4010", "PO1", 25),
        ("X12_860", "VERSION_4010", "POC", 27),
        ("X12_865", "VERSION_5010", "POC", 27),
        ("X12_810", "VERSION_4010", "IT1", 25),
        ("X12_856", "VERSION_4010", "HL", 4),
        ("X12_846", "VERSION_5010", "LIN", 31),
        ("X12_997", "VERSION_4010", "AK2", 3),
    ];

    for (transaction_set, version, segment, count) in cases {
        let case = format!("{transaction_set} at {version}");
        let case = case.as_str();
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request("JSONATA", transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);
        let (transaction, _, _) = segments(case, &template);

        let member = format!("{segment}-8000_loop");
        let occurrences = transaction["segments"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .find_map(|entry| entry.get(&member).cloned())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the body must group the detail table under {member}, \
                     got {transaction}"
                )
            });
        let occurrence = occurrences
            .as_array()
            .and_then(|items| items.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: {member} must hold one occurrence, got {occurrences}")
            });
        let positions: Vec<String> = occurrence
            .as_object()
            .map(|members| {
                members
                    .keys()
                    .filter(|key| is_element_key(key))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let wanted: Vec<String> = (1..=count)
            .map(|position| format!("{segment}_{position:02}"))
            .collect();
        assert_eq!(
            positions, wanted,
            "case {case:?}: the occurrence must offer every element position of {segment}, \
             got {positions:?}"
        );
        for position in &positions {
            let value = body_element(&transaction, position);
            assert_eq!(
                value.as_deref(),
                Some(PLACEHOLDER),
                "case {case:?}: {position} must be the bare placeholder, got {value:?}"
            );
        }
    }
}

/// RULE: the element positions a body segment of a generated template offers are the ones
/// the REQUESTED X12 release's segment directory defines for that segment — a position a
/// LATER release added to the segment is not offered for an earlier release, because the
/// interchange a template for that release describes cannot carry it.
///
/// The segment the rule is read on is the geographic location segment, whose directory entry
/// ends at the location identifier below release 5010 and takes a seventh element, the
/// country subdivision code, from that release on (source: the ASC X12 segment directory at
/// each release, the same source
/// `create_starter_mapping_template::BODY_SEGMENTS` names). The rows span every release the
/// model declares (`X12_VERSION_VALUES`), so they cover each published bound — the last
/// release below the change and the release at it — and the one past it, the HIPAA-constrained
/// release of the same number; and they cover two transaction sets whose tables name the
/// segment, since the rule is the directory's and not one transaction set's. A segment the
/// directory did NOT change (the name segment, six elements at every release) is asserted
/// beside it, so a template that simply moved every count would fail.
#[tokio::test]
async fn a_body_segment_offers_the_element_positions_of_the_requested_release() {
    let router = b2bi_router();

    // The release each modelled `X12Version` names, and how many element positions the
    // geographic location segment carries at it.
    let releases: Vec<(&str, usize)> = vec![
        ("VERSION_4010", 6),
        ("VERSION_4030", 6),
        ("VERSION_4050", 6),
        // The last release below the one that grows the segment…
        ("VERSION_4060", 6),
        // …the release at it…
        ("VERSION_5010", 7),
        // …and the one past it: the HIPAA-constrained release of the same number.
        ("VERSION_5010_HIPAA", 7),
    ];
    assert_eq!(
        releases.len(),
        X12_VERSION_VALUES.len(),
        "the rows must span every modelled X12Version, got {:?} against {X12_VERSION_VALUES:?}",
        releases.iter().map(|(version, _)| *version).collect::<Vec<&str>>()
    );

    // Two transaction sets whose X12 table names both segments: the purchase order the
    // issue cites and the ship notice, which carries them in another table order.
    for transaction_set in ["X12_850", "X12_856"] {
        for (version, expected) in &releases {
            let case = format!("{transaction_set} at {version}");
            let case = case.as_str();
            assert!(
                X12_VERSION_VALUES.contains(version),
                "case {case:?}: {version} is not a modelled X12Version"
            );
            let (status, body) = call(
                &router,
                "CreateStarterMappingTemplate",
                request("JSONATA", transaction_set, version),
            )
            .await;
            let template = mapping_template(case, status, &body);
            let (transaction, _, _) = segments(case, &template);

            for (segment, count) in [("N4", *expected), ("N1", 6)] {
                let positions = segment_positions(&transaction["segments"], segment)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the body must carry the {segment} segment, \
                             got {transaction}"
                        )
                    });
                let wanted: Vec<String> = (1..=count)
                    .map(|position| format!("{segment}_{position:02}"))
                    .collect();
                assert_eq!(
                    positions, wanted,
                    "case {case:?}: segment {segment} must offer the element positions its \
                     directory entry has at that release, got {positions:?}"
                );
                for position in &positions {
                    let value = body_element(&transaction, position);
                    assert_eq!(
                        value.as_deref(),
                        Some(PLACEHOLDER),
                        "case {case:?}: {position} must be the bare placeholder, got {value:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the element positions a body segment offers are counted from the segment's own entry
/// in the ASC X12 segment directory and from nothing else — in particular not from how far a
/// quoted template was quoted — so a segment whose entry runs long offers every one of its
/// positions and nothing past them.
///
/// The rows are the segments whose directory entry runs past ten element positions, which is
/// where a quoted template stops being readable: the currency segment (twenty-one elements:
/// the entity and currency the transaction is priced in, the exchange rate, the second party's
/// entity and currency, the market the rate is quoted on, then five date/time triplets), the
/// baseline item segments of a purchase order and an invoice and the line-item change segment
/// (a leading group then ten product/service id qualifier-and-id pairs, twenty-five,
/// twenty-five and twenty-seven elements) and the item identification segment (thirty-one).
/// Source: the ASC X12 segment directory, the source
/// `create_starter_mapping_template::BODY_SEGMENTS` names. The rows differ along the segment,
/// the transaction set whose table places it — including sets the issue did not cite — and the
/// release, since the directory gives these segments the same entry at every release the model
/// declares.
#[tokio::test]
async fn a_long_body_segment_offers_every_position_its_directory_entry_defines() {
    let router = b2bi_router();

    // (the `X12TransactionSet`, the `X12Version`, the segment, the element positions its
    // directory entry defines)
    let rows: Vec<(&str, &str, &str, usize)> = vec![
        ("X12_850", "VERSION_4010", "CUR", 21),
        ("X12_850", "VERSION_4010", "PO1", 25),
        ("X12_855", "VERSION_4060", "CUR", 21),
        ("X12_860", "VERSION_5010", "CUR", 21),
        ("X12_860", "VERSION_5010", "POC", 27),
        ("X12_865", "VERSION_5010_HIPAA", "CUR", 21),
        ("X12_810", "VERSION_4030", "CUR", 21),
        ("X12_810", "VERSION_4030", "IT1", 25),
        ("X12_846", "VERSION_4050", "LIN", 31),
    ];

    for (transaction_set, version, segment, count) in rows {
        let case = format!("{transaction_set} at {version}, segment {segment}");
        let case = case.as_str();
        assert!(
            X12_VERSION_VALUES.contains(&version),
            "case {case:?}: {version} is not a modelled X12Version"
        );
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request("JSONATA", transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);
        let (transaction, _, _) = segments(case, &template);
        let positions =
            segment_positions(&transaction["segments"], segment).unwrap_or_else(|| {
                panic!("case {case:?}: the body must carry the {segment} segment, got {transaction}")
            });
        let wanted: Vec<String> = (1..=count)
            .map(|position| format!("{segment}_{position:02}"))
            .collect();
        assert_eq!(
            positions, wanted,
            "case {case:?}: segment {segment} must offer every element position its directory \
             entry defines and none past them, got {positions:?}"
        );
        for position in &positions {
            let value = body_element(&transaction, position);
            assert_eq!(
                value.as_deref(),
                Some(PLACEHOLDER),
                "case {case:?}: {position} must be the bare placeholder, got {value:?}"
            );
        }
    }
}

/// One row of [`a_template_offers_the_segments_of_its_example_interchange`]: the
/// `X12TransactionSet` and `X12Version` the request names, and the segments the template's
/// transaction body must offer for them, in document order, each with the number of element
/// positions it offers.
type ExampleBodyCase<'a> = (&'a str, &'a str, Vec<(&'a str, usize)>);

/// RULE: a starter template describes ONE interchange of the requested transaction set, so
/// the transaction's `segments` list offers an object per segment the example interchange of
/// that transaction set writes between ST and SE, in the order it writes them — the beginning
/// segment, the segments of the heading, the occurrence of the segment its detail table
/// repeats with the segments that occurrence carries, and the totals of the summary table —
/// and nothing beside them: no object for a segment of the transaction set's standard table
/// the example does not write, and no second object for a segment it writes once. Every
/// element position of each of those segments is offered, and each is the bare token.
///
/// This is the member list a caller's mapping is written against, so an object the template
/// offers that the described interchange does not carry is a path the EDI the service builds
/// does not have, and a segment of that interchange the template leaves out is a field the
/// mapping cannot supply at all.
///
/// Source: the example interchange of each transaction set — for the purchase order, the
/// worked example this operation's envelope is itself taken from — and, per segment, the
/// element count the ASC X12 segment directory gives it at the requested release. The rows
/// differ along what the rule generalises over: the transaction set (four of them, including
/// ones the issue did not cite, with detail tables that repeat different segments and bodies
/// that group them differently) and the release, which moves a count without moving a
/// segment.
#[tokio::test]
async fn a_template_offers_the_segments_of_its_example_interchange() {
    let router = b2bi_router();

    let cases: Vec<ExampleBodyCase<'_>> = vec![
        (
            "X12_850",
            "VERSION_4010",
            vec![
                ("BEG", 12),
                ("CUR", 21),
                ("REF", 4),
                ("ITD", 15),
                ("DTM", 6),
                ("PKG", 5),
                ("TD5", 15),
                ("N1", 6),
                ("N3", 2),
                ("N4", 6),
                // The ordered item, inside the occurrence of the detail loop, with the
                // description and physical details the example writes under it…
                ("PO1", 25),
                ("PID", 9),
                ("PO4", 18),
                // …and the transaction totals beside that loop.
                ("CTT", 7),
            ],
        ),
        (
            // The same example at the release that grows the geographic location segment:
            // the segments are the example's either way, only N4's count moves.
            "X12_850",
            "VERSION_5010",
            vec![
                ("BEG", 12),
                ("CUR", 21),
                ("REF", 4),
                ("ITD", 15),
                ("DTM", 6),
                ("PKG", 5),
                ("TD5", 15),
                ("N1", 6),
                ("N3", 2),
                ("N4", 7),
                ("PO1", 25),
                ("PID", 9),
                ("PO4", 18),
                ("CTT", 7),
            ],
        ),
        (
            "X12_810",
            "VERSION_4010",
            vec![
                ("BIG", 8),
                ("CUR", 21),
                ("REF", 4),
                ("PER", 9),
                ("DTM", 6),
                ("N1", 6),
                ("N2", 2),
                ("N3", 2),
                ("N4", 6),
                ("IT1", 25),
                ("PID", 9),
                ("TDS", 4),
                ("CTT", 7),
            ],
        ),
        (
            // A body whose detail table repeats the hierarchical level segment, which carries
            // the rest of the example inside its occurrence.
            "X12_856",
            "VERSION_4010",
            vec![
                ("BSN", 6),
                ("DTM", 6),
                ("REF", 4),
                ("HL", 4),
                ("LIN", 31),
                ("N1", 6),
                ("N2", 2),
                ("N3", 2),
                ("N4", 6),
                ("CTT", 7),
            ],
        ),
        (
            // An acknowledgment: a body of three segments, the middle one its detail loop.
            "X12_997",
            "VERSION_4010",
            vec![("AK1", 3), ("AK2", 3), ("AK9", 9)],
        ),
    ];

    for (transaction_set, version, expected) in cases {
        let case = format!("{transaction_set} at {version}");
        let case = case.as_str();
        assert!(
            X12_VERSION_VALUES.contains(&version),
            "case {case:?}: {version} is not a modelled X12Version"
        );
        let (status, body) = call(
            &router,
            "CreateStarterMappingTemplate",
            request("JSONATA", transaction_set, version),
        )
        .await;
        let template = mapping_template(case, status, &body);
        let (transaction, _, _) = segments(case, &template);
        let offered_body = transaction["segments"].clone();

        // The segments the body offers, in document order — the occurrence of the detail loop
        // and the segments inside it among them.
        let offered = body_segment_ids(&offered_body);
        let wanted: Vec<String> = expected
            .iter()
            .map(|(segment, _)| (*segment).to_string())
            .collect();
        assert_eq!(
            offered, wanted,
            "case {case:?}: the body must offer the segments the example interchange writes, \
             in that order, got {offered:?} in {transaction}"
        );

        for (segment, count) in &expected {
            let positions = segment_positions(&offered_body, segment).unwrap_or_else(|| {
                panic!("case {case:?}: the body must carry the {segment} segment, got {transaction}")
            });
            let positions_wanted: Vec<String> = (1..=*count)
                .map(|position| format!("{segment}_{position:02}"))
                .collect();
            assert_eq!(
                positions, positions_wanted,
                "case {case:?}: segment {segment} must offer every element position its \
                 directory entry defines at that release, got {positions:?}"
            );
            for position in &positions {
                let value = body_element(&transaction, position);
                assert_eq!(
                    value.as_deref(),
                    Some(PLACEHOLDER),
                    "case {case:?}: {position} must be the bare placeholder, got {value:?}"
                );
            }
        }
    }
}
