// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER PROFILES blocks of a contact flow: the domain the instance is integrated
//! with, and the four calls those blocks make into it.
//!
//! One concern, so one file. A flow's Customer Profiles blocks act in ONE domain — the
//! Customer Profiles domain the Amazon Connect instance is integrated with, which is the
//! domain holding an integration whose `Uri` is that instance's own ARN
//! (`PutIntegration$Uri`, "The URI of the S3 bucket or any other type of data source", which
//! for this integration is the instance) and whose name carries the prefix Amazon Connect
//! requires of a domain it may use ([`CONNECT_DOMAIN_PREFIX`]). So the domain is READ from
//! Customer Profiles itself, with `ListAccountIntegrations`, rather than assumed or stored
//! here: a domain nothing integrated, or one integrated under a name Amazon Connect cannot
//! use, is a flow whose profile block has no domain to act in and therefore fails.
//!
//! Every call goes over the emulator's own in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so what is read and written is
//! what Customer Profiles itself holds — including every rule it holds a request to, which is
//! why a block carrying a value that service refuses fails here rather than being judged
//! against a copy of that rule. Nothing here opens a socket or leaves the host.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value};
use smithy_server_runtime::EmbeddedEmulator;

use super::contact_flow_program::{resolved_members, value_text, FlowNamespaces};

/// The prefix a Customer Profiles domain's name carries for an Amazon Connect instance to
/// use it: the name Amazon Connect gives the domain it creates when Customer Profiles is
/// enabled for an instance, and the form it requires of an existing domain being attached to
/// one (Amazon Connect Administrator Guide, "Enable Customer Profiles for your instance").
pub const CONNECT_DOMAIN_PREFIX: &str = "amazon-connect-";

/// What a Customer Profiles block REPORTED, which is what decides the branch the contact
/// takes out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilesBlockFailure {
    /// The block looked a profile up and the domain holds none matching what it searched by.
    NoneFound,
    /// The block looked a profile up and the domain holds SEVERAL matching it, so the block
    /// cannot say which profile the contact is.
    MultipleFound,
    /// Everything else: no domain for the instance to act in, a value Customer Profiles
    /// refused, a profile the block had no identifier for, an answer that never came.
    Failed,
}

impl ProfilesBlockFailure {
    /// The `ErrorType` the flow language names this failure by, which is the `Transitions`
    /// error branch the contact takes.
    #[must_use]
    pub fn error_type(self) -> &'static str {
        match self {
            Self::NoneFound => NONE_FOUND_ERROR,
            Self::MultipleFound => MULTIPLE_FOUND_ERROR,
            Self::Failed => super::contact_flow_program::GENERIC_ERROR_TYPE,
        }
    }
}

/// The `ErrorType` a lookup that matched no profile reports, as the flow language names that
/// branch of a Customer Profiles block.
const NONE_FOUND_ERROR: &str = "NoneFoundError";
/// The `ErrorType` a lookup that matched more than one profile reports — the block cannot say
/// which profile the contact is.
const MULTIPLE_FOUND_ERROR: &str = "MultipleFoundError";

/// The parameter every Customer Profiles block carries the profile data it acts on in.
pub const PROFILE_REQUEST_DATA: &str = "ProfileRequestData";

/// The member of `ProfileRequestData` naming the profile a block acts on.
pub const PROFILE_ID: &str = "ProfileId";

/// The member of `ProfileRequestData` naming the profile object type a block reads.
const OBJECT_TYPE: &str = "ObjectType";

/// The Customer Profiles domain the instance `instance_arn` is integrated with, or `None`
/// when no domain of the account is integrated with it under a name Amazon Connect can use.
///
/// Asked of Customer Profiles with `ListAccountIntegrations`, whose `Uri` is the source an
/// integration reads — here the instance itself. The answer is at most one domain per source
/// ("[a]n integration can belong to only one domain"), and the domains are walked in the
/// order that listing reports them, so an account that somehow integrated the instance twice
/// resolves to the same domain on every call.
///
/// Reading an integration changes nothing a later caller of Customer Profiles sees.
///
/// The WHOLE listing is walked: `ListAccountIntegrations` is paginated, so an account whose
/// integration falls past the first page would otherwise resolve to no domain at all and every
/// profile block of every flow would take its error branch while the instance is integrated.
pub async fn integrated_domain(
    callback: &EmbeddedEmulator,
    region: &str,
    instance_arn: &str,
) -> Option<String> {
    let client = client(callback, region);
    let mut next_token: Option<String> = None;
    for _ in 0..MAX_INTEGRATION_PAGES {
        let answered = client
            .list_account_integrations()
            .uri(instance_arn)
            .set_next_token(next_token)
            .send()
            .await;
        let listed = match answered {
            Ok(listed) => listed,
            Err(failure) => {
                unanswered("the instance's Customer Profiles integrations", &failure);
                return None;
            }
        };
        let named = listed
            .items()
            .iter()
            .map(::aws_sdk_customerprofiles::types::ListIntegrationItem::domain_name)
            .find(|name| name.starts_with(CONNECT_DOMAIN_PREFIX))
            .map(ToString::to_string);
        if named.is_some() {
            return named;
        }
        next_token = listed.next_token().map(ToString::to_string);
        next_token.as_ref()?;
    }
    None
}

/// How many pages of the integration listing one resolution reads before giving up.
///
/// The EMULATOR's own bound: the walk follows a `NextToken` the listing hands back, so it is
/// counted rather than trusted to end. Set far above the one page an account holding one
/// integration per domain answers with.
const MAX_INTEGRATION_PAGES: usize = 100;

/// The profile data a block carries, split the way Customer Profiles takes it: the standard
/// members of a profile, the addresses it holds, and its custom attributes.
#[derive(Debug, Clone, Default)]
pub struct ProfileFields {
    /// `(member, value)` for each standard profile member the block carries, in the order
    /// the document declares them.
    standard: Vec<(String, String)>,
    /// The members of each address the block carries, by the profile member that address is
    /// (`Address`, `ShippingAddress`, `MailingAddress`, `BillingAddress`).
    addresses: BTreeMap<String, Vec<(String, String)>>,
    /// `Attributes`: the profile's custom attributes.
    attributes: HashMap<String, String>,
}

impl ProfileFields {
    /// The data as the flow can see it afterwards: one entry per member the block carried.
    ///
    /// An address member is reachable under BOTH the plain name the flow language names it by
    /// (`City`) and that name under its own address (`ShippingAddress.City`), because the flow
    /// language names an address member on a block's data by its plain name — so the value a
    /// later action references under that same name is the one the block carried. The plain
    /// name belongs to the FIRST address that carries it, in [`ADDRESS_PROFILE_MEMBERS`] order,
    /// so a block carrying two addresses resolves the plain name the same way on every call.
    fn as_namespace(&self) -> BTreeMap<String, String> {
        let mut values: BTreeMap<String, String> = self.standard.iter().cloned().collect();
        for address in ADDRESS_PROFILE_MEMBERS {
            for (member, value) in self.addresses.get(address).into_iter().flatten() {
                values.insert(format!("{address}.{member}"), value.clone());
                values.entry(member.clone()).or_insert_with(|| value.clone());
            }
        }
        values.extend(
            self.attributes
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        values
    }
}

/// The members of an `Address`, from `com.amazonaws.customerprofiles#Address`: a block that
/// names one of them names part of the profile's address rather than a member of the profile
/// itself.
const ADDRESS_MEMBERS: [&str; 10] = [
    "Address1",
    "Address2",
    "Address3",
    "Address4",
    "City",
    "County",
    "State",
    "Province",
    "Country",
    "PostalCode",
];

/// The profile members that ARE an address, from `CreateProfile`'s own input: the generic one
/// and the three a profile keeps for a purpose. A block naming one of the plain address
/// members ([`ADDRESS_MEMBERS`]) means the first of them.
const ADDRESS_PROFILE_MEMBERS: [&str; 4] = [
    "Address",
    "ShippingAddress",
    "MailingAddress",
    "BillingAddress",
];

/// `CreateProfile$Attributes` / `UpdateProfile$Attributes`: the profile's custom attributes.
const ATTRIBUTES: &str = "Attributes";

/// The profile data `data` carries, with every reference resolved against `namespaces`.
///
/// A member naming an address member is folded into the profile's `Address`; a member naming
/// an address itself carries that address's own members; `Attributes` carries the custom
/// attributes; every other member is carried under its own name, and travels to Customer
/// Profiles for each member that operation's own input declares
/// ([`apply_created`], [`apply_updated`]) — a member it does not declare is carried no further,
/// because a request may only state what the operation models.
#[must_use]
pub fn profile_fields(data: Option<&Value>, namespaces: &FlowNamespaces) -> ProfileFields {
    let mut fields = ProfileFields::default();
    let Some(Value::Object(data)) = data else {
        return fields;
    };
    for (member, value) in data {
        if ADDRESS_MEMBERS.contains(&member.as_str()) {
            if let Some(text) = value_text(value) {
                fields
                    .addresses
                    .entry(ADDRESS_PROFILE_MEMBERS[0].to_string())
                    .or_default()
                    .push((member.clone(), namespaces.resolved(&text)));
            }
        } else if ADDRESS_PROFILE_MEMBERS.contains(&member.as_str()) {
            let members = resolved_members(value.as_object(), namespaces);
            fields
                .addresses
                .entry(member.clone())
                .or_default()
                .extend(members);
        } else if member == ATTRIBUTES {
            fields
                .attributes
                .extend(resolved_members(value.as_object(), namespaces));
        } else if let Some(text) = value_text(value) {
            fields
                .standard
                .push((member.clone(), namespaces.resolved(&text)));
        }
    }
    fields
}

/// Create a profile in `domain` from the data a `CreateCustomerProfile` block carries,
/// answering what the flow can see of it afterwards.
///
/// Every member the block carried travels as the member of `CreateProfile` it names, so
/// Customer Profiles judges the values — a value outside what that service's own members
/// admit is a failure of this block, not a profile stored with it.
pub async fn create_profile(
    callback: &EmbeddedEmulator,
    region: &str,
    domain: &str,
    fields: &ProfileFields,
) -> Result<BTreeMap<String, String>, ProfilesBlockFailure> {
    let mut request = client(callback, region).create_profile().domain_name(domain);
    for (member, value) in &fields.standard {
        request = apply_created(request, member, value);
    }
    for (address, members) in &fields.addresses {
        request = apply_created_address(request, address, members);
    }
    if !fields.attributes.is_empty() {
        request = request.set_attributes(Some(fields.attributes.clone()));
    }
    let created = request.send().await.map_err(|failure| {
        unanswered("the profile the flow creates", &failure);
        ProfilesBlockFailure::Failed
    })?;
    let mut loaded = fields.as_namespace();
    loaded.insert(PROFILE_ID.to_string(), created.profile_id().to_string());
    Ok(loaded)
}

/// Update the profile a `UpdateCustomerProfile` block addresses in `domain`, answering what
/// the flow can see of it afterwards.
///
/// `UpdateProfile$ProfileId` is required, so a block that names no profile — and whose flow
/// has loaded none — updates nothing and fails rather than guessing which profile the contact
/// is.
pub async fn update_profile(
    callback: &EmbeddedEmulator,
    region: &str,
    domain: &str,
    profile_id: &str,
    fields: &ProfileFields,
) -> Result<BTreeMap<String, String>, ProfilesBlockFailure> {
    let mut request = client(callback, region)
        .update_profile()
        .domain_name(domain)
        .profile_id(profile_id);
    for (member, value) in &fields.standard {
        request = apply_updated(request, member, value);
    }
    for (address, members) in &fields.addresses {
        request = apply_updated_address(request, address, members);
    }
    if !fields.attributes.is_empty() {
        request = request.set_attributes(Some(fields.attributes.clone()));
    }
    let updated = request.send().await.map_err(|failure| {
        unanswered("the profile the flow updates", &failure);
        ProfilesBlockFailure::Failed
    })?;
    let mut loaded = fields.as_namespace();
    loaded.insert(PROFILE_ID.to_string(), updated.profile_id().to_string());
    Ok(loaded)
}

/// Look the contact's profile up in `domain` by `(key_name, value)`, answering the ONE profile
/// it matched as the flow can see it.
///
/// `SearchProfiles` answers every profile the key matches, and a lookup block routes on how
/// many that is: none is [`ProfilesBlockFailure::NoneFound`] and more than one is
/// [`ProfilesBlockFailure::MultipleFound`], because a block that cannot say which
/// profile the contact is has not found one.
///
/// Searching changes nothing a later caller of Customer Profiles sees.
pub async fn search_profile(
    callback: &EmbeddedEmulator,
    region: &str,
    domain: &str,
    key_name: &str,
    value: &str,
) -> Result<BTreeMap<String, String>, ProfilesBlockFailure> {
    let answered = client(callback, region)
        .search_profiles()
        .domain_name(domain)
        .key_name(key_name)
        .values(value)
        .send()
        .await
        .map_err(|failure| {
            unanswered("the profile the flow looks up", &failure);
            ProfilesBlockFailure::Failed
        })?;
    let matched = answered.items();
    match (matched.len(), matched.first()) {
        (1, Some(profile)) => Ok(profile_namespace(profile)),
        (0, _) => Err(ProfilesBlockFailure::NoneFound),
        _ => Err(ProfilesBlockFailure::MultipleFound),
    }
}

/// Read the profile object of type `object_type` the profile `profile_id` holds in `domain`,
/// answering what the flow can see of it.
///
/// A profile holding no object of that type is
/// [`ProfilesBlockFailure::NoneFound`] — the block found no object to route on — and
/// the LATEST object is the one a block reads, which is the newest the domain holds.
///
/// Reading an object changes nothing a later caller of Customer Profiles sees.
pub async fn profile_object(
    callback: &EmbeddedEmulator,
    region: &str,
    domain: &str,
    object_type: &str,
    profile_id: &str,
) -> Result<BTreeMap<String, String>, ProfilesBlockFailure> {
    let answered = client(callback, region)
        .list_profile_objects()
        .domain_name(domain)
        .object_type_name(object_type)
        .profile_id(profile_id)
        .send()
        .await
        .map_err(|failure| {
            unanswered("the profile object the flow reads", &failure);
            ProfilesBlockFailure::Failed
        })?;
    let latest = answered
        .items()
        .last()
        .ok_or(ProfilesBlockFailure::NoneFound)?;
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    values.insert(PROFILE_ID.to_string(), profile_id.to_string());
    values.insert(OBJECT_TYPE.to_string(), object_type.to_string());
    if let Some(key) = latest.profile_object_unique_key() {
        values.insert("ProfileObjectUniqueKey".to_string(), key.to_string());
    }
    // The object itself is "A JSON representation of a ProfileObject that belongs to a
    // profile", and the flow language reads its own members under the object-attributes member
    // of the customer the block read them for ([`OBJECT_ATTRIBUTES`]), so each member of the
    // object is published under that name.
    if let Some(Value::Object(object)) = latest
        .object()
        .and_then(|object| serde_json::from_str::<Value>(object).ok())
    {
        for (member, value) in &object {
            if let Some(text) = value_text(value) {
                values.insert(format!("{OBJECT_ATTRIBUTES}.{member}"), text);
            }
        }
    }
    Ok(values)
}

/// The member of the customer a profile OBJECT's own members are reached under:
/// `$.Customer.ObjectAttributes.<member>`, as the flow language addresses the data a
/// profile-object block read.
const OBJECT_ATTRIBUTES: &str = "ObjectAttributes";

/// The predefined `SearchProfiles` key each standard profile member is indexed under, from
/// `SearchProfiles$KeyName` ("The predefined keys you can use to search include: _account,
/// _profileId, _assetId, _caseId, _orderId, _fullName, _phone, _email, …"): every email
/// member is searched for under `_email` and every phone member under `_phone`, because those
/// keys name a class of value rather than one member.
///
/// The order is the order a lookup block's data is searched in, so a block carrying several
/// of them searches by the same member on every call.
const SEARCH_KEY_OF_MEMBER: [(&str, &str); 10] = [
    ("ProfileId", "_profileId"),
    ("AccountNumber", "_account"),
    ("PhoneNumber", "_phone"),
    ("MobilePhoneNumber", "_phone"),
    ("HomePhoneNumber", "_phone"),
    ("BusinessPhoneNumber", "_phone"),
    ("EmailAddress", "_email"),
    ("PersonalEmailAddress", "_email"),
    ("BusinessEmailAddress", "_email"),
    ("FullName", "_fullName"),
];

/// The members a lookup block states its search key in directly, rather than by naming the
/// profile member to search by.
///
/// The flow language's own identifier pair (`IdentifierName`/`IdentifierValue`) states the
/// key a lookup is by and the value to look it up under; `KeyName`/`Values` is the same pair
/// spelled as `SearchProfiles` spells it.
const SEARCH_KEY_MEMBERS: [&str; 3] = ["IdentifierName", "KeyName", "SearchKey"];
/// See [`SEARCH_KEY_MEMBERS`].
const SEARCH_VALUE_MEMBERS: [&str; 3] = ["IdentifierValue", "Values", "SearchValue"];

/// The `(KeyName, value)` a lookup block searches by, or `None` for one carrying nothing to
/// search by.
///
/// A block that states the key itself is searched by that key. Otherwise the profile member it
/// carries names the key: a predefined one for a standard member ([`SEARCH_KEY_OF_MEMBER`]),
/// and the member's own name for anything else, which is what a custom key of the domain is
/// addressed by. A member carrying an empty value searches by nothing, so the next one the
/// block carries is taken.
///
/// The members are taken from the whole of the block's data, however it is nested: the flow
/// language carries a key either as a member of the data or inside a map of keys, and either
/// way the member naming the value is the key the lookup is by.
#[must_use]
pub fn search_key(data: Option<&Value>, namespaces: &FlowNamespaces) -> Option<(String, String)> {
    let Some(Value::Object(data)) = data else {
        return None;
    };
    let carried = searchable_members(data, namespaces);
    let stated = |members: &[&str]| -> Option<String> {
        members
            .iter()
            .find_map(|member| carried.iter().find(|(named, _)| named == member))
            .map(|(_, value)| value.clone())
    };
    if let (Some(key), Some(value)) = (stated(&SEARCH_KEY_MEMBERS), stated(&SEARCH_VALUE_MEMBERS)) {
        return Some((key, value));
    }
    for (member, key) in SEARCH_KEY_OF_MEMBER {
        if let Some((_, value)) = carried.iter().find(|(named, _)| named == member) {
            return Some((key.to_string(), value.clone()));
        }
    }
    // A key of the domain's own, named outright: a predefined key the flow author wrote
    // (`_ctrContactId`) before any other member the data carries.
    carried
        .iter()
        .find(|(member, _)| member.starts_with('_'))
        .or_else(|| carried.first())
        .cloned()
}

/// Every `(member, value)` the block's data carries that could name a search key: each member
/// whose value is one piece of text, with its references resolved, in the order the walk
/// reaches them — outermost members first.
///
/// A member stating HOW the block reads rather than what to search by, and an address member,
/// name no key ([`NOT_A_SEARCH_MEMBER`], [`ADDRESS_MEMBERS`]). The walk is bounded by the
/// document the flow was stored as: the JSON parser refuses a document nested deeper than it
/// admits, so the recursion cannot outrun that depth.
fn searchable_members(
    data: &Map<String, Value>,
    namespaces: &FlowNamespaces,
) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut nested: Vec<&Map<String, Value>> = Vec::new();
    for (member, value) in data {
        if NOT_A_SEARCH_MEMBER.contains(&member.as_str())
            || ADDRESS_MEMBERS.contains(&member.as_str())
            || ADDRESS_PROFILE_MEMBERS.contains(&member.as_str())
        {
            continue;
        }
        let text = match value {
            // A key handed its values as a list is searched by the first of them: one search
            // takes one value for its key (`SearchProfiles$Values`).
            Value::Array(values) => values.first().and_then(value_text),
            Value::Object(inner) => {
                nested.push(inner);
                None
            }
            _ => value_text(value),
        };
        if let Some(text) = text {
            let resolved = namespaces.resolved(&text);
            if !resolved.is_empty() {
                found.push((member.clone(), resolved));
            }
        }
    }
    for inner in nested {
        found.extend(searchable_members(inner, namespaces));
    }
    found
}

/// The members of a lookup block's data that state HOW it reads rather than what to search
/// by: the object type and version a profile-object block reads, and the members naming the
/// profile's custom attributes and response shape.
const NOT_A_SEARCH_MEMBER: [&str; 5] = [
    OBJECT_TYPE,
    "ObjectTypeName",
    "UseLatest",
    ATTRIBUTES,
    "ProfileResponseData",
];

/// A profile Customer Profiles answered with, as the flow can see it: one entry per member
/// the profile carries, each address member under its own address's name, so a later action
/// references `$.Customer.<member>` exactly as it does after a create.
///
/// `PartyType` and `Gender` are read for the reason [`apply_created`] gives: the service still
/// models them, so a profile carrying one is published under that member.
#[allow(deprecated)]
fn profile_namespace(profile: &::aws_sdk_customerprofiles::types::Profile) -> BTreeMap<String, String> {
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let mut set = |member: &str, value: Option<&str>| {
        if let Some(value) = value {
            values.insert(member.to_string(), value.to_string());
        }
    };
    set(PROFILE_ID, profile.profile_id());
    set("AccountNumber", profile.account_number());
    set("AdditionalInformation", profile.additional_information());
    set("PartyType", profile.party_type().map(|it| it.as_str()));
    set("PartyTypeString", profile.party_type_string());
    set("BusinessName", profile.business_name());
    set("FirstName", profile.first_name());
    set("MiddleName", profile.middle_name());
    set("LastName", profile.last_name());
    set("BirthDate", profile.birth_date());
    set("Gender", profile.gender().map(|it| it.as_str()));
    set("GenderString", profile.gender_string());
    set("PhoneNumber", profile.phone_number());
    set("MobilePhoneNumber", profile.mobile_phone_number());
    set("HomePhoneNumber", profile.home_phone_number());
    set("BusinessPhoneNumber", profile.business_phone_number());
    set("EmailAddress", profile.email_address());
    set("PersonalEmailAddress", profile.personal_email_address());
    set("BusinessEmailAddress", profile.business_email_address());
    drop(set);
    for (member, address) in [
        (ADDRESS_PROFILE_MEMBERS[0], profile.address()),
        (ADDRESS_PROFILE_MEMBERS[1], profile.shipping_address()),
        (ADDRESS_PROFILE_MEMBERS[2], profile.mailing_address()),
        (ADDRESS_PROFILE_MEMBERS[3], profile.billing_address()),
    ] {
        let Some(address) = address else {
            continue;
        };
        for (part, value) in [
            ("Address1", address.address1()),
            ("Address2", address.address2()),
            ("Address3", address.address3()),
            ("Address4", address.address4()),
            ("City", address.city()),
            ("County", address.county()),
            ("State", address.state()),
            ("Province", address.province()),
            ("Country", address.country()),
            ("PostalCode", address.postal_code()),
        ] {
            if let Some(value) = value {
                values.insert(format!("{member}.{part}"), value.to_string());
                values
                    .entry(part.to_string())
                    .or_insert_with(|| value.to_string());
            }
        }
    }
    for (key, value) in profile.attributes().into_iter().flatten() {
        values.insert(key.clone(), value.clone());
    }
    values
}

/// One standard member of `CreateProfile`'s input, set on the request a create block makes.
///
/// Every member of that operation's input that carries one profile value, from its own Smithy
/// signature; a member it does not declare is left off the request, so Customer Profiles is
/// asked exactly what it models.
///
/// `PartyType` and `Gender` are members Customer Profiles has superseded with the free-text
/// `PartyTypeString` and `GenderString` ("An alternative to PartyType which accepts any string
/// as input") and the SDK marks as deprecated — but the service still models them, so a block
/// naming one is sent as the member it named rather than as a different one or not at all.
#[allow(deprecated)]
fn apply_created(
    request: ::aws_sdk_customerprofiles::operation::create_profile::builders::CreateProfileFluentBuilder,
    member: &str,
    value: &str,
) -> ::aws_sdk_customerprofiles::operation::create_profile::builders::CreateProfileFluentBuilder {
    use ::aws_sdk_customerprofiles::types::{Gender, PartyType, ProfileType};
    match member {
        "AccountNumber" => request.account_number(value),
        "AdditionalInformation" => request.additional_information(value),
        "PartyType" => request.party_type(PartyType::from(value)),
        "PartyTypeString" => request.party_type_string(value),
        "BusinessName" => request.business_name(value),
        "FirstName" => request.first_name(value),
        "MiddleName" => request.middle_name(value),
        "LastName" => request.last_name(value),
        "BirthDate" => request.birth_date(value),
        "Gender" => request.gender(Gender::from(value)),
        "GenderString" => request.gender_string(value),
        "PhoneNumber" => request.phone_number(value),
        "MobilePhoneNumber" => request.mobile_phone_number(value),
        "HomePhoneNumber" => request.home_phone_number(value),
        "BusinessPhoneNumber" => request.business_phone_number(value),
        "EmailAddress" => request.email_address(value),
        "PersonalEmailAddress" => request.personal_email_address(value),
        "BusinessEmailAddress" => request.business_email_address(value),
        "ProfileType" => request.profile_type(ProfileType::from(value)),
        _ => request,
    }
}

/// [`apply_created`] for one ADDRESS of the profile.
fn apply_created_address(
    request: ::aws_sdk_customerprofiles::operation::create_profile::builders::CreateProfileFluentBuilder,
    address: &str,
    members: &[(String, String)],
) -> ::aws_sdk_customerprofiles::operation::create_profile::builders::CreateProfileFluentBuilder {
    let built = created_address(members);
    match address {
        "Address" => request.address(built),
        "ShippingAddress" => request.shipping_address(built),
        "MailingAddress" => request.mailing_address(built),
        "BillingAddress" => request.billing_address(built),
        _ => request,
    }
}

/// The `Address` a block's address members state, member by member as
/// `com.amazonaws.customerprofiles#Address` declares them.
fn created_address(members: &[(String, String)]) -> ::aws_sdk_customerprofiles::types::Address {
    let mut address = ::aws_sdk_customerprofiles::types::Address::builder();
    for (member, value) in members {
        address = match member.as_str() {
            "Address1" => address.address1(value),
            "Address2" => address.address2(value),
            "Address3" => address.address3(value),
            "Address4" => address.address4(value),
            "City" => address.city(value),
            "County" => address.county(value),
            "State" => address.state(value),
            "Province" => address.province(value),
            "Country" => address.country(value),
            "PostalCode" => address.postal_code(value),
            _ => address,
        };
    }
    address.build()
}

/// [`apply_created`] for the UPDATE a flow's update block makes: the same members, on
/// `UpdateProfile`'s own input, including the two [`apply_created`] explains the allowance for.
#[allow(deprecated)]
fn apply_updated(
    request: ::aws_sdk_customerprofiles::operation::update_profile::builders::UpdateProfileFluentBuilder,
    member: &str,
    value: &str,
) -> ::aws_sdk_customerprofiles::operation::update_profile::builders::UpdateProfileFluentBuilder {
    use ::aws_sdk_customerprofiles::types::{Gender, PartyType, ProfileType};
    match member {
        "AccountNumber" => request.account_number(value),
        "AdditionalInformation" => request.additional_information(value),
        "PartyType" => request.party_type(PartyType::from(value)),
        "PartyTypeString" => request.party_type_string(value),
        "BusinessName" => request.business_name(value),
        "FirstName" => request.first_name(value),
        "MiddleName" => request.middle_name(value),
        "LastName" => request.last_name(value),
        "BirthDate" => request.birth_date(value),
        "Gender" => request.gender(Gender::from(value)),
        "GenderString" => request.gender_string(value),
        "PhoneNumber" => request.phone_number(value),
        "MobilePhoneNumber" => request.mobile_phone_number(value),
        "HomePhoneNumber" => request.home_phone_number(value),
        "BusinessPhoneNumber" => request.business_phone_number(value),
        "EmailAddress" => request.email_address(value),
        "PersonalEmailAddress" => request.personal_email_address(value),
        "BusinessEmailAddress" => request.business_email_address(value),
        "ProfileType" => request.profile_type(ProfileType::from(value)),
        _ => request,
    }
}

/// [`apply_created_address`] for the update, over `UpdateProfile`'s own `UpdateAddress`.
fn apply_updated_address(
    request: ::aws_sdk_customerprofiles::operation::update_profile::builders::UpdateProfileFluentBuilder,
    address: &str,
    members: &[(String, String)],
) -> ::aws_sdk_customerprofiles::operation::update_profile::builders::UpdateProfileFluentBuilder {
    let built = updated_address(members);
    match address {
        "Address" => request.address(built),
        "ShippingAddress" => request.shipping_address(built),
        "MailingAddress" => request.mailing_address(built),
        "BillingAddress" => request.billing_address(built),
        _ => request,
    }
}

/// [`created_address`] over `UpdateProfile`'s own `UpdateAddress`, whose members are the same.
fn updated_address(members: &[(String, String)]) -> ::aws_sdk_customerprofiles::types::UpdateAddress {
    let mut address = ::aws_sdk_customerprofiles::types::UpdateAddress::builder();
    for (member, value) in members {
        address = match member.as_str() {
            "Address1" => address.address1(value),
            "Address2" => address.address2(value),
            "Address3" => address.address3(value),
            "Address4" => address.address4(value),
            "City" => address.city(value),
            "County" => address.county(value),
            "State" => address.state(value),
            "Province" => address.province(value),
            "Country" => address.country(value),
            "PostalCode" => address.postal_code(value),
            _ => address,
        };
    }
    address.build()
}

/// Note that Customer Profiles did not answer the block's call, so the contact takes the
/// block's error branch rather than being routed on nothing.
///
/// Worth a line to an operator, because a deployment with no Customer Profiles to ask is one
/// where every profile block of every flow fails. Nothing of the caller's own data is
/// rendered: `what` is this module's own wording.
fn unanswered<E, R>(what: &str, failure: &::aws_smithy_runtime_api::client::result::SdkError<E, R>)
where
    E: ::std::error::Error + 'static,
    R: ::std::fmt::Debug,
{
    ::tracing::warn!(
        error = %::aws_smithy_types::error::display::DisplayErrorContext(failure),
        "{what} could not be reached, so the flow takes the block's error branch"
    );
}

/// Customer Profiles' client for `region`, over the in-process callback into this same
/// emulator.
///
/// Configured exactly as this crate's other in-process hops are
/// ([`super::integration_target`]): the transport is in-process, so retries, timeouts,
/// stalled-stream protection and identity caching — each of which needs a sleep
/// implementation the callback transport is not given — are off, and there is nothing to
/// retry behind it. The only caller-supplied value that reaches the client's authority is the
/// signing Region, which is a Region LABEL by the time it gets here
/// ([`super::request_region`]), so no text of a request can steer the address.
fn client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_customerprofiles::Client {
    let config = ::aws_sdk_customerprofiles::Config::builder()
        .behavior_version(::aws_sdk_customerprofiles::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_customerprofiles::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://profile.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_customerprofiles::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_customerprofiles::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_customerprofiles::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_customerprofiles::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_customerprofiles::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block's profile data is split the way Customer Profiles takes it, with every
    /// reference resolved: standard members under their own names, a plain address member
    /// folded into the profile's `Address`, a named address carrying its own members, and the
    /// custom attributes on their own.
    #[test]
    fn a_blocks_profile_data_is_split_the_way_the_service_takes_it() {
        let mut namespaces = FlowNamespaces::default();
        namespaces.set(
            "Attributes",
            [("city".to_string(), "Seattle".to_string())]
                .into_iter()
                .collect(),
        );
        let data = serde_json::json!({
            "FirstName": "Ada",
            "City": "$.Attributes.city",
            "ShippingAddress": {"Country": "US"},
            "Attributes": {"tier": "gold"},
            "ProfileResponseData": ["FirstName"]
        });
        let fields = profile_fields(Some(&data), &namespaces);
        assert_eq!(
            fields.standard,
            vec![("FirstName".to_string(), "Ada".to_string())],
            "case split: expected only the standard member, got {:?}",
            fields.standard
        );
        assert_eq!(
            fields.addresses.get("Address").cloned().unwrap_or_default(),
            vec![("City".to_string(), "Seattle".to_string())],
            "case split: expected the resolved city on the profile's Address, got {:?}",
            fields.addresses
        );
        assert_eq!(
            fields
                .addresses
                .get("ShippingAddress")
                .cloned()
                .unwrap_or_default(),
            vec![("Country".to_string(), "US".to_string())],
            "case split: expected the named address's own member, got {:?}",
            fields.addresses
        );
        assert_eq!(
            fields.attributes.get("tier").map(String::as_str),
            Some("gold"),
            "case split: expected the custom attribute, got {:?}",
            fields.attributes
        );
    }

    /// One row of the search table: the case, the block's data, and the `(KeyName, value)` a
    /// lookup carrying it searches by.
    type SearchRow = (&'static str, Value, Option<(&'static str, &'static str)>);

    /// What a lookup block searches by: a key it states itself, else the predefined key of
    /// the standard member it carries, else that member's own name as a custom key, and
    /// nothing at all for a block carrying no value to search by.
    #[test]
    fn a_lookup_searches_by_the_key_its_data_names() {
        let mut namespaces = FlowNamespaces::default();
        namespaces.set(
            "Attributes",
            [("phone".to_string(), "+15550100".to_string())]
                .into_iter()
                .collect(),
        );
        let cases: Vec<SearchRow> = vec![
            (
                "a phone member",
                serde_json::json!({"PhoneNumber": "+15550100"}),
                Some(("_phone", "+15550100")),
            ),
            (
                "a phone member taken from the contact's attributes",
                serde_json::json!({"MobilePhoneNumber": "$.Attributes.phone"}),
                Some(("_phone", "+15550100")),
            ),
            (
                "an email member",
                serde_json::json!({"BusinessEmailAddress": "ada@example.com"}),
                Some(("_email", "ada@example.com")),
            ),
            (
                "an account number",
                serde_json::json!({"AccountNumber": "A-1"}),
                Some(("_account", "A-1")),
            ),
            (
                "a profile the block names outright",
                serde_json::json!({"ProfileId": "0123456789abcdef0123456789abcdef"}),
                Some(("_profileId", "0123456789abcdef0123456789abcdef")),
            ),
            (
                "the identifier pair the flow language states a lookup by",
                serde_json::json!({"IdentifierName": "_account", "IdentifierValue": "A-1"}),
                Some(("_account", "A-1")),
            ),
            (
                "the identifier pair taken from the contact's attributes",
                serde_json::json!({
                    "IdentifierName": "_phone",
                    "IdentifierValue": "$.Attributes.phone",
                }),
                Some(("_phone", "+15550100")),
            ),
            (
                "a key the block states as the search operation spells it",
                serde_json::json!({"KeyName": "_ctrContactId", "Values": ["c-1"]}),
                Some(("_ctrContactId", "c-1")),
            ),
            (
                "a key stated inside a map of keys",
                serde_json::json!({"Keys": {"_ctrContactId": ["c-1"]}}),
                Some(("_ctrContactId", "c-1")),
            ),
            (
                "a custom key of the domain",
                serde_json::json!({"loyaltyId": "L-9"}),
                Some(("loyaltyId", "L-9")),
            ),
            (
                "a block stating only how it reads",
                serde_json::json!({"ObjectType": "CTR", "UseLatest": "true"}),
                None,
            ),
            (
                "a member whose reference resolves to nothing",
                serde_json::json!({"PhoneNumber": "$.Attributes.unset"}),
                None,
            ),
            ("no data at all", Value::Null, None),
        ];
        for (case, data, expected) in cases {
            let searched = search_key(Some(&data), &namespaces);
            let searched = searched
                .as_ref()
                .map(|(key, value)| (key.as_str(), value.as_str()));
            assert_eq!(
                searched, expected,
                "case {case:?}: expected to search by {expected:?}, got {searched:?}"
            );
        }
    }

    /// Each failure a profile block can report names the flow-language error branch the
    /// contact takes out of it.
    #[test]
    fn every_failure_names_its_own_error_branch() {
        let cases = [
            (ProfilesBlockFailure::NoneFound, "NoneFoundError"),
            (ProfilesBlockFailure::MultipleFound, "MultipleFoundError"),
            (ProfilesBlockFailure::Failed, "NoMatchingError"),
        ];
        for (failure, expected) in cases {
            let named = failure.error_type();
            assert_eq!(
                named, expected,
                "case {failure:?}: expected the branch {expected:?}, got {named:?}"
            );
        }
    }
}
