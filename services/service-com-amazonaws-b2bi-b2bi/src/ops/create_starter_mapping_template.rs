// SPDX-License-Identifier: CC0-1.0

//! @op CreateStarterMappingTemplate
//! Generates a starter mapping template — a JSONata (JSON) document or an XSLT 1.0
//! stylesheet — for the X12 transaction set and version the request names: a COMPLETE
//! example X12 envelope, every one of its elements carrying a value of that element's X12
//! form and fixed width, around a transaction whose every element position is a
//! PLACEHOLDER the caller replaces with an expression over its own input file.
//!
//! The operation mints no resource and persists nothing: its output is a single
//! `mappingTemplate` string, and the model gives a template no id and no
//! Get/List/Delete, so the template is a function of the request (and of the sample
//! object it names) and two identical requests answer with the identical template.
//!
//! ## Two sources for the template
//!
//! * WITHOUT `outputSampleLocation` the template comes from `templateDetails`: the X12
//!   envelope the requested transaction set and version determine, filled in as a worked
//!   example interchange, and the [`PLACEHOLDER`] value at every element position INSIDE
//!   the transaction, which is what the caller must supply an expression for.
//! * WITH `outputSampleLocation` the template is DERIVED FROM THE SAMPLE at both levels —
//!   "if you provide a sample EDI file with the same structure as the EDI files that you
//!   wish to generate, then the service can generate a mapping template": each envelope
//!   element carries the value the sample holds at that element position, and an element
//!   position INSIDE the transaction that the sample filled carries the [`PLACEHOLDER`]
//!   token with that sampled value behind it ([`sampled_placeholder`]), so a caller
//!   recovers which value of its own specimen belongs at the position it must still map.
//!   An element position the requested transaction set defines that the sample did not fill
//!   keeps the bare token ([`fill_from_sample`]). The object is read through the emulator's
//!   own Amazon S3 service and parsed as an X12 interchange
//!   ([`super::test_parsing::parse_x12`]). Only a sample that genuinely does not resolve is
//!   the modelled `ResourceNotFoundException`.
//!
//! ## The generated document
//!
//! Both mapping types describe the same tree — an X12 interchange, holding a functional
//! group, holding a transaction:
//!
//! ```text
//! interchanges[0]                      ISA01..ISA15, the interchange header's data
//!   functional_groups[0]               GS01..GS08, the functional group header
//!     transactions[0]                  ST01..ST03, the transaction set header
//!       segments[0..]                   one object per segment of the example interchange
//!                                       this operation generates for that transaction
//!                                       set, its detail table grouped into one loop entry
//! ```
//!
//! The interchange the envelope describes and the transaction body inside it are ONE worked
//! example: the envelope carries that example's interchange, group and transaction headers
//! ([`isa_element_value`]) and the body offers the segments the same example writes between
//! ST and SE ([`BODY_SEGMENTS`]), each at every element position its ASC X12 segment
//! directory entry defines rather than only the ones the example fills.
//!
//! A template asks the caller for the fields a mapping SUPPLIES and for nothing an EDI
//! writer derives itself, so it carries no envelope TRAILER (IEA, GE and SE hold the count
//! of what the envelope encloses and the echo of its control number, which
//! `super::test_conversion` computes from the document) and no ISA16, which declares the
//! component element separator the interchange is written with rather than data in it.
//!
//! An envelope segment's elements sit directly in the object that holds the segment, keyed
//! `<SEGMENT>_<position>_<ElementName>` (`ST_01_TransactionSetIdentifierCode`). The
//! segments INSIDE the transaction sit in its `segments` list, one object each, its
//! elements keyed `<SEGMENT>_<position>` (`BEG_01`) — which is also what NAMES the segment,
//! as the X12 reader's `segment_id` marker does for a parsed document
//! ([`super::test_parsing::parse_x12`]), because a mapping written against this template is
//! evaluated into a document that reader's own output is compared with. For the same reason
//! the transaction set's detail table is GROUPED the way the reader groups it: the segment
//! that table repeats sits in ONE entry of `segments`, keyed `<SEGMENT>-<position>_loop`
//! and holding one occurrence, the segments that follow it inside that occurrence's own
//! `segments` list, and the transaction set's summary segments beside the loop
//! ([`transaction_body`]), the same grouping the reader reads a SAMPLE's own body under —
//! which is what lets a template generated FOR A SAMPLE be derived from it segment for
//! segment: the template is keyed the same way and offers the same element positions of the
//! requested transaction set's table, with an envelope element carrying the sample's value
//! at that position and a body element the [`PLACEHOLDER`] token the caller greps for,
//! carrying the sampled value behind it where the sample filled the position and bare where
//! it did not. The envelope TRAILERS the reader read reach no template: a template's element
//! keys are what name a segment.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CreateStarterMappingTemplate::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CreateStarterMappingTemplate`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-b2bi-b2bi/smithy-model/com-amazonaws-b2bi-b2bi.json")
//! ```
//!
//! Amazon Web Services B2B Data Interchange uses a mapping template in JSONata or XSLT
//! format to transform a customer input file into a JSON or XML file that can be converted
//! to EDI. If you provide a sample EDI file with the same structure as the EDI files that
//! you wish to generate, then the service can generate a mapping template. The starter
//! template contains placeholder values which you can replace with JSONata or XSLT
//! expressions to take data from your input file and insert it into the JSON or XML file
//! that is used to generate the EDI. If you do not provide a sample EDI file, then the
//! service can generate a mapping template based on the EDI settings in the templateDetails
//! parameter. Currently, we only support generating a template that can generate the input
//! to produce an Outbound X12 EDI file.
//!
//! ## Input
//!
//! * `mappingType` (MappingType, one of: JSONATA | XSLT) **required** — Specify the format
//!   for the mapping template: either JSONATA or XSLT.
//! * `outputSampleLocation` (S3Location) — Specify the location of the sample EDI file that
//!   is used to generate the mapping template.
//! * `templateDetails` (TemplateDetails) **required** — Describes the details needed for
//!   generating the template. Specify the X12 transaction set and version for which the
//!   template is used: currently, we only support X12.
//!
//! ## Output
//!
//! * `mappingTemplate` (String) **required** — Returns a string that represents the mapping
//!   template.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — This exception is thrown when an error occurs in
//!   the Amazon Web Services B2B Data Interchange service.
//! * `ResourceNotFoundException` (HTTP 404) — Occurs when the requested resource does not
//!   exist, or cannot be found. In some cases, the resource exists in a region other than the
//!   region specified in the API call.
//! * `ValidationException` (HTTP 400) — Occurs when a B2BI object cannot be validated against
//!   a request from another object. This exception can be thrown during standard EDI
//!   validation or when custom validation rules fail, such as when element length constraints
//!   are violated, invalid codes are used in code list validations, or required elements are
//!   missing based on configured element requirement rules.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateStarterMappingTemplateError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-b2bi-b2bi.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateStarterMappingTemplateError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.b2bi#CreateStarterMappingTemplate")]
#[derive(Debug)]
pub enum CreateStarterMappingTemplateErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_starter_mapping_template::CreateStarterMappingTemplateError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateStarterMappingTemplateError = crate::scaffolded::Scaffolded<CreateStarterMappingTemplateErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateStarterMappingTemplateErrorModeled> for CreateStarterMappingTemplateError {
    fn from(modeled: CreateStarterMappingTemplateErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The format of the document a request asks for, decoded from the modelled `MappingType`
/// value — the crate's `MAPPING_TYPE_VALUES`, the member list of
/// `smithy_query(query="shape",shape="MappingType")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MappingFormat {
    /// A JSON document whose values the caller replaces with JSONata expressions.
    Jsonata,
    /// A stylesheet whose result tree is the file the EDI is generated from.
    Xslt,
}

impl MappingFormat {
    /// Every format this operation generates, by the modelled `MappingType` value that
    /// asks for it. Kept beside [`MappingFormat::decode`] so a refusal lists exactly the
    /// values `decode` accepts; the crate's integration test asserts this covers every
    /// member of the model's own `MAPPING_TYPE_VALUES`.
    const BY_MAPPING_TYPE: &'static [(&'static str, MappingFormat)] = &[
        ("JSONATA", MappingFormat::Jsonata),
        ("XSLT", MappingFormat::Xslt),
    ];

    /// The format `value` names, or `None` when it is not a modelled `MappingType`.
    fn decode(value: &str) -> Option<Self> {
        Self::BY_MAPPING_TYPE
            .iter()
            .find(|(mapping_type, _)| *mapping_type == value)
            .map(|(_, format)| *format)
    }

    /// The `MappingType` values this operation accepts, for a refusal message.
    fn accepted() -> String {
        Self::BY_MAPPING_TYPE
            .iter()
            .map(|(mapping_type, _)| *mapping_type)
            .collect::<Vec<&str>>()
            .join(", ")
    }
}

/// The longest template this operation answers with: the modelled `MappingTemplate` bound
/// (`len 0..350000`), the member `TestMapping`, `CreateTransformer` and `UpdateTransformer`
/// accept a template in. A template past it could not be used with the operations it is
/// generated for, so the request is refused instead of answered with one.
const MAX_TEMPLATE_CHARS: usize = 350_000;

/// The XSLT namespace every generated stylesheet declares.
const XSL_NAMESPACE: &str = "http://www.w3.org/1999/XSL/Transform";

/// The stylesheet version every generated stylesheet declares: XSLT 1.0, the version
/// every XSLT processor implements.
const XSL_VERSION: &str = "1.0";

/// GS07, the Responsible Agency Code carried by every X12 functional group: `X`, the
/// Accredited Standards Committee X12. Fixed because this operation generates X12
/// templates only — "currently, we only support generating a template that can generate
/// the input to produce an Outbound X12 EDI file".
const X12_RESPONSIBLE_AGENCY_CODE: &str = "X";

/// The X12 envelope element names, the document's member names, the release ISA11
/// changes meaning at all, and the detail-table LOOP a transaction set's segments are
/// grouped into all belong to this service's X12 READER (`super::test_parsing`),
/// which is the module that owns what an X12 document is made of: a starter template
/// describes the very document that reader builds, so the two cannot disagree about the
/// name of an element or of a member, nor about which segment a transaction set's detail
/// table repeats or where the segments around it sit.
use super::test_parsing::{
    detail_loop_key, detail_loop_segment, isa_element_names, FUNCTIONAL_GROUPS_KEY,
    FUNCTIONAL_GROUP_ITEM, GS_ELEMENTS, INTERCHANGES_KEY, INTERCHANGE_ITEM, ISA11_PRE_4020,
    LOOP_KEY_SUFFIX, SEGMENTS_KEY, SEGMENT_ID_KEY, SEGMENT_ITEM, ST_ELEMENTS, SUMMARY_SEGMENTS,
    TRANSACTIONS_KEY, TRANSACTION_ITEM,
};

/// The value a starter template carries at every element position INSIDE the transaction,
/// the content the caller must supply: "the starter template contains placeholder values
/// which you can replace with JSONata or XSLT expressions to take data from your input
/// file". The envelope around that transaction is filled in, so the template a caller edits
/// is a complete interchange already.
///
/// One fixed word, carrying neither the element's name nor the expression language nor any
/// value: it is what a generated template reads for every such field on both paths, so a
/// caller recognises — and substitutes an expression for — a field it must fill the same way
/// whether or not it named a sample.
pub const PLACEHOLDER: &str = "PLACEHOLDER";

/// One node of a starter template's document tree, rendered to JSON for a `JSONATA`
/// template and to XML for an `XSLT` one.
///
/// It mirrors the tree a PARSED X12 interchange takes ([`super::test_parsing::Node`], the
/// reader's own): the keys a starter template carries placeholders under are the keys a
/// parsed interchange carries values under, which is what lets
/// [`fill_from_sample`] read a sample's value for the element a template key
/// names.
///
/// A map keeps its members in INSERTION order — the positional order of an X12 segment's
/// elements — which a `serde_json::Value` (a sorted map) would lose.
#[derive(Clone)]
enum Node {
    /// A leaf: either a value the request determines or a placeholder.
    Text(String),
    /// Named children, in order.
    Map(Vec<(String, Node)>),
    /// A repeatable child — an interchange, a functional group, a transaction set. `item`
    /// is the element name each repetition takes in the XML rendering; JSON renders the
    /// repetitions as an array.
    List { item: String, items: Vec<Node> },
}

impl ::serde::Serialize for Node {
    fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Node::Text(text) => serializer.serialize_str(text),
            Node::Map(members) => {
                serializer.collect_map(members.iter().map(|(key, child)| (key.as_str(), child)))
            }
            Node::List { items, .. } => serializer.collect_seq(items.iter()),
        }
    }
}

/// The modelled server error for a template that could not be rendered.
fn render_failed<E: ::std::fmt::Display>(error: E) -> CreateStarterMappingTemplateError {
    CreateStarterMappingTemplateErrorModeled::InternalServerException(InternalServerException {
        message: format!("the starter mapping template could not be rendered: {error}"),
        retry_after_seconds: None,
    })
    .into()
}

/// An X12 element's key in a template: the segment id, the element's two-digit position
/// within that segment and the element's name — `ST_01_TransactionSetIdentifierCode`, the
/// naming B2BI's X12 documents use.
///
/// A segment's elements sit DIRECTLY in the object that holds the segment (an interchange
/// carries its own ISA elements, a functional group its GS elements, a transaction its ST
/// elements), so the segment and position prefix is also what keeps two same-named
/// elements apart — ISA05 and ISA07 are both the Interchange ID Qualifier.
fn element_key(segment: &str, position: usize, name: &str) -> String {
    format!("{segment}_{position:02}_{name}")
}

/// The key of an element of a segment INSIDE the transaction: the segment id and the
/// element's two-digit position alone (`BEG_01`), because the X12 schema of the
/// transaction set — not the envelope — names those elements.
fn body_element_key(segment: &str, position: usize) -> String {
    format!("{segment}_{position:02}")
}

/// A transaction set's beginning segment: the segment the X12 standard puts first in
/// that transaction set's heading table, right after ST.
struct BeginningSegment {
    /// The X12 segment id — `BEG` for a purchase order.
    id: &'static str,
    /// The segment's leading elements, in positional order, by name.
    elements: &'static [&'static str],
}

/// The beginning segment of each X12 transaction set a starter template carries a body
/// for, by the transaction set code the request names.
///
/// Source: the heading table of each named transaction set in the ASC X12 standard — the
/// segment that follows ST and its leading elements. A transaction set that is not listed
/// gets the envelope and the ST/SE pair alone, because this emulator has no segment table
/// for it; the template is a STARTER either way, so the segments it does not carry are
/// the ones the caller adds.
const BEGINNING_SEGMENTS: &[(&str, BeginningSegment)] = &[
    (
        // 850 Purchase Order
        "850",
        BeginningSegment {
            id: "BEG",
            elements: &[
                "TransactionSetPurposeCode",
                "PurchaseOrderTypeCode",
                "PurchaseOrderNumber",
                "ReleaseNumber",
                "Date",
                "ContractNumber",
                "AcknowledgmentType",
                "InvoiceTypeCode",
                "ContractTypeCode",
                "SecurityLevelCode",
                "TransactionTypeCode",
                "PurchaseCategory",
            ],
        },
    ),
    (
        // 855 Purchase Order Acknowledgment
        "855",
        BeginningSegment {
            id: "BAK",
            elements: &[
                "TransactionSetPurposeCode",
                "AcknowledgmentType",
                "PurchaseOrderNumber",
                "Date",
                "ReleaseNumber",
                "RequestReferenceNumber",
                "ContractNumber",
            ],
        },
    ),
    (
        // 860 Purchase Order Change Request
        "860",
        BeginningSegment {
            id: "BCH",
            elements: &[
                "TransactionSetPurposeCode",
                "PurchaseOrderTypeCode",
                "PurchaseOrderNumber",
                "ReleaseNumber",
                "ChangeOrderSequenceNumber",
                "Date",
            ],
        },
    ),
    (
        // 865 Purchase Order Change Acknowledgment
        "865",
        BeginningSegment {
            id: "BCA",
            elements: &[
                "TransactionSetPurposeCode",
                "AcknowledgmentType",
                "PurchaseOrderNumber",
                "ReleaseNumber",
                "ChangeOrderSequenceNumber",
                "Date",
            ],
        },
    ),
    (
        // 810 Invoice
        "810",
        BeginningSegment {
            id: "BIG",
            elements: &[
                "Date",
                "InvoiceNumber",
                "PurchaseOrderDate",
                "PurchaseOrderNumber",
                "ReleaseNumber",
                "ChangeOrderSequenceNumber",
                "TransactionTypeCode",
                "TransactionSetPurposeCode",
            ],
        },
    ),
    (
        // 856 Ship Notice/Manifest
        "856",
        BeginningSegment {
            id: "BSN",
            elements: &[
                "TransactionSetPurposeCode",
                "ShipmentIdentification",
                "Date",
                "Time",
                "HierarchicalStructureCode",
                "TransactionTypeCode",
            ],
        },
    ),
    (
        // 846 Inventory Inquiry/Advice
        "846",
        BeginningSegment {
            id: "BIA",
            elements: &[
                "TransactionSetPurposeCode",
                "ReportTypeCode",
                "ReferenceIdentification",
                "Date",
                "Time",
            ],
        },
    ),
    (
        // 852 Product Activity Data
        "852",
        BeginningSegment {
            id: "XQ",
            elements: &["ReportingCode", "Date", "Date"],
        },
    ),
    (
        // 864 Text Message
        "864",
        BeginningSegment {
            id: "BMG",
            elements: &["TransactionSetPurposeCode", "Description", "MessageTypeCode"],
        },
    ),
    (
        // 867 Product Transfer and Resale Report
        "867",
        BeginningSegment {
            id: "BPT",
            elements: &[
                "TransactionSetPurposeCode",
                "ReferenceIdentification",
                "Date",
                "TransactionTypeCode",
            ],
        },
    ),
    (
        // 820 Payment Order/Remittance Advice
        "820",
        BeginningSegment {
            id: "BPR",
            elements: BPR_ELEMENTS,
        },
    ),
    (
        // 835 Health Care Claim Payment/Advice
        "835",
        BeginningSegment {
            id: "BPR",
            elements: BPR_ELEMENTS,
        },
    ),
    (
        // 824 Application Advice
        "824",
        BeginningSegment {
            id: "BGN",
            elements: BGN_ELEMENTS,
        },
    ),
    (
        // 834 Benefit Enrollment and Maintenance
        "834",
        BeginningSegment {
            id: "BGN",
            elements: BGN_ELEMENTS,
        },
    ),
    (
        // 270 Eligibility, Coverage or Benefit Inquiry
        "270",
        BeginningSegment {
            id: "BHT",
            elements: BHT_ELEMENTS,
        },
    ),
    (
        // 271 Eligibility, Coverage or Benefit Information
        "271",
        BeginningSegment {
            id: "BHT",
            elements: BHT_ELEMENTS,
        },
    ),
    (
        // 276 Health Care Claim Status Request
        "276",
        BeginningSegment {
            id: "BHT",
            elements: BHT_ELEMENTS,
        },
    ),
    (
        // 277 Health Care Claim Status Response
        "277",
        BeginningSegment {
            id: "BHT",
            elements: BHT_ELEMENTS,
        },
    ),
    (
        // 278 Health Care Services Review Information
        "278",
        BeginningSegment {
            id: "BHT",
            elements: BHT_ELEMENTS,
        },
    ),
    (
        // 837 Health Care Claim
        "837",
        BeginningSegment {
            id: "BHT",
            elements: BHT_ELEMENTS,
        },
    ),
    (
        // 214 Transportation Carrier Shipment Status Message
        "214",
        BeginningSegment {
            id: "B10",
            elements: &[
                "ReferenceIdentification",
                "ShipmentIdentificationNumber",
                "StandardCarrierAlphaCode",
            ],
        },
    ),
    (
        // 940 Warehouse Shipping Order
        "940",
        BeginningSegment {
            id: "W05",
            elements: &["ReportingCode", "DepositorOrderNumber", "PurchaseOrderNumber"],
        },
    ),
    (
        // 945 Warehouse Shipping Advice
        "945",
        BeginningSegment {
            id: "W06",
            elements: &[
                "ReportingCode",
                "DepositorOrderNumber",
                "Date",
                "ShipmentIdentificationNumber",
            ],
        },
    ),
    (
        // 997 Functional Acknowledgment
        "997",
        BeginningSegment {
            id: "AK1",
            elements: AK1_ELEMENTS,
        },
    ),
    (
        // 999 Implementation Acknowledgment
        "999",
        BeginningSegment {
            id: "AK1",
            elements: AK1_ELEMENTS,
        },
    ),
];

/// BHT, the Beginning of Hierarchical Transaction segment the HIPAA transaction sets open
/// with.
const BHT_ELEMENTS: &[&str] = &[
    "HierarchicalStructureCode",
    "TransactionSetPurposeCode",
    "ReferenceIdentification",
    "Date",
    "Time",
    "TransactionTypeCode",
];

/// BGN, the Beginning Segment.
const BGN_ELEMENTS: &[&str] = &[
    "TransactionSetPurposeCode",
    "ReferenceIdentification",
    "Date",
    "Time",
    "TimeCode",
    "OriginalReferenceNumber",
    "TransactionTypeCode",
    "ActionCode",
    "SecurityLevelCode",
];

/// BPR, the Beginning Segment for Payment Order/Remittance Advice.
const BPR_ELEMENTS: &[&str] = &[
    "TransactionHandlingCode",
    "MonetaryAmount",
    "CreditDebitFlagCode",
    "PaymentMethodCode",
    "PaymentFormatCode",
    "DfiIdNumberQualifier",
    "DfiIdentificationNumber",
    "AccountNumberQualifier",
    "AccountNumber",
    "OriginatingCompanyIdentifier",
];

/// AK1, the Functional Group Response Header an acknowledgment opens with.
const AK1_ELEMENTS: &[&str] = &[
    "FunctionalIdentifierCode",
    "GroupControlNumber",
    "VersionReleaseIndustryIdentifierCode",
];

/// The beginning segment [`BEGINNING_SEGMENTS`] holds for `transaction_set_code`, if any.
fn beginning_segment(transaction_set_code: &str) -> Option<&'static BeginningSegment> {
    BEGINNING_SEGMENTS
        .iter()
        .find(|(code, _)| *code == transaction_set_code)
        .map(|(_, segment)| segment)
}

/// A segment of a transaction set's body that follows its beginning segment: the X12
/// segment id and the number of data elements the segment carries.
///
/// A body element is keyed by its POSITION alone ([`body_element_key`]), so the COUNT is
/// everything a template needs of such a segment — unlike an envelope segment, whose
/// elements are keyed by name as well.
struct BodySegment {
    /// The X12 segment id — `REF` for a reference identification.
    id: &'static str,
    /// How many data elements the ASC X12 segment directory gives that segment.
    elements: usize,
}

/// One entry of a transaction set's table.
const fn body(id: &'static str, elements: usize) -> BodySegment {
    BodySegment { id, elements }
}

/// How many elements the CUR (Currency) segment carries: the entity and the currency the
/// transaction is priced in, the exchange rate, the second party's entity and currency, the
/// market the rate is quoted on, and then the five date/time triplets — a qualifier, a date
/// and a time each — the segment ends with.
///
/// Source: the ASC X12 segment directory entry for the currency segment, which gives it
/// twenty-one elements at every release this service's `X12Version` declares. A count may
/// never be read off a REPLAY EXCERPT of a recorded template instead: a replay clips the
/// value it reports, so the last position such an excerpt shows is where the report stopped,
/// not where the segment ends.
const CUR_ELEMENTS: usize = 21;

/// How many elements the N4 (Geographic Location) segment carries BEFORE the release that
/// grows it ([`RELEASE_GROWN_SEGMENTS`]): the city, the state or province, the postal code,
/// the country and the location qualifier and identifier.
const N4_ELEMENTS: usize = 6;

/// How many elements the POC (Line Item Change) segment carries: the assigned
/// identification, the change or response type code, the quantities ordered and left to
/// receive, the composite unit of measure, the unit price and its basis, then the ten
/// product/service id qualifier-and-id pairs that end the segment.
///
/// Source: the ASC X12 segment directory entry for the line item change segment, the segment
/// the purchase order change transaction sets repeat in their detail table
/// (`super::test_parsing::detail_loop_segment`).
const POC_ELEMENTS: usize = 27;

/// How many elements the ITD (Terms of Sale/Deferred Terms of Sale) segment carries: the
/// terms type and terms basis date codes, the discount percent, the discount due date and
/// the days due, the net due date and the net days, the discount amount, the deferred due
/// date and the amount deferred, the percent of the invoice payable, the description, the
/// day of the month, the payment method code and the closing percent.
///
/// Source: the ASC X12 segment directory entry for the terms of sale segment.
const ITD_ELEMENTS: usize = 15;

/// How many elements the PKG (Marking, Packaging, Loading) segment carries: the item
/// description type, the packaging characteristic code, the agency qualifier code, the
/// packaging description code and the description.
///
/// Source: the ASC X12 segment directory entry for the marking, packaging and loading
/// segment.
const PKG_ELEMENTS: usize = 5;

/// How many elements the TD5 (Carrier Details, Routing Sequence/Transit Time) segment
/// carries: the routing sequence code, the carrier's identification code and its qualifier,
/// the transportation method, the routing, the shipment order status, the location
/// qualifier and identifier, the transit direction and its time qualifier, the transit
/// time, the three service level codes and the country.
///
/// Source: the ASC X12 segment directory entry for the routing sequence segment.
const TD5_ELEMENTS: usize = 15;

/// How many elements the PO4 (Item Physical Details) segment carries: the pack, the size
/// and its unit, the packaging code, the weight qualifier, the gross weight per pack and
/// its unit, the gross volume per pack and its unit, the length, the width, the height and
/// their unit, the inner pack, the surface or layer position, the assigned identification,
/// the number and the size.
///
/// Source: the ASC X12 segment directory entry for the item physical details segment, the
/// segment a purchase order's example line item is detailed with.
const PO4_ELEMENTS: usize = 18;

/// The segments whose element list the ASC X12 segment directory GREW at a release, as
/// `(segment id, the release the element joins at, the count from that release on)`.
///
/// A body element is keyed by its position, so a template generated for an EARLIER release
/// that offered a later release's positions would ask a caller to map fields the interchange
/// it describes cannot carry. The count a segment is given below its entry's release is the
/// one [`BODY_SEGMENTS`] holds.
///
/// Source: the ASC X12 segment directory at each release — the geographic location segment
/// takes its country subdivision code (N407) at release 5010, where it ended at the location
/// identifier (N406) before.
const RELEASE_GROWN_SEGMENTS: &[(&str, u32, usize)] = &[("N4", 5010, 7)];

/// How many element positions `segment` carries at X12 release `release`: the count its
/// entry in [`BODY_SEGMENTS`] holds, raised to the one the directory gives it from the
/// release that grew it on ([`RELEASE_GROWN_SEGMENTS`]).
fn release_elements(segment: &BodySegment, release: u32) -> usize {
    RELEASE_GROWN_SEGMENTS
        .iter()
        .filter(|(id, grown_at, _)| *id == segment.id && release >= *grown_at)
        .map(|(_, _, count)| *count)
        .max()
        .unwrap_or(segment.elements)
}

/// The segments the example interchange of each transaction set writes AFTER its beginning
/// segment, in the order that example writes them — so a segment of the transaction set's
/// table the example does not write has no entry here, and the repeating segment of its
/// detail table has one, the occurrence the template offers.
///
/// A generated template describes ONE interchange: its envelope elements carry that
/// example's own interchange, group and transaction headers ([`isa_element_value`]) and its
/// body is that same example's transaction, which is why the two are read from one source
/// rather than from the standard's table of every segment a transaction set ALLOWS — a
/// template that offered every optional segment of such a table would describe no
/// interchange a trading partner sends, and a caller would have to delete most of it before
/// writing a mapping against it. Each segment is still offered at the FULL element count of
/// its directory entry, so a mapping can address every field the standard defines for the
/// segment rather than the ones the example happens to fill.
///
/// Source: the example interchange of each transaction set — for the purchase order, the
/// worked example this operation's own envelope is taken from, whose heading carries the
/// currency it is priced in, the reference identification, the terms of sale, the date, the
/// marking segment, the routing and the ship-to party, and whose detail table carries the
/// ordered item with its description and physical details — and, for each segment, the
/// element count the ASC X12 segment directory gives it at the
/// requested release. The directory is the ONLY source of a count, never how far a recorded
/// template was quoted. A count the directory GREW at a
/// release is the one that release's entry gives rather than a later one's, which is applied
/// per request ([`RELEASE_GROWN_SEGMENTS`]), so the entry here is the count below every such
/// release. The segment a transaction set's detail table REPEATS belongs in its entry: the
/// body groups that segment into the loop the canonical document keys it under
/// (`super::test_parsing::detail_loop_segment`), and an example that wrote no occurrence of
/// it would offer a caller no line item to map at all. A transaction set this emulator
/// carries no example for is generated with its beginning segment alone; the template is a
/// STARTER either way, so the segments it does not carry are the ones the caller adds.
const BODY_SEGMENTS: &[(&str, &[BodySegment])] = &[
    (
        // 850 Purchase Order: the heading segments the example interchange writes — the
        // currency it is priced in, the reference identification, the terms of sale, the
        // date, the marking segment, the routing and the ship-to party — then the item it
        // orders and the transaction totals that close its summary table.
        "850",
        &[
            body("CUR", CUR_ELEMENTS),
            body("REF", 4),
            body("ITD", ITD_ELEMENTS),
            body("DTM", 6),
            body("PKG", PKG_ELEMENTS),
            body("TD5", TD5_ELEMENTS),
            body("N1", 6),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            // The ordered item: the baseline item segment the detail table repeats, with the
            // description and the physical details the example writes inside its occurrence.
            body("PO1", 25),
            body("PID", 9),
            body("PO4", PO4_ELEMENTS),
            body("CTT", 7),
        ],
    ),
    (
        // 855 Purchase Order Acknowledgment: the same item segment, acknowledged.
        "855",
        &[
            body("CUR", CUR_ELEMENTS),
            body("REF", 4),
            body("PER", 9),
            body("DTM", 6),
            body("N1", 6),
            body("N2", 2),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            body("PO1", 25),
            body("PID", 9),
            body("CTT", 7),
        ],
    ),
    (
        // 860 Purchase Order Change Request: the line item change segment its detail table
        // repeats.
        "860",
        &[
            body("CUR", CUR_ELEMENTS),
            body("REF", 4),
            body("PER", 9),
            body("DTM", 6),
            body("N1", 6),
            body("N2", 2),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            body("POC", POC_ELEMENTS),
            body("CTT", 7),
        ],
    ),
    (
        // 865 Purchase Order Change Acknowledgment: the same line item change segment,
        // acknowledged.
        "865",
        &[
            body("CUR", CUR_ELEMENTS),
            body("REF", 4),
            body("PER", 9),
            body("DTM", 6),
            body("N1", 6),
            body("N2", 2),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            body("POC", POC_ELEMENTS),
            body("CTT", 7),
        ],
    ),
    (
        // 810 Invoice: the baseline item data segment and the total monetary value summary.
        "810",
        &[
            body("CUR", CUR_ELEMENTS),
            body("REF", 4),
            body("PER", 9),
            body("DTM", 6),
            body("N1", 6),
            body("N2", 2),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            body("IT1", 25),
            body("PID", 9),
            body("TDS", 4),
            body("CTT", 7),
        ],
    ),
    (
        // 856 Ship Notice/Manifest: the hierarchical level segment and the item it carries.
        "856",
        &[
            body("DTM", 6),
            body("REF", 4),
            body("HL", 4),
            body("LIN", 31),
            body("N1", 6),
            body("N2", 2),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            body("CTT", 7),
        ],
    ),
    (
        // 846 Inventory Inquiry/Advice: the item identification segment.
        "846",
        &[
            body("REF", 4),
            body("DTM", 6),
            body("N1", 6),
            body("N2", 2),
            body("N3", 2),
            body("N4", N4_ELEMENTS),
            body("LIN", 31),
            body("CTT", 7),
        ],
    ),
    (
        // 997 Functional Acknowledgment: the transaction set response header and the
        // functional group response trailer.
        "997",
        &[body("AK2", 3), body("AK9", 9)],
    ),
    (
        // 999 Implementation Acknowledgment: the same pair.
        "999",
        &[body("AK2", 3), body("AK9", 9)],
    ),
];

/// Every segment of the body of `transaction_set_code`, in the order the example interchange
/// of that transaction set writes them: the beginning segment, then the segments
/// [`BODY_SEGMENTS`] holds for it.
fn transaction_set_segments(transaction_set_code: &str, release: u32) -> Vec<BodySegment> {
    let mut segments: Vec<BodySegment> = beginning_segment(transaction_set_code)
        .map(|segment| vec![body(segment.id, segment.elements.len())])
        .unwrap_or_default();
    if let Some((_, following)) = BODY_SEGMENTS
        .iter()
        .find(|(code, _)| *code == transaction_set_code)
    {
        segments.extend(following.iter().map(|segment| body(segment.id, segment.elements)));
    }
    // Each count raised to the one the REQUESTED release's segment directory gives, for the
    // segments a later release grew ([`release_elements`]).
    segments
        .iter()
        .map(|segment| body(segment.id, release_elements(segment, release)))
        .collect()
}

/// The value a starter template carries wherever the caller must supply the content.
fn placeholder() -> Node {
    Node::Text(PLACEHOLDER.to_string())
}

/// One segment INSIDE the transaction — the transaction set's own body, which the X12
/// schema of that transaction set defines — as the object a `segments` list holds.
///
/// It carries one placeholder per element, keyed by segment id and position alone
/// (`BEG_01`) rather than by element name the way an envelope segment's elements are: the
/// segment is NAMED by each of its element keys, so an object that carries the elements
/// carries the segment, and that is the only member a generated template writes here.
fn body_segment(segment: &BodySegment) -> Node {
    Node::Map(body_segment_members(segment))
}

/// The members of one segment inside the transaction: one placeholder per element position
/// of that segment's X12 table, keyed by segment id and position (see [`body_segment`],
/// which is this list as a map).
fn body_segment_members(segment: &BodySegment) -> Vec<(String, Node)> {
    (1..=segment.elements)
        .map(|position| (body_element_key(segment.id, position), placeholder()))
        .collect()
}

/// The `segments` list of a transaction's body: the segments of the requested transaction
/// set's example interchange ([`transaction_set_segments`]), grouped the way this service's
/// X12 READER groups the body of a PARSED document of that transaction set
/// (`super::test_parsing::transaction_body_member`).
///
/// A transaction set whose detail table repeats (`super::test_parsing::detail_loop_segment`)
/// carries that table as ONE entry of the list, where the segment that opens it sits, keyed
/// `super::test_parsing::detail_loop_key` and holding one object per OCCURRENCE the example
/// writes — one, since a mapping written against the template writes the expression each
/// repetition of that segment is evaluated with. An occurrence carries its opening
/// segment's elements and, in its own
/// `segments` list, the segments that follow it up to the first segment of the transaction
/// set's summary table (`super::test_parsing::SUMMARY_SEGMENTS`), which ends the detail table
/// and is reported beside the loop. A transaction set whose detail loop this emulator does
/// not carry, or whose example writes no occurrence of that loop's opening segment, is
/// reported flat, in the order the example writes it.
///
/// This is what makes the template describe the document it maps: a mapping written against
/// it is evaluated into a document the reader's own output is compared with, so a path the
/// template offers that the parsed document does not have would resolve to nothing.
fn transaction_body(transaction_set_code: &str, release: u32) -> Vec<Node> {
    let segments = transaction_set_segments(transaction_set_code, release);
    let Some(opening) = detail_loop_segment(transaction_set_code) else {
        return segments.iter().map(body_segment).collect();
    };

    // One entry per segment outside the loop, plus one for the loop itself where the
    // opening segment sits; the summary table closes the loop. The walk is the reader's
    // own (`super::test_parsing::transaction_body_member`), over a TABLE's segments rather
    // than over a parsed document's, so the two cannot group one transaction set
    // differently.
    let mut items: Vec<Node> = Vec::new();
    let mut occurrences: Vec<(&BodySegment, Vec<&BodySegment>)> = Vec::new();
    let mut loop_at: Option<usize> = None;
    let mut in_summary = false;
    for segment in &segments {
        in_summary = in_summary || SUMMARY_SEGMENTS.contains(&segment.id);
        if !in_summary && segment.id == opening {
            if loop_at.is_none() {
                loop_at = Some(items.len());
                items.push(Node::Map(Vec::new()));
            }
            occurrences.push((segment, Vec::new()));
            continue;
        }
        match occurrences.last_mut().filter(|_| !in_summary) {
            Some((_, inside)) => inside.push(segment),
            None => items.push(body_segment(segment)),
        }
    }
    // The loop's own entry, written into the slot its opening segment reserved.
    if let Some(slot) = loop_at.and_then(|at| items.get_mut(at)) {
        *slot = Node::Map(vec![(
            detail_loop_key(opening),
            Node::List {
                item: SEGMENT_ITEM.to_string(),
                items: occurrences
                    .iter()
                    .map(|(segment, inside)| occurrence_node(segment, inside))
                    .collect(),
            },
        )]);
    }
    items
}

/// One occurrence of a detail loop: the opening segment's own elements, and the segments
/// that follow it inside that occurrence as its own `segments` list.
fn occurrence_node(segment: &BodySegment, inside: &[&BodySegment]) -> Node {
    let mut members = body_segment_members(segment);
    if !inside.is_empty() {
        members.push((
            SEGMENTS_KEY.to_string(),
            Node::List {
                item: SEGMENT_ITEM.to_string(),
                items: inside.iter().map(|child| body_segment(child)).collect(),
            },
        ));
    }
    Node::Map(members)
}

/// The interchange control header (ISA) as a template carries it: its fifteen DATA
/// elements, each one the value the X12 standard, the request or the worked example
/// envelope fixes for it ([`isa_element_value`]) — a generated template describes a
/// COMPLETE interchange, so no element of the envelope is left to the caller to discover.
///
/// ISA16 is left out: it declares the component element SEPARATOR the interchange is written
/// with, a delimiter of the file rather than data in it, so a template that asked the caller
/// for an expression there would describe a document whose ISA16 is not a delimiter at all
/// — which this service's X12 writer refuses (`super::test_conversion`).
fn isa_elements(release: u32, version_release_industry_code: &str) -> Vec<(String, Node)> {
    let names = isa_element_names(release);
    // Every element but the component element separator, taken out BY NAME rather than by
    // position, so a reader whose element list changes still has its data elements written
    // and this still omits the one delimiter. It is the LAST element of the header, so the
    // positions of the ones kept are the positions they are keyed by.
    let data_elements: Vec<&str> = names
        .into_iter()
        .filter(|name| *name != COMPONENT_SEPARATOR_ELEMENT)
        .collect();
    data_elements
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let position = index + 1;
            let element = match isa_element_value(position, name, version_release_industry_code) {
                Some(value) => Node::Text(value),
                None => placeholder(),
            };
            (element_key("ISA", position, name), element)
        })
        .collect()
}

/// The value of the interchange header element at `position`, or `None` for the one element
/// that declares a DELIMITER rather than carrying data (the repetition separator ISA11 takes
/// from release 4020 on, which is left to the writer the way ISA16 is).
///
/// Source: the ASC X12 interchange control header. Each element is written at the form and
/// the fixed width the standard gives it: the qualifier that says no authorization or
/// security information is present and the blank information element that goes with it, the
/// mutually defined interchange id qualifier and the trading-party ids of the example
/// interchange at their fifteen-character width, that interchange's date (`YYMMDD`) and time
/// (`HHMM`), the control standards identifier, the interchange control version number the
/// requested release names, the nine-digit interchange control number, whether an
/// acknowledgment is asked for, and whether the interchange is a production one.
fn isa_element_value(position: usize, name: &str, version_code: &str) -> Option<String> {
    match position {
        1 | 3 => Some(NO_INFORMATION_QUALIFIER.to_string()),
        // ISA02 and ISA04 are the authorization and security information themselves: ISA01
        // and ISA03 say none is present, so each is blank at its own fixed width.
        2 | 4 => Some(fixed_width("", INFORMATION_CHARS)),
        5 | 7 => Some(MUTUALLY_DEFINED_QUALIFIER.to_string()),
        6 => Some(fixed_width(EXAMPLE_SENDER_ID, PARTY_ID_CHARS)),
        8 => Some(fixed_width(EXAMPLE_RECEIVER_ID, PARTY_ID_CHARS)),
        // ISA09 is the interchange date without its century; GS04 carries the same date with
        // it ([`gs_element_value`]).
        9 => Some(EXAMPLE_DATE[CENTURY_CHARS..].to_string()),
        10 => Some(EXAMPLE_TIME.to_string()),
        // ISA11 is the control standards identifier up to the release where the repetition
        // separator takes its position; a separator is a delimiter of the file, so from
        // that release on the element is left to the writer the way ISA16 is.
        11 if name == ISA11_PRE_4020 => Some(INTERCHANGE_CONTROL_STANDARDS_ID.to_string()),
        // The interchange control version number: the five-digit form of the version X12
        // carries in GS08 (`004010` → `00401`).
        12 => Some(
            version_code
                .chars()
                .take(INTERCHANGE_VERSION_CHARS)
                .collect(),
        ),
        13 => Some(control_number(
            EXAMPLE_INTERCHANGE_CONTROL_NUMBER,
            INTERCHANGE_CONTROL_NUMBER_CHARS,
        )),
        14 => Some(NO_ACKNOWLEDGMENT_REQUESTED.to_string()),
        15 => Some(PRODUCTION_TEST_INDICATOR.to_string()),
        _ => None,
    }
}

/// `value` at the fixed width X12 gives an element, padded with the trailing SPACES a
/// fixed-width X12 element carries — which belong to the value, as this service's X12 reader
/// records (`super::test_parsing`). A value already that wide, or wider, is written as it is.
fn fixed_width(value: &str, chars: usize) -> String {
    format!("{value:<chars$}")
}

/// A control number at the fixed width X12 gives the element that carries it: the number,
/// zero-padded on the left.
fn control_number(value: u32, chars: usize) -> String {
    format!("{value:0chars$}")
}

/// ISA01 and ISA03, the qualifiers of the interchange header: `00`, no authorization and no
/// security information is present — so the information elements themselves (ISA02 and
/// ISA04) are blank at their fixed width.
const NO_INFORMATION_QUALIFIER: &str = "00";

/// The fixed width X12 gives the authorization information (ISA02) and the security
/// information (ISA04): ten characters, blank when the qualifier beside each says no
/// information is present.
const INFORMATION_CHARS: usize = 10;

/// ISA05 and ISA07, the interchange id qualifiers of the example envelope: `ZZ`, mutually
/// defined — the qualifier trading parties use for ids they agreed between themselves,
/// which is what the ids of a generated example interchange are.
const MUTUALLY_DEFINED_QUALIFIER: &str = "ZZ";

/// The fixed width X12 gives the interchange sender id (ISA06) and the interchange receiver
/// id (ISA08): fifteen characters, the id padded with trailing spaces.
const PARTY_ID_CHARS: usize = 15;

/// The interchange sender id (ISA06) of the example interchange a generated template
/// describes, before it is padded to [`PARTY_ID_CHARS`].
const EXAMPLE_SENDER_ID: &str = "04000";

/// The interchange receiver id (ISA08) of that same example interchange.
const EXAMPLE_RECEIVER_ID: &str = "58401";

/// The application sender code (GS02) of the example interchange's functional group.
const EXAMPLE_APPLICATION_SENDER_CODE: &str = "11111";

/// The application receiver code (GS03) of that functional group.
const EXAMPLE_APPLICATION_RECEIVER_CODE: &str = "22222";

/// The date the example interchange is stamped with, in the `CCYYMMDD` form GS04 carries it
/// in; ISA09 carries the same date in the `YYMMDD` form, without its century.
///
/// A date of the TEMPLATE, not of the call: the template is a function of the request, so two
/// identical requests answer with the identical template and nothing in it moves with the
/// clock.
const EXAMPLE_DATE: &str = "20090122";

/// How many characters of [`EXAMPLE_DATE`] are the century, the part the `YYMMDD` form of a
/// date drops.
const CENTURY_CHARS: usize = 2;

/// The time the example interchange is stamped with, in the `HHMM` form ISA10 and GS05 carry
/// it in.
const EXAMPLE_TIME: &str = "0519";

/// ISA11, the interchange control standards identifier: `U`, the U.S. EDI community of ASC
/// X12, TDCC and UCS.
const INTERCHANGE_CONTROL_STANDARDS_ID: &str = "U";

/// How many characters of the version/release code ISA12, the interchange control version
/// number, carries.
const INTERCHANGE_VERSION_CHARS: usize = 5;

/// ISA14: no interchange acknowledgment is requested for the interchange a template
/// describes.
const NO_ACKNOWLEDGMENT_REQUESTED: &str = "0";

/// ISA15: the interchange a template describes is a production one, not a test.
const PRODUCTION_TEST_INDICATOR: &str = "P";

/// ISA13, the interchange control number of the ONE interchange a template describes.
const EXAMPLE_INTERCHANGE_CONTROL_NUMBER: u32 = 15_712;

/// The fixed width X12 gives the interchange control number (ISA13): nine digits.
const INTERCHANGE_CONTROL_NUMBER_CHARS: usize = 9;

/// GS06, the group control number of the ONE functional group a template describes, and
/// ST02, the control number of the ONE transaction set inside it: the first of each.
const FIRST_CONTROL_NUMBER: u32 = 1;

/// The width a generated template writes the group control number (GS06) and the transaction
/// set control number (ST02) at: six digits.
const CONTROL_NUMBER_CHARS: usize = 6;

/// The name the X12 reader gives ISA16, the element that declares the component element
/// separator the interchange is written with — the one element of the interchange header a
/// template leaves out ([`isa_elements`]).
const COMPONENT_SEPARATOR_ELEMENT: &str = "ComponentSeparator";

/// The functional group header (GS): GS01 is the functional identifier code of the group the
/// requested transaction set is sent in ([`FUNCTIONAL_IDENTIFIER_CODES`]), GS06 the group's
/// control number at its six-digit width, GS07 the fixed [`X12_RESPONSIBLE_AGENCY_CODE`] and
/// GS08 the version/release/industry identifier code the request determines; the application
/// sender and receiver codes and the group's date and time are the example envelope's.
fn gs_elements(
    transaction_set_code: &str,
    version_release_industry_code: &str,
) -> Vec<(String, Node)> {
    GS_ELEMENTS
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let position = index + 1;
            let element = match gs_element_value(
                position,
                transaction_set_code,
                version_release_industry_code,
            ) {
                Some(value) => Node::Text(value),
                None => placeholder(),
            };
            (element_key("GS", position, name), element)
        })
        .collect()
}

/// The value of the functional group header element at `position`, or `None` for an element
/// this emulator has no value for (GS01, when the requested transaction set belongs to no
/// functional group it knows).
fn gs_element_value(
    position: usize,
    transaction_set_code: &str,
    version_release_industry_code: &str,
) -> Option<String> {
    match position {
        1 => functional_identifier_code(transaction_set_code).map(str::to_string),
        2 => Some(EXAMPLE_APPLICATION_SENDER_CODE.to_string()),
        3 => Some(EXAMPLE_APPLICATION_RECEIVER_CODE.to_string()),
        // GS04 carries the example interchange's date with its century, GS05 its time.
        4 => Some(EXAMPLE_DATE.to_string()),
        5 => Some(EXAMPLE_TIME.to_string()),
        6 => Some(control_number(FIRST_CONTROL_NUMBER, CONTROL_NUMBER_CHARS)),
        7 => Some(X12_RESPONSIBLE_AGENCY_CODE.to_string()),
        8 => Some(version_release_industry_code.to_string()),
        _ => None,
    }
}

/// The functional identifier code (GS01) of the group each X12 transaction set is sent in,
/// by the transaction set code the request names.
///
/// Source: the ASC X12 code list of the functional identifier code element, which assigns
/// each transaction set to its functional group. A transaction set that is not listed leaves
/// GS01 a placeholder, because this emulator has no group for it.
const FUNCTIONAL_IDENTIFIER_CODES: &[(&str, &str)] = &[
    ("204", "SM"),
    ("210", "IM"),
    ("214", "QM"),
    ("270", "HS"),
    ("271", "HB"),
    ("276", "HR"),
    ("277", "HN"),
    ("278", "HI"),
    ("810", "IN"),
    ("820", "RA"),
    ("824", "AG"),
    ("830", "PS"),
    ("832", "SC"),
    ("834", "BE"),
    ("835", "HP"),
    ("837", "HC"),
    ("840", "RQ"),
    ("843", "RR"),
    ("846", "IB"),
    ("850", "PO"),
    ("852", "PD"),
    ("855", "PR"),
    ("856", "SH"),
    ("860", "PC"),
    ("861", "RC"),
    ("862", "SS"),
    ("864", "TX"),
    ("865", "PA"),
    ("867", "PT"),
    ("869", "RS"),
    ("870", "RS"),
    ("940", "OW"),
    ("945", "SW"),
    ("997", "FA"),
    ("999", "FA"),
];

/// The functional identifier code [`FUNCTIONAL_IDENTIFIER_CODES`] holds for
/// `transaction_set_code`, if any.
fn functional_identifier_code(transaction_set_code: &str) -> Option<&'static str> {
    FUNCTIONAL_IDENTIFIER_CODES
        .iter()
        .find(|(code, _)| *code == transaction_set_code)
        .map(|(_, functional_identifier)| *functional_identifier)
}

/// The transaction set header (ST): ST01 is the transaction set code the request names,
/// ST02 the control number of the one transaction set the template describes, and ST03 —
/// the implementation convention reference, an optional element — is present only when the
/// requested transaction set names an implementation guide.
fn st_elements(
    transaction_set_code: &str,
    implementation_convention: Option<&str>,
) -> Vec<(String, Node)> {
    let mut members = vec![
        (
            element_key("ST", 1, ST_ELEMENTS[0]),
            Node::Text(transaction_set_code.to_string()),
        ),
        (
            element_key("ST", 2, ST_ELEMENTS[1]),
            Node::Text(control_number(FIRST_CONTROL_NUMBER, CONTROL_NUMBER_CHARS)),
        ),
    ];
    if let Some(convention) = implementation_convention {
        members.push((
            element_key("ST", 3, ST_ELEMENTS[2]),
            Node::Text(convention.to_string()),
        ));
    }
    members
}

/// The starter template's document tree: one interchange, holding one functional group,
/// holding one transaction, in the X12 envelope the requested transaction set and version
/// determine.
///
/// The transaction's body — the segments between ST and SE, which differ with every
/// transaction set — sits in its `segments` list, one entry per segment of the requested
/// transaction set's X12 table, with that table's detail loop grouped the way the reader
/// groups the parsed document ([`transaction_body`]); the segments after those are
/// what the caller adds to the template. The envelope is COMPLETE — each of its elements
/// carries the value the X12 standard, the request or the example interchange fixes for it,
/// at that element's own form and fixed width — and the placeholder sits at every element
/// of a body segment, the fields a mapping supplies.
///
/// No envelope TRAILER is written: IEA, GE and SE carry the count of what the envelope
/// encloses and the echo of its control number, which the EDI writer derives from the
/// document itself (`super::test_conversion`), so they are not fields a mapping supplies.
fn starter_document(
    transaction_set_code: &str,
    implementation_convention: Option<&str>,
    release: u32,
    version_release_industry_code: &str,
) -> Node {
    let mut transaction = st_elements(transaction_set_code, implementation_convention);
    let body = transaction_body(transaction_set_code, release);
    if !body.is_empty() {
        transaction.push((
            SEGMENTS_KEY.to_string(),
            Node::List {
                item: SEGMENT_ITEM.to_string(),
                items: body,
            },
        ));
    }

    let mut functional_group = gs_elements(transaction_set_code, version_release_industry_code);
    functional_group.push((
        TRANSACTIONS_KEY.to_string(),
        Node::List {
            item: TRANSACTION_ITEM.to_string(),
            items: vec![Node::Map(transaction)],
        },
    ));

    let mut interchange = isa_elements(release, version_release_industry_code);
    interchange.push((
        FUNCTIONAL_GROUPS_KEY.to_string(),
        Node::List {
            item: FUNCTIONAL_GROUP_ITEM.to_string(),
            items: vec![Node::Map(functional_group)],
        },
    ));

    Node::Map(vec![(
        INTERCHANGES_KEY.to_string(),
        Node::List {
            item: INTERCHANGE_ITEM.to_string(),
            items: vec![Node::Map(interchange)],
        },
    )])
}

/// The `JSONATA` rendering: the document tree as a JSON document, whose values the caller
/// replaces with JSONata expressions.
///
/// The document's SHAPE is the one `TestParsing` answers a parsed document with, over its
/// own copy of the tree — so a template and the document it maps are written in the same
/// shape — and its LAYOUT is the one the generated template is recorded with: two-space
/// indentation, a space on both sides of each member's colon, and an array on the line it
/// opens on ([`crate::state::documents::to_document_text`]).
fn render_json(document: &Node) -> Result<String, String> {
    crate::state::documents::to_document_text(document)
}

/// The `XSLT` rendering: an XSLT 1.0 stylesheet whose single template emits the same
/// document tree, so the two mapping types describe the SAME X12 envelope.
fn xslt_template(
    document: &Node,
    transaction_set_code: &str,
    version_release_industry_code: &str,
) -> Result<String, CreateStarterMappingTemplateError> {
    use ::quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};

    let Node::Map(roots) = document else {
        return Err(render_failed("the template document is not a map"));
    };

    let mut writer = ::quick_xml::Writer::new_with_indent(Vec::new(), b' ', 2);
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(render_failed)?;
    let mut stylesheet = BytesStart::new("xsl:stylesheet");
    stylesheet.push_attribute(("version", XSL_VERSION));
    stylesheet.push_attribute(("xmlns:xsl", XSL_NAMESPACE));
    writer
        .write_event(Event::Start(stylesheet))
        .map_err(render_failed)?;
    let mut output = BytesStart::new("xsl:output");
    output.push_attribute(("method", "xml"));
    output.push_attribute(("indent", "yes"));
    writer
        .write_event(Event::Empty(output))
        .map_err(render_failed)?;
    writer
        .write_event(Event::Comment(BytesText::new(&format!(
            "starter mapping template for X12 transaction set {transaction_set_code}, \
             version {version_release_industry_code}"
        ))))
        .map_err(render_failed)?;
    let mut template = BytesStart::new("xsl:template");
    template.push_attribute(("match", "/"));
    writer
        .write_event(Event::Start(template))
        .map_err(render_failed)?;
    for (key, child) in roots {
        write_xml_node(&mut writer, key, child).map_err(render_failed)?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("xsl:template")))
        .map_err(render_failed)?;
    writer
        .write_event(Event::End(BytesEnd::new("xsl:stylesheet")))
        .map_err(render_failed)?;
    String::from_utf8(writer.into_inner()).map_err(render_failed)
}

/// One node of the document tree, as an XML element named `name`.
fn write_xml_node(
    writer: &mut ::quick_xml::Writer<Vec<u8>>,
    name: &str,
    node: &Node,
) -> Result<(), String> {
    use ::quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};

    let failed = |error: ::std::io::Error| error.to_string();
    match node {
        Node::Text(text) => {
            writer
                .write_event(Event::Start(BytesStart::new(name)))
                .map_err(failed)?;
            writer
                .write_event(Event::Text(BytesText::new(text)))
                .map_err(failed)?;
            writer
                .write_event(Event::End(BytesEnd::new(name)))
                .map_err(failed)?;
        }
        Node::Map(members) if members.is_empty() => {
            writer
                .write_event(Event::Empty(BytesStart::new(name)))
                .map_err(failed)?;
        }
        Node::Map(members) => {
            writer
                .write_event(Event::Start(BytesStart::new(name)))
                .map_err(failed)?;
            for (key, child) in members {
                write_xml_node(writer, key, child)?;
            }
            writer
                .write_event(Event::End(BytesEnd::new(name)))
                .map_err(failed)?;
        }
        Node::List { item, items } => {
            writer
                .write_event(Event::Start(BytesStart::new(name)))
                .map_err(failed)?;
            for child in items {
                write_xml_node(writer, item, child)?;
            }
            writer
                .write_event(Event::End(BytesEnd::new(name)))
                .map_err(failed)?;
        }
    }
    Ok(())
}

/// The X12 reader's parsed document ([`super::test_parsing::parse_x12`]), which a sample is
/// read as.
use super::test_parsing::Node as Parsed;

/// The nested levels a starter template's envelope takes, outermost first: an interchange
/// holds functional groups, a functional group holds transactions.
///
/// One envelope segment's elements sit at each level (ISA, GS, ST), so this is also the path
/// [`fill_from_sample`] walks a sample down alongside the document it fills; the transaction
/// the path ends at is where the transaction set's own body sits.
const ENVELOPE_LEVELS: &[&str] = &[INTERCHANGES_KEY, FUNCTIONAL_GROUPS_KEY, TRANSACTIONS_KEY];

/// The element a document key names, without the element's NAME: the segment id and the
/// two-digit position (`ISA_01_AuthorizationQualifier` → `ISA_01`).
///
/// That pair is the element's identity in the X12 standard, while the name is the reading of
/// it at one release (ISA11 is the control standards identifier below release 4020 and the
/// repetition separator from it), so comparing keys by it finds a sample's value for the
/// element a template asks about however either was written.
fn element_position(key: &str) -> &str {
    let Some(after_segment) = key.find('_').map(|segment| segment + 1) else {
        return key;
    };
    match key[after_segment..].find('_') {
        Some(offset) => &key[..after_segment + offset],
        None => key,
    }
}

/// The value the parsed sample carries for the element `key` names, among the members of the
/// envelope level it was read at, or `None` when the sample carries no value there.
fn sampled_element<'a>(members: &'a [(String, Parsed)], key: &str) -> Option<&'a str> {
    let wanted = element_position(key);
    members.iter().find_map(|(member, child)| match child {
        Parsed::Text(value) if element_position(member) == wanted => Some(value.as_str()),
        _ => None,
    })
}

/// The sample's FIRST repetition of the level `key` names — the interchange, functional
/// group or transaction a generated template describes one of.
fn first_repetition<'a>(members: &'a [(String, Parsed)], key: &str) -> Option<&'a Parsed> {
    members.iter().find_map(|(member, child)| match child {
        Parsed::List { items, .. } if member == key => items.first(),
        _ => None,
    })
}

/// Derives a generated starter template from the sample the request named: at each level of
/// `levels` the value the sample carries for the element a key names replaces the one the
/// request determined, or the placeholder, and the level below is read from the sample's
/// first repetition of it.
///
/// The levels are the envelope's ([`ENVELOPE_LEVELS`]), one envelope segment's elements at
/// each, and the path ends at the transaction, where the transaction's own `segments` — the
/// body of the requested transaction set's X12 table — are derived from the body the sample
/// holds inside its own transaction ([`fill_body_from_sample`]). An ENVELOPE element carries
/// the sampled value alone, because the envelope of the document a mapping produces is the
/// one the sample was sent in; a BODY element is a field the caller must still supply an
/// expression for, so it keeps the [`PLACEHOLDER`] token and carries the sampled value behind
/// it ([`sampled_placeholder`]). No envelope TRAILER of the reader's own parsed document
/// reaches a template, and an element the sample left empty stays the value the request
/// determined — the bare token, for a body element.
fn fill_from_sample(document: &mut Node, sample: Option<&Parsed>, levels: &[&str]) {
    let Node::Map(members) = document else {
        return;
    };
    let sampled = match sample {
        Some(Parsed::Map(sampled)) => Some(sampled.as_slice()),
        _ => None,
    };
    if let Some(sampled) = sampled {
        for (key, child) in members.iter_mut() {
            if let Node::Text(value) = child {
                if let Some(carried) = sampled_element(sampled, key) {
                    *value = carried.to_string();
                }
            }
        }
    }

    let Some((level, deeper)) = levels.split_first() else {
        // The end of the envelope path: this is the transaction, so the requested transaction
        // set's table — its own `segments` — is derived from the sample's own body.
        if let Some(sampled) = sampled {
            fill_body_from_sample(members, sampled);
        }
        return;
    };
    let nested = sampled.and_then(|sampled| first_repetition(sampled, level));
    for (key, child) in members.iter_mut() {
        if key.as_str() != *level {
            continue;
        }
        if let Node::List { items, .. } = child {
            for item in items.iter_mut() {
                fill_from_sample(item, nested, deeper);
            }
        }
    }
}

/// The value a template derived from a sample carries at an element position INSIDE the
/// transaction that the sample filled: the [`PLACEHOLDER`] token, a colon and a space, then
/// the value the sample holds at that position.
///
/// A body element is a field the caller must still supply an expression for, so the token it
/// is recognised by is kept whether or not a sample was named; the sampled value is carried
/// behind that token so a caller can recover which value of its own specimen belongs at the
/// position, or show it beside the field it must map. A position the sample did not fill has
/// no value to carry and stays the bare token.
fn sampled_placeholder(value: &str) -> String {
    format!("{PLACEHOLDER}: {value}")
}

/// The `segments` list of one level of a generated template — a transaction, or one
/// occurrence of its detail loop.
fn template_segments(members: &mut [(String, Node)]) -> Option<&mut Vec<Node>> {
    members.iter_mut().find_map(|(key, child)| match child {
        Node::List { items, .. } if key == SEGMENTS_KEY => Some(items),
        _ => None,
    })
}

/// The `segments` list the parsed sample carries at the same level.
fn sampled_segments(members: &[(String, Parsed)]) -> Option<&[Parsed]> {
    members.iter().find_map(|(key, child)| match child {
        Parsed::List { items, .. } if key == SEGMENTS_KEY => Some(items.as_slice()),
        _ => None,
    })
}

/// The X12 segment id a template's body entry carries the elements of: the segment part of
/// its element keys (`BEG_01` → `BEG`), which is what names the segment in a template.
fn template_segment_id(members: &[(String, Node)]) -> Option<&str> {
    members.iter().find_map(|(key, child)| match child {
        Node::Text(_) => key.split('_').next(),
        _ => None,
    })
}

/// The X12 segment id a parsed sample's body entry carries, which the reader states with its
/// own marker.
fn sampled_segment_id(members: &[(String, Parsed)]) -> Option<&str> {
    members.iter().find_map(|(key, child)| match child {
        Parsed::Text(value) if key == SEGMENT_ID_KEY => Some(value.as_str()),
        _ => None,
    })
}

/// The member a body entry carries a DETAIL LOOP under, when that is what the entry is: a
/// loop sits alone in its entry of `segments`, keyed by its opening segment and the loop's
/// position ([`detail_loop_key`]).
fn loop_member(members: &[(String, Node)]) -> Option<&str> {
    members
        .iter()
        .find(|(key, _)| key.ends_with(LOOP_KEY_SUFFIX))
        .map(|(key, _)| key.as_str())
}

/// The occurrences the parsed sample holds for the detail loop keyed `member`, if it holds
/// that loop at all — a sample of another transaction set groups its body under another
/// loop, or under none.
fn sampled_occurrences<'a>(segments: &'a [Parsed], member: &str) -> Option<&'a [Parsed]> {
    segments.iter().find_map(|segment| match segment {
        Parsed::Map(members) => members.iter().find_map(|(key, child)| match child {
            Parsed::List { items, .. } if key == member => Some(items.as_slice()),
            _ => None,
        }),
        _ => None,
    })
}

/// Carries the sample's value into every element of ONE body segment the sample filled,
/// behind the placeholder token ([`sampled_placeholder`]).
///
/// An element the sample left empty, one past the positions it fills and one it holds a
/// COMPOSITE at — a value the reader reports as its components rather than as one text, so
/// the sample holds no single value at that position — keep the bare token.
fn fill_segment_elements(members: &mut [(String, Node)], sampled: &[(String, Parsed)]) {
    for (key, child) in members.iter_mut() {
        if let Node::Text(value) = child {
            if let Some(carried) = sampled_element(sampled, key) {
                *value = sampled_placeholder(carried);
            }
        }
    }
}

/// Derives the transaction's BODY from the sample, `template` and `sampled` being the same
/// level of the two bodies: each segment of the requested transaction set's table is read
/// against the segment of the same X12 id the sample holds at that level, and every element
/// position that segment filled carries the sampled value behind the placeholder token.
///
/// A position the sample left empty, a segment it does not hold and a sample whose
/// transaction set names neither keep the bare token, so the template still offers every
/// element position the REQUESTED transaction set defines rather than only the ones one
/// sample happened to fill.
///
/// The detail loop is walked the same way, occurrence against occurrence, so a position
/// inside the table's repeating segment is derived like one beside it; a template names ONE
/// occurrence of the loop, so the sample's first is the one it is derived from, and a sample
/// that repeats a segment beside the loop is read for its first occurrence of it for the
/// same reason. Both bodies are grouped by the same walk ([`transaction_body`] and
/// `super::test_parsing::transaction_body_member`), which is what makes the two levels line
/// up.
///
/// A segment OUTSIDE the loop is paired by its X12 id alone, which is an identity because an
/// example interchange's body ([`BODY_SEGMENTS`]) names each id once outside its detail
/// loop; a body that ever named one twice would derive both positions from the sample's
/// first segment of that id, so a second position of an id belongs inside the loop's
/// occurrence, where the walk pairs by occurrence.
fn fill_body_from_sample(template: &mut [(String, Node)], sampled: &[(String, Parsed)]) {
    let Some(sampled_items) = sampled_segments(sampled) else {
        return;
    };
    let Some(items) = template_segments(template) else {
        return;
    };
    for item in items.iter_mut() {
        let Node::Map(entry) = item else {
            continue;
        };
        match loop_member(entry).map(str::to_string) {
            Some(member) => {
                let Some(occurrences) = sampled_occurrences(sampled_items, &member) else {
                    continue;
                };
                let Some(Node::List { items: described, .. }) = entry
                    .iter_mut()
                    .find(|(key, _)| *key == member)
                    .map(|(_, child)| child)
                else {
                    continue;
                };
                for (index, occurrence) in described.iter_mut().enumerate() {
                    let (Node::Map(occurrence), Some(Parsed::Map(filled))) =
                        (occurrence, occurrences.get(index))
                    else {
                        continue;
                    };
                    fill_segment_elements(occurrence, filled);
                    fill_body_from_sample(occurrence, filled);
                }
            }
            None => {
                let Some(id) = template_segment_id(entry).map(str::to_string) else {
                    continue;
                };
                let Some(Parsed::Map(filled)) = sampled_items.iter().find(|segment| match segment {
                    Parsed::Map(members) => sampled_segment_id(members) == Some(id.as_str()),
                    _ => false,
                }) else {
                    continue;
                };
                fill_segment_elements(entry, filled);
            }
        }
    }
}

/// The modelled refusal for a sample this service could not read, with each failure
/// reported as the error its kind calls for: a location that names no object, or an
/// object this service will not read, is the caller's `ValidationException`; an object
/// that is not there is the `ResourceNotFoundException` the operation models for exactly
/// that case; and an S3 call that failed is this service's `InternalServerException`.
fn sample_unreadable(failure: crate::state::ObjectError) -> CreateStarterMappingTemplateError {
    match &failure {
        crate::state::ObjectError::NotFound(message) => {
            CreateStarterMappingTemplateErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    // The reader's own sentence, unadorned: this service words a missing
                    // object ONE way (`crate::state::s3_object_not_found`), and a prefix
                    // naming the member would make that two wordings for one failure.
                    message: message.clone(),
                },
            )
            .into()
        }
        crate::state::ObjectError::Unreadable(message) => {
            CreateStarterMappingTemplateErrorModeled::InternalServerException(
                InternalServerException {
                    message: message.clone(),
                    retry_after_seconds: None,
                },
            )
            .into()
        }
        crate::state::ObjectError::Incomplete(message)
        | crate::state::ObjectError::Rejected(message) => {
            crate::scaffolded::Scaffolded::validation(message.clone())
        }
    }
}

/// The X12 transaction set the request names, decoded from the modelled
/// `X12TransactionSet` value: every value is `X12_<three-digit transaction set code>`,
/// optionally followed by `_<implementation convention reference>` for the HIPAA
/// implementation guides — `X12_850`, `X12_837_X222`
/// (`smithy_query(query="shape",shape="X12TransactionSet")`).
///
/// The grammar is the secondary guard: the caller checks membership of the crate's
/// `X12_TRANSACTION_SET_VALUES` first, so a value shaped like one of the model's but not
/// declared by it is refused rather than generated for.
fn decode_transaction_set(value: &str) -> Option<(String, Option<String>)> {
    let rest = value.strip_prefix("X12_")?;
    let (code, convention) = match rest.split_once('_') {
        Some((code, convention)) => (code, Some(convention)),
        None => (rest, None),
    };
    if code.len() != 3 || !code.chars().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    if convention.is_some_and(|convention| {
        convention.is_empty()
            || !convention
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
    }) {
        return None;
    }
    Some((code.to_string(), convention.map(str::to_string)))
}

/// The X12 version the request names, decoded from the modelled `X12Version` value: every
/// value is `VERSION_<four-digit release>`, optionally suffixed `_HIPAA` for the
/// HIPAA-constrained release (`smithy_query(query="shape",shape="X12Version")`).
///
/// Answers the release as a number — which fixes the ISA11 element's name — and the
/// six-digit version/release code X12 carries in GS08: the release zero-padded to six
/// digits, so release 4010 is `004010`. As with the transaction set, the caller checks
/// membership of the crate's `X12_VERSION_VALUES` first.
fn decode_version(value: &str) -> Option<(u32, String)> {
    let rest = value.strip_prefix("VERSION_")?;
    let release = rest.strip_suffix("_HIPAA").unwrap_or(rest);
    if release.len() != 4 || !release.chars().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    Some((release.parse().ok()?, format!("00{release}")))
}

/// The `CreateStarterMappingTemplate` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateStarterMappingTemplate<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateStarterMappingTemplate<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateStarterMappingTemplate<Eng>
{
    type Input = CreateStarterMappingTemplateInput;
    type Output = CreateStarterMappingTemplateOutput;
    type Error = CreateStarterMappingTemplateError;

    const NAME: &'static str = "CreateStarterMappingTemplate";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_STARTER_MAPPING_TEMPLATE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_STARTER_MAPPING_TEMPLATE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // No state of this service is touched: this operation mints no resource (its
        // output is one `mappingTemplate` string, and the model gives a template no id and
        // no Get/List/Delete), so the template is a function of the request and of the
        // sample object it names. Writing state here would give a generator a side effect
        // a later caller could observe, which the operation does not have.
        if let Err(denied) =
            crate::state::authorize(&*self.engine, ctx, Self::NAME, crate::state::ANY_RESOURCE)
        {
            return Err(
                CreateStarterMappingTemplateErrorModeled::AccessDeniedException(denied).into(),
            );
        }

        let Some(format) = MappingFormat::decode(&input.mapping_type) else {
            return Err(crate::scaffolded::Scaffolded::validation(format!(
                "mappingType value '{}' is not one of {}",
                input.mapping_type,
                MappingFormat::accepted()
            )));
        };

        // `TemplateDetails` is a union with one member: X12 is the only EDI standard a
        // starter template can be generated for.
        let TemplateDetails::X12(details) = input.template_details;
        let Some(transaction_set) = details.transaction_set else {
            return Err(crate::scaffolded::Scaffolded::validation(
                "templateDetails.x12.transactionSet is required to generate a starter \
                 mapping template",
            ));
        };
        let Some(version) = details.version else {
            return Err(crate::scaffolded::Scaffolded::validation(
                "templateDetails.x12.version is required to generate a starter mapping \
                 template",
            ));
        };
        let Some((transaction_set_code, implementation_convention)) =
            decode_transaction_set(&transaction_set)
                .filter(|_| X12_TRANSACTION_SET_VALUES.contains(&transaction_set.as_str()))
        else {
            return Err(crate::scaffolded::Scaffolded::validation(format!(
                "templateDetails.x12.transactionSet value '{transaction_set}' is not a \
                 modelled X12 transaction set"
            )));
        };
        let Some((release, version_code)) =
            decode_version(&version).filter(|_| X12_VERSION_VALUES.contains(&version.as_str()))
        else {
            return Err(crate::scaffolded::Scaffolded::validation(format!(
                "templateDetails.x12.version value '{version}' is not a modelled X12 version"
            )));
        };

        // GS08, the version/release/industry identifier code: the six-digit X12 version,
        // followed by the implementation convention reference when the requested
        // transaction set names one (`005010X222`).
        let version_release_industry_code = match implementation_convention.as_deref() {
            Some(convention) => format!("{version_code}{convention}"),
            None => version_code,
        };

        // The template is the document the requested transaction set and version determine,
        // whether or not the request names a sample: the segments it carries, the element
        // positions each of them asks for and the placeholder in every field the caller
        // supplies come from that transaction set's X12 table.
        let mut document = starter_document(
            &transaction_set_code,
            implementation_convention.as_deref(),
            release,
            &version_release_industry_code,
        );

        // `outputSampleLocation` derives that document from the sample: "if you provide a
        // sample EDI file with the same structure as the EDI files that you wish to generate,
        // then the service can generate a mapping template". The sample is read through the
        // emulator's own S3 service, parsed as an X12 interchange, and read for the value it
        // holds at each element position ([`fill_from_sample`]): an envelope element carries
        // that value, a body element the placeholder token with that value behind it, and a
        // position the sample did not fill the bare token. `ResourceNotFoundException` is
        // kept for a sample that genuinely cannot be read.
        if let Some(sample) = input.output_sample_location.as_ref() {
            let region = crate::state::request_region(ctx.parts());
            let text =
                crate::state::read_edi_object(ctx.callback(), &region, sample, "outputSampleLocation")
                    .await
                    .map_err(sample_unreadable)?;
            // Parsing a caller-supplied document is synchronous CPU work, so it runs on a
            // blocking thread: the `.await` leaves a cancelled request, a request timeout and
            // graceful shutdown a point to land on while it runs.
            let parsed =
                ::tokio::task::spawn_blocking(move || super::test_parsing::parse_x12(&text))
                    .await
                    .map_err(|error| {
                        CreateStarterMappingTemplateErrorModeled::InternalServerException(
                            InternalServerException {
                                message: format!(
                                    "the sample EDI file could not be parsed: {error}"
                                ),
                                retry_after_seconds: None,
                            },
                        )
                    })?
                    .map_err(|failure| {
                        crate::scaffolded::Scaffolded::validation(format!(
                            "the sample EDI file at outputSampleLocation could not be parsed: \
                             {failure}"
                        ))
                    })?;
            fill_from_sample(&mut document, Some(&parsed), ENVELOPE_LEVELS);
        }
        let mapping_template = match format {
            MappingFormat::Jsonata => render_json(&document).map_err(render_failed)?,
            MappingFormat::Xslt => xslt_template(
                &document,
                &transaction_set_code,
                &version_release_industry_code,
            )?,
        };
        // A template is used with the operations that take a `MappingTemplate`
        // (`len 0..350000`), so one past that bound could not be used at all: a request whose
        // transaction set, or whose sample, describes a larger template than that is refused
        // rather than answered with one.
        if mapping_template.chars().count() > MAX_TEMPLATE_CHARS {
            return Err(crate::scaffolded::Scaffolded::validation(format!(
                "the template this request describes is longer than the \
                 {MAX_TEMPLATE_CHARS} characters a mappingTemplate carries"
            )));
        }

        Ok(CreateStarterMappingTemplateOutput { mapping_template })
    }
}
