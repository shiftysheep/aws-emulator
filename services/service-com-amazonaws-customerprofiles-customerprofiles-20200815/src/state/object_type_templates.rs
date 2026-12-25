// SPDX-License-Identifier: CC0-1.0

//! The profile object type TEMPLATES the service publishes: the catalog
//! `ListProfileObjectTypeTemplates` reports, the definition
//! `GetProfileObjectTypeTemplate` serves for one of them, the settings a
//! `PutProfileObjectType` that names one inherits, and the sentence the operations
//! addressing an unpublished one word their refusal with.
//!
//! A template is "a predefined ProfileObjectType, such as 'Salesforce-Account' or
//! 'Salesforce-Contact'. When a user sends a ProfileObject, using the PutProfileObject
//! API, with an ObjectTypeName that matches one of the TemplateIds, it uses the mappings
//! from the template" (`GetProfileObjectTypeTemplate`). So a template is NOT a resource a
//! caller creates: it is reference data the service publishes the same way for every
//! account and Region, which is why the catalog below is a constant of this crate and no
//! domain holds one. It is also why the mapping an ingest reads a template-backed object
//! type through comes from the template rather than from the stored definition
//! ([`super::StoredObjectType::mapping`]): that definition stores no fields, because
//! `PutProfileObjectType` refuses a request that carries the template AND the members the
//! template supplies.
//!
//! WHAT THE CATALOG IS BUILT FROM. The catalog holds two kinds of template, and the order
//! it publishes them in is the SERVICE's own ([`CATALOG_ORDER`]): a published catalog is
//! reference data, so its membership and its order are the service's rather than this
//! crate's, and neither follows from the identifiers.
//!
//! The STANDARD object types are the ones the service itself defines, one per standard
//! OBJECT the model's `StandardIdentifier` enum names
//! (`smithy_query(query="shape", shape="StandardIdentifier")`) plus the CONTACT of the
//! contact centre, which the enum names no value for, each published under the
//! object's own name with the leading underscore a standard type carries and with NO
//! source application or source object, because it reads none
//! ([`STANDARD_TEMPLATE_CATALOG`]). These are the templates a caller names to create one
//! of the standard types, and the model makes `SourceName` and `SourceObject` optional
//! exactly so a template that reads no source application can be reported without them
//! (`smithy_query(query="shape", shape="ListProfileObjectTypeTemplateItem")`).
//!
//! The CONNECTOR templates are one per (source application, source object) pair this
//! service's own API names:
//!
//! * the applications are the ones the model's connector type declares — "Customer
//!   Profiles supports Salesforce, Zendesk, Marketo, ServiceNow and Amazon S3"
//!   (`smithy_query(query="shape", shape="SourceConnectorProperties")`) — plus the two
//!   whose event types `PutIntegration$ObjectTypeNames` names ("an event type from an
//!   external application such as Segment or Shopify ... SegmentIdentify,
//!   ShopifyCreateCustomers, ShopifyUpdateCustomers, ShopifyCreateDraftOrders,
//!   ShopifyUpdateDraftOrders, ShopifyCreateOrders, and ShopifyUpdatedOrders"), the
//!   contact records of the contact centre the service is part of, the outbound CAMPAIGNS
//!   of that contact centre — one per channel a campaign writes an event on — and the web
//!   analytics whose clickstream is one of the standard objects above, the user directory
//!   the customer signs in through, the CASES that contact centre records for a customer,
//!   and the service's own recommendation of what to do for a profile next;
//! * the objects are the ones the service's PREDEFINED SEARCH KEYS name, each key being
//!   the identifier of one source object: `_ctrContactId`, `_marketoLeadId`,
//!   `_salesforceAccountId`, `_salesforceContactId`, `_salesforceAssetId`,
//!   `_zendeskUserId`, `_zendeskExternalId`, `_zendeskTicketId`, `_serviceNowSystemId`,
//!   `_serviceNowIncidentId`, `_segmentUserId`, `_shopifyCustomerId`, `_shopifyOrderId`
//!   (`SearchProfiles$KeyName`, [`super::PREDEFINED_SEARCH_KEYS`]). Where that list names a
//!   key for the object a template reads, that key is the template's UNIQUE key, so a
//!   profile an ingested object attaches to is afterwards searchable by exactly the key the
//!   API publishes for that source; a template whose object the list names no key for is
//!   keyed by that object's own identifier instead.
//!
//! A connector template's `TemplateId` is its source application and its source object
//! joined by a hyphen, and each half is spelled as its OWN API spells it rather than as
//! prose names it: the application as the service's own connector type writes it —
//! `Salesforce`, `Marketo`, `Zendesk`, `Servicenow`, `S3`
//! (`smithy_query(query="shape", shape="SourceConnectorType")`), so `Servicenow` and not
//! `ServiceNow` — and the object as that application's API names it: `Salesforce-Account`
//! for an application whose objects are named in upper camel case, `Zendesk-users` and
//! `Marketo-leads` for ones whose objects are collections named in lower case, and
//! `Servicenow-sys_user` for one whose objects are database tables named in lower snake
//! case.
//!
//! The FIELD and KEY maps each template carries, and the timestamp format each source
//! writes, are this emulator's own rendering of those pairs: AWS's published template
//! bodies are not in the model and are not recorded here, so each field maps a member of
//! the source object onto the member of the standard profile model that member belongs to
//! — `Source` as "_source.FirstName, where '_source' is a ProfileObjectType of a Zendesk
//! user and 'FirstName' is a field in that ObjectType" and `Target` as
//! "_profile.Address.PostalCode" (`smithy_query(query="shape", shape="ObjectTypeField")`).
//! A recorded `GetProfileObjectTypeTemplate` response is what would replace one of these
//! bodies with the service's own.

use std::collections::HashMap;

use crate::ops::types::{ListProfileObjectTypeTemplateItem, ObjectTypeField, ObjectTypeKey};

/// The prefix a field's `Source` path carries: "_source.FirstName, where '_source' is a
/// ProfileObjectType ... and 'FirstName' is a field in that ObjectType", so a field reads
/// its own name out of the object it came from.
const SOURCE_PREFIX: &str = "_source.";

/// `FieldContentType` for a field holding a person's name — one of the values the model's
/// enum declares (`smithy_query(query="shape", shape="FieldContentType")`), beside
/// [`CONTENT_TYPE_EMAIL_ADDRESS`], [`CONTENT_TYPE_PHONE_NUMBER`] and the
/// [`STRING`](super::CONTENT_TYPE_STRING) and [`NUMBER`](super::CONTENT_TYPE_NUMBER) the
/// rest of this service already names.
const CONTENT_TYPE_NAME: &str = "NAME";

/// `FieldContentType` for a field holding an email address.
const CONTENT_TYPE_EMAIL_ADDRESS: &str = "EMAIL_ADDRESS";

/// `FieldContentType` for a field holding a telephone number.
const CONTENT_TYPE_PHONE_NUMBER: &str = "PHONE_NUMBER";

/// One published template: what the catalog lists it as, the settings a definition built
/// from it inherits, and the mapping an object ingested under it is read through.
#[derive(Debug, Clone)]
pub struct ObjectTypeTemplate {
    /// `TemplateId` — "a unique identifier for the object template".
    pub template_id: String,
    /// `SourceName` — "the name of the source of the object template", or `None` for a
    /// template of one of the service's own STANDARD object types, which reads no other
    /// application's object and so has no source to name.
    pub source_name: Option<String>,
    /// `SourceObject` — "the source of the object template", unset for the same reason as
    /// [`source_name`](ObjectTypeTemplate::source_name).
    pub source_object: Option<String>,
    /// `AllowProfileCreation`: whether an object this template reads may create the
    /// profile it belongs to when none matches.
    pub allow_profile_creation: bool,
    /// `StoreOnly`: whether objects of this type are stored without being mapped onto a
    /// profile. Every published template maps its source's data onto the standard profile
    /// model, so none of them is store-only.
    pub store_only: bool,
    /// `SourceLastUpdatedTimestampFormat` — "the format of your
    /// sourceLastUpdatedTimestamp", as the source application writes it.
    pub source_last_updated_timestamp_format: Option<String>,
    /// `Fields` — "a map of the name and ObjectType field".
    pub fields: HashMap<String, ObjectTypeField>,
    /// `Keys` — "a list of unique keys that can be used to map data to the profile".
    pub keys: HashMap<String, Vec<ObjectTypeKey>>,
}

impl ObjectTypeTemplate {
    /// This template as the CATALOG reports it: `ListProfileObjectTypeTemplateItem` is
    /// "a ProfileObjectTypeTemplate in a list of ProfileObjectTypeTemplates", carrying the
    /// three members that identify one — the rest of a template is served by
    /// `GetProfileObjectTypeTemplate`.
    pub fn listed(&self) -> ListProfileObjectTypeTemplateItem {
        ListProfileObjectTypeTemplateItem {
            template_id: Some(self.template_id.clone()),
            source_name: self.source_name.clone(),
            source_object: self.source_object.clone(),
        }
    }
}

/// The field and key maps one object type is READ through when an object is ingested under
/// it: the definition's own, or the template's for a definition built from one.
#[derive(Debug, Clone, Default)]
pub struct ObjectTypeMapping {
    /// `Fields`: which member of the ingested object maps onto which member of the
    /// standard profile model.
    pub fields: Option<HashMap<String, ObjectTypeField>>,
    /// `Keys`: which fields identify the object and tie it to a profile.
    pub keys: Option<HashMap<String, Vec<ObjectTypeKey>>>,
}

impl super::StoredObjectType {
    /// The mapping an object ingested under this type is read through.
    ///
    /// A definition that names a template STORES no fields or keys — the two are refused
    /// beside a `TemplateId` — and the template is what supplies them: "when a user sends
    /// a ProfileObject ... with an ObjectTypeName that matches one of the TemplateIds, it
    /// uses the mappings from the template". Every other definition is read through the
    /// fields and keys it was given.
    pub fn mapping(&self) -> ObjectTypeMapping {
        match self.template_id.as_deref().and_then(object_type_template) {
            Some(template) => ObjectTypeMapping {
                fields: Some(template.fields),
                keys: Some(template.keys),
            },
            None => ObjectTypeMapping {
                fields: self.fields.clone(),
                keys: self.keys.clone(),
            },
        }
    }
}

/// Every published template, in the SERVICE's catalog order — the order
/// `ListProfileObjectTypeTemplates` walks them in, so a caller that pages the catalog and
/// indexes it positionally reads the same catalog the service publishes.
///
/// The order is the service's own and is neither alphabetical nor derivable from the
/// entries, so it is stated as one list ([`CATALOG_ORDER`]) beside the two tables that
/// define what each entry IS ([`STANDARD_TEMPLATE_CATALOG`] and [`TEMPLATE_CATALOG`]).
pub fn object_type_templates() -> Vec<ObjectTypeTemplate> {
    CATALOG_ORDER
        .iter()
        .filter_map(|template_id| built_published_template(template_id))
        .collect()
}

/// The template the catalog defines under `template_id`, whichever of the two tables
/// defines it, or `None` for an identifier neither does.
///
/// The order and the tables are held to naming exactly the same templates by
/// [`tests::the_published_order_names_every_defined_template_once`], so a `None` here is a
/// broken table rather than a reachable answer.
fn built_published_template(template_id: &str) -> Option<ObjectTypeTemplate> {
    STANDARD_TEMPLATE_CATALOG
        .iter()
        .find(|standard| standard.template_id == template_id)
        .map(built_standard_template)
        .or_else(|| {
            TEMPLATE_CATALOG
                .iter()
                .find(|connector| connector.template_id == template_id)
                .map(built_template)
        })
}

/// Every published template with the pagination cursor of its position in the catalog, in
/// catalog order — what `ListProfileObjectTypeTemplates` pages through.
///
/// The cursor is the POSITION rather than the `TemplateId`, because the catalog is in the
/// service's own order and not in identifier order: comparing two positions as text is what
/// makes one page resume where the previous one stopped.
pub fn object_type_template_catalog() -> Vec<(String, ObjectTypeTemplate)> {
    object_type_templates()
        .into_iter()
        .enumerate()
        .map(|(position, template)| {
            (
                format!("{position:0width$}", width = CATALOG_CURSOR_WIDTH),
                template,
            )
        })
        .collect()
}

/// How many digits a catalog cursor is padded to, so one position never sorts before an
/// earlier one for being shorter.
const CATALOG_CURSOR_WIDTH: usize = 6;

/// The published catalog's ORDER: every template the service publishes, as the catalog
/// walks them.
///
/// The order is the SERVICE's own: it is neither alphabetical nor derivable from the
/// entries, so it is stated here as one list. The standard object types the service
/// defines come first, with the connector template of the web analytics clickstream
/// published beside the standard object that clickstream feeds and the contact of the
/// contact centre closing them; the campaign channels follow; and the connector templates
/// close the catalog, mostly an application's objects together but not always — the
/// contact-record variants are published around the other applications' objects rather
/// than in one run — with the user directory, the contact centre's cases and the service's
/// own recommendation last.
const CATALOG_ORDER: &[&str] = &[
    "_profile",
    "_asset",
    "_case",
    "_order",
    "_device",
    "_webAnalytics",
    "WebAnalytics-Clickstream",
    "_communicationRecord",
    "_airPreference",
    "_hotelPreference",
    "_airBooking",
    "_airSegment",
    "_hotelReservation",
    "_hotelStayRevenue",
    "_loyalty",
    "_loyaltyTransaction",
    "_loyaltyPromotion",
    "_contact",
    "Campaign-Email",
    "Campaign-SMS",
    "Campaign-Telephony",
    "Campaign-WhatsApp",
    "Campaign-WebNotification",
    "Campaign-Orchestration",
    "Campaign-Task",
    "Salesforce-Account",
    "Salesforce-Asset",
    "Salesforce-Contact",
    "Segment-Identify",
    "Zendesk-users",
    "Zendesk-tickets",
    "CTR-AutoAssociateOnly",
    "CTR",
    "Marketo-leads",
    "Servicenow-sys_user",
    "Servicenow-task",
    "Servicenow-incident",
    "CTR-NoInferred",
    "Shopify-Customer",
    "Shopify-DraftOrder",
    "Shopify-Order",
    "Cognito-attributes",
    "Connect-case",
    "Recommendation",
];

/// The template `template_id` names, or `None` for an identifier the service publishes no
/// template for.
pub fn object_type_template(template_id: &str) -> Option<ObjectTypeTemplate> {
    CATALOG_ORDER
        .contains(&template_id)
        .then(|| built_published_template(template_id))
        .flatten()
}

/// Whether `object_type_name` names one of the service's OWN standard object types rather
/// than one a caller defined: a `TemplateId` of [`STANDARD_TEMPLATE_CATALOG`], the set of
/// standard objects the service defines one type per.
///
/// `typeName` admits those names (`@pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$`), so a request can
/// carry one, and the operations that only a CALLER's own object type is meaningful for ask
/// this before they look a name up. A custom type merely spelled with the leading underscore
/// the service writes its own names behind is not one of them: the published set decides,
/// not the spelling.
pub fn is_standard_object_type(object_type_name: &str) -> bool {
    STANDARD_TEMPLATE_CATALOG
        .iter()
        .any(|standard| standard.template_id == object_type_name)
}

/// Every standard object type the service defines, by name, in the order the catalog
/// publishes them — the set [`is_standard_object_type`] answers for.
pub fn standard_object_type_names() -> Vec<&'static str> {
    STANDARD_TEMPLATE_CATALOG
        .iter()
        .map(|standard| standard.template_id)
        .collect()
}

/// The `ResourceNotFoundException` message the template READ words an identifier the
/// service publishes no template for with: the resource kind as the model spells the shape
/// (`ProfileObjectTypeTemplate`), the `TemplateId` the request's URI label carried, and
/// "not found".
pub fn object_type_template_not_found(template_id: &str) -> String {
    format!("ProfileObjectTypeTemplate {template_id} not found.")
}

/// The `BadRequestException` message a request that BUILDS a definition from a template
/// the service publishes none of is refused with: that path reports the absence as an
/// invalid INPUT, so it is worded as the identifier being unrecognised — the resource as
/// the request member spells it (`Template`), the identifier the request carried, and "is
/// not known", with no closing full stop — rather than as the missing-resource sentence
/// the template READ reports it with ([`object_type_template_not_found`]).
pub fn invalid_object_type_template(template_id: &str) -> String {
    format!("Template {template_id} is not known")
}

/// One catalog entry, as the table below states it: the template's identity, the settings a
/// definition built from it inherits, and the field and key maps an object it reads is read
/// through.
struct TemplateSpec {
    /// `TemplateId`, which is the source application and the source object it reads.
    template_id: &'static str,
    /// `SourceName`: the application the object comes from.
    source_name: &'static str,
    /// `SourceObject`: the object of that application the template reads.
    source_object: &'static str,
    /// `AllowProfileCreation`: set for a template whose object IDENTIFIES a person, so an
    /// object that matches no profile has a profile to create; unset for one that records
    /// an activity, an order or an asset, which attaches to a profile already held.
    allow_profile_creation: bool,
    /// `SourceLastUpdatedTimestampFormat`: the format the source application writes its
    /// own last-updated timestamp in, as a `SimpleDateFormat` pattern.
    timestamp_format: &'static str,
    /// The template's `Fields`: the field's name in the source object, the member of the
    /// standard profile model it maps onto (the part after `_profile.`), and its
    /// `ContentType`.
    fields: &'static [(&'static str, &'static str, &'static str)],
    /// The template's `Keys`: the key's name, its `StandardIdentifiers`, and the fields it
    /// reads its values out of.
    keys: &'static [(&'static str, &'static [&'static str], &'static [&'static str])],
}

/// One catalog entry as a template.
fn built_template(spec: &TemplateSpec) -> ObjectTypeTemplate {
    ObjectTypeTemplate {
        template_id: spec.template_id.to_string(),
        source_name: Some(spec.source_name.to_string()),
        source_object: Some(spec.source_object.to_string()),
        allow_profile_creation: spec.allow_profile_creation,
        store_only: false,
        source_last_updated_timestamp_format: Some(spec.timestamp_format.to_string()),
        fields: spec
            .fields
            .iter()
            .map(|(field_name, member, content_type)| {
                (
                    (*field_name).to_string(),
                    ObjectTypeField {
                        source: Some(format!("{SOURCE_PREFIX}{field_name}")),
                        target: Some(format!("{}{member}", super::PROFILE_TARGET_PREFIX)),
                        content_type: Some((*content_type).to_string()),
                    },
                )
            })
            .collect(),
        keys: spec
            .keys
            .iter()
            .map(|(key_name, identifiers, field_names)| {
                (
                    (*key_name).to_string(),
                    vec![ObjectTypeKey {
                        standard_identifiers: Some(
                            identifiers
                                .iter()
                                .map(|identifier| (*identifier).to_string())
                                .collect(),
                        ),
                        field_names: Some(
                            field_names
                                .iter()
                                .map(|field_name| (*field_name).to_string())
                                .collect(),
                        ),
                    }],
                )
            })
            .collect(),
    }
}

/// One STANDARD object type the service itself defines: a template a caller names to
/// create that standard type, rather than one that reads another application's object.
///
/// The identity of a standard template is all the catalog publishes for it — a built-in
/// carries a `TemplateId` and no `SourceName`/`SourceObject`, because it reads no source
/// application's object. The field and key maps built below are this emulator's own
/// rendering, as they are for the connector templates: each standard object is read by its
/// own identifier, which is also the UNIQUE key of the type.
struct StandardTemplateSpec {
    /// `TemplateId`: the standard object type's own name. The service writes a standard
    /// type with a leading underscore, which is what tells one from a type a caller
    /// defines.
    template_id: &'static str,
    /// The `StandardIdentifier` an object of this type is keyed by beside `UNIQUE` — the
    /// value of the model's own enum that names this object
    /// (`smithy_query(query="shape", shape="StandardIdentifier")`), or `None` for a
    /// standard object the enum names no value for, which is then keyed as `UNIQUE` alone.
    standard_identifier: Option<&'static str>,
}

/// One standard object type as a template: the object's own identifier as its single field,
/// keyed as the key that identifies the object (`UNIQUE`) and as the standard object the
/// model names it by.
fn built_standard_template(spec: &StandardTemplateSpec) -> ObjectTypeTemplate {
    // The object's identifier field, named for the object itself: the template's identifier
    // without the leading underscore the service writes a standard type with, suffixed
    // `Id`. For `_asset`, `_case` and `_order` this is exactly the predefined search key
    // the API publishes for that object (`_assetId`, `_caseId`, `_orderId`,
    // [`super::PREDEFINED_SEARCH_KEYS`]).
    let field_name = format!("{}Id", spec.template_id.trim_start_matches('_'));
    let mut member = field_name.clone();
    member[..1].make_ascii_uppercase();

    ObjectTypeTemplate {
        template_id: spec.template_id.to_string(),
        // A standard object type is the SERVICE's own, so there is no source application
        // and no source object to report for it.
        source_name: None,
        source_object: None,
        // An object that identifies a person has a profile to create when it matches none;
        // every other standard object records something a profile already held did.
        allow_profile_creation: spec.standard_identifier == Some(super::IDENTIFIER_PROFILE),
        store_only: false,
        // The timestamp format is the SOURCE application's own, and a standard object has
        // no source application.
        source_last_updated_timestamp_format: None,
        fields: HashMap::from([(
            field_name.clone(),
            ObjectTypeField {
                source: Some(format!("{SOURCE_PREFIX}{field_name}")),
                target: Some(format!(
                    "{}{}.{member}",
                    super::PROFILE_TARGET_PREFIX,
                    super::ATTRIBUTES_CONTAINER
                )),
                content_type: Some(super::CONTENT_TYPE_STRING.to_string()),
            },
        )]),
        keys: HashMap::from([(
            format!("_{field_name}"),
            vec![ObjectTypeKey {
                standard_identifiers: Some(
                    std::iter::once(super::IDENTIFIER_UNIQUE.to_string())
                        .chain(spec.standard_identifier.map(str::to_string))
                        .collect(),
                ),
                field_names: Some(vec![field_name]),
            }],
        )]),
    }
}

/// The STANDARD object types the service defines, stated in the order the catalog
/// publishes them ([`CATALOG_ORDER`] is what publishes it).
///
/// There is one per standard OBJECT the model's `StandardIdentifier` enum names
/// (`smithy_query(query="shape", shape="StandardIdentifier")`): `PROFILE`, `ASSET`, `CASE`,
/// `ORDER`, `DEVICE`, `WEB_ANALYTICS`, `COMMUNICATION_RECORD`, `AIR_PREFERENCE`,
/// `HOTEL_PREFERENCE`, `AIR_BOOKING`, `AIR_SEGMENT`, `HOTEL_RESERVATION`,
/// `HOTEL_STAY_REVENUE`, `LOYALTY`, `LOYALTY_TRANSACTION` and `LOYALTY_PROMOTION`, plus the
/// CONTACT of the contact centre, which the enum names no value for. The
/// enum's other values — `UNIQUE`, `SECONDARY`, `LOOKUP_ONLY` and `NEW_ONLY` — name the
/// ROLE a key plays rather than an object, so the service defines no object type for them.
///
/// Each `TemplateId` is that object's name as the service writes it: the identifier in
/// lower camel case behind the leading underscore a standard type carries.
const STANDARD_TEMPLATE_CATALOG: &[StandardTemplateSpec] = &[
    StandardTemplateSpec {
        template_id: "_profile",
        standard_identifier: Some(super::IDENTIFIER_PROFILE),
    },
    StandardTemplateSpec {
        template_id: "_asset",
        standard_identifier: Some("ASSET"),
    },
    StandardTemplateSpec {
        template_id: "_case",
        standard_identifier: Some("CASE"),
    },
    StandardTemplateSpec {
        template_id: "_order",
        standard_identifier: Some("ORDER"),
    },
    StandardTemplateSpec {
        template_id: "_device",
        standard_identifier: Some("DEVICE"),
    },
    StandardTemplateSpec {
        template_id: "_webAnalytics",
        standard_identifier: Some("WEB_ANALYTICS"),
    },
    StandardTemplateSpec {
        template_id: "_communicationRecord",
        standard_identifier: Some("COMMUNICATION_RECORD"),
    },
    StandardTemplateSpec {
        template_id: "_airPreference",
        standard_identifier: Some("AIR_PREFERENCE"),
    },
    StandardTemplateSpec {
        template_id: "_hotelPreference",
        standard_identifier: Some("HOTEL_PREFERENCE"),
    },
    StandardTemplateSpec {
        template_id: "_airBooking",
        standard_identifier: Some("AIR_BOOKING"),
    },
    StandardTemplateSpec {
        template_id: "_airSegment",
        standard_identifier: Some("AIR_SEGMENT"),
    },
    StandardTemplateSpec {
        template_id: "_hotelReservation",
        standard_identifier: Some("HOTEL_RESERVATION"),
    },
    StandardTemplateSpec {
        template_id: "_hotelStayRevenue",
        standard_identifier: Some("HOTEL_STAY_REVENUE"),
    },
    StandardTemplateSpec {
        template_id: "_loyalty",
        standard_identifier: Some("LOYALTY"),
    },
    StandardTemplateSpec {
        template_id: "_loyaltyTransaction",
        standard_identifier: Some("LOYALTY_TRANSACTION"),
    },
    StandardTemplateSpec {
        template_id: "_loyaltyPromotion",
        standard_identifier: Some("LOYALTY_PROMOTION"),
    },
    // The contact of the contact centre the service is part of: the object a contact
    // record is summarised as. The model's `StandardIdentifier` enum names no value for
    // it, so an object of this type is keyed as the one that identifies it and nothing
    // else.
    StandardTemplateSpec {
        template_id: "_contact",
        standard_identifier: None,
    },
];

/// The CONNECTOR templates, each reading one source application's object, stated in
/// `TemplateId` order — the order they are PUBLISHED in is [`CATALOG_ORDER`]'s.
///
/// The `_source` member names and the timestamp patterns are each source application's
/// own; the `_profile.` members are the standard profile model's
/// ([`super::apply_profile_target`] is what writes them), and the key names are this
/// service's predefined search keys ([`super::PREDEFINED_SEARCH_KEYS`]), so an object
/// ingested through a template is searchable by the key the API publishes for its source.
const TEMPLATE_CATALOG: &[TemplateSpec] = &[
    // The outbound campaigns of the contact centre: one template per CHANNEL a campaign
    // reaches a customer on, each named for the event the campaign writes on that channel
    // (`Campaign-Email`, `Campaign-SMS`, `Campaign-Telephony`, `Campaign-WhatsApp`,
    // `Campaign-WebNotification` and `Campaign-Orchestration`, the event types the campaign
    // service's own API names). A campaign event records what a campaign did to a profile
    // the domain already holds, so none of them infers a profile, and each is keyed by the
    // contact it was delivered as.
    TemplateSpec {
        template_id: "Campaign-Email",
        source_name: "Campaign",
        source_object: "Email",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "customerEndpoint.Address",
                "EmailAddress",
                CONTENT_TYPE_EMAIL_ADDRESS,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["contactId"]),
            ("_email", &["PROFILE"], &["customerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "Campaign-Orchestration",
        source_name: "Campaign",
        source_object: "Orchestration",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[("_ctrContactId", &["UNIQUE"], &["contactId"])],
    },
    TemplateSpec {
        template_id: "Campaign-SMS",
        source_name: "Campaign",
        source_object: "SMS",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "customerEndpoint.Address",
                "MobilePhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["contactId"]),
            ("_phone", &["PROFILE"], &["customerEndpoint.Address"]),
        ],
    },
    // The TASK a campaign raises for an agent to work through: a campaign event like the
    // channels beside it, except that it reaches the customer through a person rather than
    // an endpoint of the customer's, so it carries no endpoint address to map.
    TemplateSpec {
        template_id: "Campaign-Task",
        source_name: "Campaign",
        source_object: "Task",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[("_ctrContactId", &["UNIQUE"], &["contactId"])],
    },
    TemplateSpec {
        template_id: "Campaign-Telephony",
        source_name: "Campaign",
        source_object: "Telephony",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "customerEndpoint.Address",
                "PhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["contactId"]),
            ("_phone", &["PROFILE"], &["customerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "Campaign-WebNotification",
        source_name: "Campaign",
        source_object: "WebNotification",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "customerEndpoint.Address",
                "Attributes.WebNotificationEndpoint",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[("_ctrContactId", &["UNIQUE"], &["contactId"])],
    },
    TemplateSpec {
        template_id: "Campaign-WhatsApp",
        source_name: "Campaign",
        source_object: "WhatsApp",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "campaignId",
                "Attributes.CampaignId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "contactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "customerEndpoint.Address",
                "MobilePhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["contactId"]),
            ("_phone", &["PROFILE"], &["customerEndpoint.Address"]),
        ],
    },
    // The users of the directory the customer signs in through: the directory's own
    // attribute names, the subject naming one user, and the person's name, email and
    // telephone number as that user holds them. A user IDENTIFIES a person, so a user that
    // matches no profile has one to create.
    TemplateSpec {
        template_id: "Cognito-attributes",
        source_name: "Cognito",
        source_object: "attributes",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss'Z'",
        fields: &[
            (
                "sub",
                "Attributes.CognitoSubject",
                super::CONTENT_TYPE_STRING,
            ),
            ("given_name", "FirstName", CONTENT_TYPE_NAME),
            ("family_name", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone_number", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_cognitoSubject", &["UNIQUE"], &["sub"]),
            ("_email", &["PROFILE"], &["email"]),
        ],
    },
    // The cases the contact centre records for a customer: `_caseId` is the predefined key
    // naming one case, and the customer a case was raised for is the profile it attaches
    // to, so a case that matches no profile infers none.
    TemplateSpec {
        template_id: "Connect-case",
        source_name: "Connect",
        source_object: "case",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss'Z'",
        fields: &[
            ("caseId", "Attributes.CaseId", super::CONTENT_TYPE_STRING),
            ("title", "Attributes.CaseTitle", super::CONTENT_TYPE_STRING),
            ("status", "Attributes.CaseStatus", super::CONTENT_TYPE_STRING),
            (
                "customerId",
                "Attributes.CaseCustomerId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_caseId", &["UNIQUE", "CASE"], &["caseId"]),
            (super::KEY_PROFILE_ID, &["PROFILE"], &["customerId"]),
        ],
    },
    // The contact records of the contact centre: `_ctrContactId` is the predefined key
    // naming one contact, and the customer's endpoint is the number it reached the centre
    // from. The three templates differ only in what a record that matches no profile does:
    // the plain one infers a profile, the auto-associate-only one looks an existing profile
    // up by that endpoint without ever inferring one, and the no-inferred one maps the
    // endpoint onto the profile it is already associated with. The source the service names
    // for all three is the contact trace record itself.
    TemplateSpec {
        template_id: "CTR",
        source_name: "CTR",
        source_object: "CTR",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("ContactId", "Attributes.ContactId", super::CONTENT_TYPE_STRING),
            (
                "CustomerEndpoint.Address",
                "PhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
            (
                "SystemEndpoint.Address",
                "Attributes.SystemEndpoint",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "InitiationMethod",
                "Attributes.InitiationMethod",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["ContactId"]),
            ("_phone", &["PROFILE"], &["CustomerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "CTR-AutoAssociateOnly",
        source_name: "CTR",
        source_object: "CTR",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "ContactId",
                "Attributes.ContactId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "CustomerEndpoint.Address",
                "PhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
            (
                "SystemEndpoint.Address",
                "Attributes.SystemEndpoint",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "InitiationMethod",
                "Attributes.InitiationMethod",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["ContactId"]),
            ("_phone", &["LOOKUP_ONLY"], &["CustomerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "CTR-NoInferred",
        source_name: "CTR",
        source_object: "CTR",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("ContactId", "Attributes.ContactId", super::CONTENT_TYPE_STRING),
            (
                "CustomerEndpoint.Address",
                "PhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
            (
                "SystemEndpoint.Address",
                "Attributes.SystemEndpoint",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "InitiationMethod",
                "Attributes.InitiationMethod",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["ContactId"]),
            ("_phone", &["PROFILE"], &["CustomerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "Marketo-leads",
        source_name: "Marketo",
        source_object: "leads",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss'Z'",
        fields: &[
            ("id", "Attributes.MarketoLeadId", super::CONTENT_TYPE_NUMBER),
            ("firstName", "FirstName", CONTENT_TYPE_NAME),
            ("lastName", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_marketoLeadId", &["UNIQUE"], &["id"]),
            ("_email", &["PROFILE"], &["email"]),
            ("_phone", &["SECONDARY"], &["phone"]),
        ],
    },
    // The service's own recommendation of what to do for a profile next: the source is the
    // service itself, so the template reads the recommendation it produced for a profile the
    // domain already holds rather than another application's object.
    TemplateSpec {
        template_id: "Recommendation",
        source_name: "CustomerProfiles",
        source_object: "Recommendation",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss'Z'",
        fields: &[
            (
                "recommendationId",
                "Attributes.RecommendationId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "recommendationType",
                "Attributes.RecommendationType",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "profileId",
                "Attributes.RecommendationProfileId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_recommendationId", &["UNIQUE"], &["recommendationId"]),
            (super::KEY_PROFILE_ID, &["PROFILE"], &["profileId"]),
        ],
    },
    TemplateSpec {
        template_id: "Salesforce-Account",
        source_name: "Salesforce",
        source_object: "Account",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            ("Id", "AccountNumber", super::CONTENT_TYPE_STRING),
            ("Name", "BusinessName", super::CONTENT_TYPE_STRING),
            ("Phone", "BusinessPhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            (
                "BillingPostalCode",
                "BillingAddress.PostalCode",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[("_salesforceAccountId", &["UNIQUE", "PROFILE"], &["Id"])],
    },
    TemplateSpec {
        template_id: "Salesforce-Asset",
        source_name: "Salesforce",
        source_object: "Asset",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            (
                "Id",
                "Attributes.SalesforceAssetId",
                super::CONTENT_TYPE_STRING,
            ),
            ("Name", "Attributes.AssetName", super::CONTENT_TYPE_STRING),
            (
                "SerialNumber",
                "Attributes.AssetSerialNumber",
                super::CONTENT_TYPE_STRING,
            ),
            ("AccountId", "AccountNumber", super::CONTENT_TYPE_STRING),
        ],
        keys: &[
            ("_salesforceAssetId", &["UNIQUE", "ASSET"], &["Id"]),
            ("_account", &["PROFILE"], &["AccountId"]),
        ],
    },
    TemplateSpec {
        template_id: "Salesforce-Contact",
        source_name: "Salesforce",
        source_object: "Contact",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            (
                "Id",
                "Attributes.SalesforceContactId",
                super::CONTENT_TYPE_STRING,
            ),
            ("FirstName", "FirstName", CONTENT_TYPE_NAME),
            ("LastName", "LastName", CONTENT_TYPE_NAME),
            ("Email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("Phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            ("MobilePhone", "MobilePhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            (
                "MailingPostalCode",
                "MailingAddress.PostalCode",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_salesforceContactId", &["UNIQUE"], &["Id"]),
            ("_email", &["PROFILE"], &["Email"]),
            ("_phone", &["SECONDARY"], &["Phone"]),
        ],
    },
    TemplateSpec {
        template_id: "Segment-Identify",
        source_name: "Segment",
        source_object: "Identify",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            ("userId", "Attributes.SegmentUserId", super::CONTENT_TYPE_STRING),
            ("traits.firstName", "FirstName", CONTENT_TYPE_NAME),
            ("traits.lastName", "LastName", CONTENT_TYPE_NAME),
            ("traits.email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("traits.phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_segmentUserId", &["UNIQUE"], &["userId"]),
            ("_email", &["PROFILE"], &["traits.email"]),
        ],
    },
    // The tables of the service-management application, each named as that application's own
    // database names it: the incident, the task it is one kind of, and the system user a
    // record was opened by or for.
    TemplateSpec {
        template_id: "Servicenow-incident",
        source_name: "Servicenow",
        source_object: "incident",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd HH:mm:ss",
        fields: &[
            (
                "sys_id",
                "Attributes.ServiceNowIncidentId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "number",
                "Attributes.ServiceNowIncidentNumber",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "short_description",
                "Attributes.ServiceNowIncidentDescription",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "caller_id",
                "Attributes.ServiceNowSystemId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_serviceNowIncidentId", &["UNIQUE", "CASE"], &["sys_id"]),
            ("_serviceNowSystemId", &["PROFILE"], &["caller_id"]),
        ],
    },
    TemplateSpec {
        template_id: "Servicenow-sys_user",
        source_name: "Servicenow",
        source_object: "sys_user",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd HH:mm:ss",
        fields: &[
            (
                "sys_id",
                "Attributes.ServiceNowSystemId",
                super::CONTENT_TYPE_STRING,
            ),
            ("first_name", "FirstName", CONTENT_TYPE_NAME),
            ("last_name", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_serviceNowSystemId", &["UNIQUE"], &["sys_id"]),
            ("_email", &["PROFILE"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Servicenow-task",
        source_name: "Servicenow",
        source_object: "task",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd HH:mm:ss",
        fields: &[
            (
                "sys_id",
                "Attributes.ServiceNowTaskId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "number",
                "Attributes.ServiceNowTaskNumber",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "short_description",
                "Attributes.ServiceNowTaskDescription",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "opened_by",
                "Attributes.ServiceNowSystemId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_caseId", &["UNIQUE", "CASE"], &["sys_id"]),
            ("_serviceNowSystemId", &["PROFILE"], &["opened_by"]),
        ],
    },
    TemplateSpec {
        template_id: "Shopify-Customer",
        source_name: "Shopify",
        source_object: "Customer",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ShopifyCustomerId", super::CONTENT_TYPE_NUMBER),
            ("first_name", "FirstName", CONTENT_TYPE_NAME),
            ("last_name", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            (
                "default_address.zip",
                "Address.PostalCode",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_shopifyCustomerId", &["UNIQUE"], &["id"]),
            ("_email", &["PROFILE"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Shopify-DraftOrder",
        source_name: "Shopify",
        source_object: "DraftOrder",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "id",
                "Attributes.ShopifyDraftOrderId",
                super::CONTENT_TYPE_NUMBER,
            ),
            (
                "customer.id",
                "Attributes.ShopifyCustomerId",
                super::CONTENT_TYPE_NUMBER,
            ),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            (
                "total_price",
                "Attributes.ShopifyDraftOrderTotal",
                super::CONTENT_TYPE_NUMBER,
            ),
        ],
        keys: &[
            ("_shopifyOrderId", &["UNIQUE", "ORDER"], &["id"]),
            ("_shopifyCustomerId", &["PROFILE"], &["customer.id"]),
            ("_email", &["SECONDARY"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Shopify-Order",
        source_name: "Shopify",
        source_object: "Order",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ShopifyOrderId", super::CONTENT_TYPE_NUMBER),
            (
                "customer.id",
                "Attributes.ShopifyCustomerId",
                super::CONTENT_TYPE_NUMBER,
            ),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            (
                "total_price",
                "Attributes.ShopifyOrderTotal",
                super::CONTENT_TYPE_NUMBER,
            ),
        ],
        keys: &[
            ("_shopifyOrderId", &["UNIQUE", "ORDER"], &["id"]),
            ("_shopifyCustomerId", &["PROFILE"], &["customer.id"]),
            ("_email", &["SECONDARY"], &["email"]),
        ],
    },
    // The web analytics clickstream: one browsing event of a session the site reported for
    // a profile the domain already holds. The event names its own identifier (`EventId`),
    // what happened (`EventType`, `EventTimestamp`), the session it belongs to (`Session`)
    // and, in `User`, the profile it was collected for — it carries no email and no other
    // identifier of a person, so the PROFILE key is the predefined key naming a profile by
    // its own id, read out of the member that names it. The field names are the event's own
    // members, nested ones addressed by the path they sit at, which is the same form the
    // contact-record and commerce templates above read their sources' nested members
    // through.
    TemplateSpec {
        template_id: "WebAnalytics-Clickstream",
        source_name: "WebAnalytics",
        source_object: "Clickstream",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            (
                "EventId",
                "Attributes.WebAnalyticsEventId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "EventType",
                "Attributes.WebAnalyticsEventType",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "EventTimestamp",
                "Attributes.WebAnalyticsEventTimestamp",
                super::CONTENT_TYPE_NUMBER,
            ),
            (
                "Session.Id",
                "Attributes.WebAnalyticsSessionId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "Session.StartTimestamp",
                "Attributes.WebAnalyticsSessionStartTimestamp",
                super::CONTENT_TYPE_NUMBER,
            ),
            (
                "User.ProfileId",
                "Attributes.WebAnalyticsProfileId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "Page.Title",
                "Attributes.WebAnalyticsPageTitle",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "Page.Location",
                "Attributes.WebAnalyticsPageUrl",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            (
                "_webAnalyticsEventId",
                &["UNIQUE", "WEB_ANALYTICS"],
                &["EventId"],
            ),
            (super::KEY_PROFILE_ID, &["PROFILE"], &["User.ProfileId"]),
        ],
    },
    TemplateSpec {
        template_id: "Zendesk-tickets",
        source_name: "Zendesk",
        source_object: "tickets",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ZendeskTicketId", super::CONTENT_TYPE_NUMBER),
            (
                "subject",
                "Attributes.ZendeskTicketSubject",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "status",
                "Attributes.ZendeskTicketStatus",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "requester_id",
                "Attributes.ZendeskUserId",
                super::CONTENT_TYPE_NUMBER,
            ),
        ],
        keys: &[
            ("_zendeskTicketId", &["UNIQUE", "CASE"], &["id"]),
            ("_zendeskUserId", &["PROFILE"], &["requester_id"]),
        ],
    },
    TemplateSpec {
        template_id: "Zendesk-users",
        source_name: "Zendesk",
        source_object: "users",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ZendeskUserId", super::CONTENT_TYPE_NUMBER),
            (
                "external_id",
                "Attributes.ZendeskExternalId",
                super::CONTENT_TYPE_STRING,
            ),
            ("name", "Attributes.ZendeskUserName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_zendeskUserId", &["UNIQUE"], &["id"]),
            ("_email", &["PROFILE"], &["email"]),
            ("_zendeskExternalId", &["SECONDARY"], &["external_id"]),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry of the catalog is one the API can serve and one an ingest can read: its
    /// identity is within the modelled constraints of `TemplateId`, `SourceName` and
    /// `SourceObject` (`name`, len 1..64, pattern `^[a-zA-Z0-9_-]+$`), every key reads
    /// fields the template defines, and every field maps onto a member of the standard
    /// profile model.
    #[test]
    fn every_published_template_is_servable_and_readable() {
        let admitted = |text: &str| {
            !text.is_empty()
                && text.len() <= 64
                && text
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character))
        };

        for template in object_type_templates() {
            let case = template.template_id.clone();
            for (member, value) in [
                ("TemplateId", Some(template.template_id.clone())),
                ("SourceName", template.source_name.clone()),
                ("SourceObject", template.source_object.clone()),
            ] {
                let Some(value) = value else {
                    continue;
                };
                assert!(
                    admitted(&value),
                    "case {case:?}: {member} {value:?} is outside the modelled constraints \
                     of `name`"
                );
            }
            // A standard object type reads no source application's object, so it publishes
            // neither member; a connector template publishes both.
            assert_eq!(
                template.source_name.is_some(),
                template.source_object.is_some(),
                "case {case:?}: a template reports a source object exactly when it reports \
                 the application it came from, got {:?} and {:?}",
                template.source_name,
                template.source_object
            );
            assert_eq!(
                template.source_name.is_none(),
                case.starts_with('_'),
                "case {case:?}: a standard object type the service defines carries no \
                 source, and a connector template carries one, got {:?}",
                template.source_name
            );
            // "Each ProfileObject can have only 1 UNIQUE key": every published template
            // therefore declares exactly one, which is what lets a definition built from it
            // pass the same check a definition stating its own keys does.
            assert_eq!(
                super::super::unique_key_count(Some(&template.keys)),
                1,
                "case {case:?}: a template must declare exactly one UNIQUE key, got {:?}",
                template.keys
            );
            assert!(
                !template.fields.is_empty() && !template.keys.is_empty(),
                "case {case:?}: a template supplies the fields and keys a definition \
                 built from it leaves unset, got {:?} and {:?}",
                template.fields,
                template.keys
            );
            for (key_name, definitions) in &template.keys {
                for definition in definitions {
                    for field_name in definition.field_names.iter().flatten() {
                        assert!(
                            template.fields.contains_key(field_name),
                            "case {case:?}: key {key_name:?} reads field {field_name:?}, \
                             which the template does not define: {:?}",
                            template.fields
                        );
                    }
                }
            }
            for (field_name, field) in &template.fields {
                let target = field.target.clone().unwrap_or_default();
                let mut profile = crate::ops::types::Profile::default();
                assert!(
                    super::super::apply_profile_target(
                        &mut profile,
                        &target,
                        "a value".to_string(),
                    ),
                    "case {case:?}: field {field_name:?} targets {target:?}, which is no \
                     member of the standard profile model"
                );
                assert_eq!(
                    field.source.as_deref(),
                    Some(format!("{SOURCE_PREFIX}{field_name}").as_str()),
                    "case {case:?}: field {field_name:?} must read its own name out of \
                     the source object, got {:?}",
                    field.source
                );
            }
        }
    }

    /// The catalog is published in the SERVICE's order: the one list that states it names
    /// every template the two tables define, exactly once, and nothing else — so a template
    /// the crate defines is reachable through the listing and through a read, and the
    /// cursors a page resumes at ascend with that order.
    #[test]
    fn the_published_order_names_every_defined_template_once() {
        let listed: Vec<String> = object_type_templates()
            .iter()
            .map(|template| template.template_id.clone())
            .collect();
        let ordered: Vec<String> = CATALOG_ORDER.iter().map(|id| (*id).to_string()).collect();

        assert_eq!(
            listed, ordered,
            "every identifier the published order names must define a template, and the \
             catalog must report them in that order"
        );

        let mut defined: Vec<&str> = STANDARD_TEMPLATE_CATALOG
            .iter()
            .map(|standard| standard.template_id)
            .chain(
                TEMPLATE_CATALOG
                    .iter()
                    .map(|connector| connector.template_id),
            )
            .collect();
        defined.sort_unstable();
        let mut published: Vec<&str> = CATALOG_ORDER.to_vec();
        published.sort_unstable();
        assert_eq!(
            published, defined,
            "the published order must name every defined template exactly once"
        );

        let cursors: Vec<String> = object_type_template_catalog()
            .into_iter()
            .map(|(cursor, _)| cursor)
            .collect();
        let mut ascending = cursors.clone();
        ascending.sort();
        assert_eq!(
            cursors, ascending,
            "a page resumes by comparing cursors as text, so they must ascend with the \
             catalog's own order"
        );
    }

    /// The standard object types the service defines are published with a `TemplateId` and
    /// nothing else, ahead of the connector templates, and the connector template whose
    /// source is one of those objects is published with it.
    ///
    /// The rows are read off the catalog rather than written out: what is asserted is the
    /// SHAPE of a standard entry, over every one of them — including the travel and loyalty
    /// objects the model names beside the four a caller meets first.
    #[test]
    fn a_standard_object_type_is_published_by_identity_alone() {
        let catalog = object_type_templates();
        let position = |template_id: &str| {
            catalog
                .iter()
                .position(|template| template.template_id == template_id)
        };

        for standard in STANDARD_TEMPLATE_CATALOG {
            let case = standard.template_id;
            let published = position(case);
            assert!(
                published.is_some(),
                "case {case:?}: the catalog must publish every standard object type the \
                 model names, got {:?}",
                catalog
                    .iter()
                    .map(|template| template.template_id.as_str())
                    .collect::<Vec<_>>()
            );
            let template = object_type_template(case).expect("a published standard template");
            assert_eq!(
                (
                    template.listed().source_name,
                    template.listed().source_object
                ),
                (None, None),
                "case {case:?}: a standard object type is listed by its identifier alone"
            );
            assert!(
                standard.standard_identifier.is_none_or(|identifier| template
                    .keys
                    .values()
                    .flatten()
                    .any(|key| key
                        .standard_identifiers
                        .iter()
                        .flatten()
                        .any(|named| named == identifier))),
                "case {case:?}: the standard object type must be keyed by the standard \
                 identifier the model names for it ({:?}), got {:?}",
                standard.standard_identifier,
                template.keys
            );
        }

        // The web analytics clickstream is published with the standard object it feeds,
        // and carries the source the standard objects do not.
        let clickstream = object_type_template("WebAnalytics-Clickstream")
            .expect("the published clickstream template");
        assert_eq!(
            (
                clickstream.source_name.as_deref(),
                clickstream.source_object.as_deref()
            ),
            (Some("WebAnalytics"), Some("Clickstream")),
            "case \"WebAnalytics-Clickstream\": a connector template publishes its source"
        );
        assert_eq!(
            position("WebAnalytics-Clickstream"),
            position("_webAnalytics").map(|standard| standard + 1),
            "case \"WebAnalytics-Clickstream\": a connector template whose source is a \
             standard object is published with that object"
        );
    }

    /// A template the catalog lists is resolvable by its identifier, and one it does not
    /// list resolves to nothing — the difference the template operations answer 404 on.
    #[test]
    fn only_a_published_identifier_resolves_to_a_template() {
        for template in object_type_templates() {
            let resolved = object_type_template(&template.template_id);
            assert_eq!(
                resolved.map(|found| found.template_id),
                Some(template.template_id.clone()),
                "case {:?}: a listed template must resolve by its own identifier",
                template.template_id
            );
        }
        for unpublished in [
            "Salesforce",
            "salesforce-account",
            "Salesforce-Account-2",
            "Zendesk-Organization",
            "_",
            "_profiles",
            "_Profile",
            "profile",
        ] {
            assert!(
                object_type_template(unpublished).is_none(),
                "case {unpublished:?}: an identifier the catalog does not list must \
                 resolve to no template"
            );
        }
    }
}
