// SPDX-License-Identifier: CC0-1.0

//! `Action$iotSiteWise`, "an action to send data from an MQTT message that triggered the rule
//! to IoT SiteWise asset properties": the ENTRIES one selected message is ingested as, the
//! identity the ingestion is performed under, and the hop it is made over.
//!
//! One accepted message is one `BatchPutAssetPropertyValue`. The action carries
//! `putAssetPropertyValueEntries`, each naming the asset property the values land on — the
//! `(assetId, propertyId)` pair or the `propertyAlias` of a data stream — and the
//! timestamp-quality-value points to write there, and the call AWS IoT makes with them is IoT
//! SiteWise's own batch ingestion. So within moments of a publish, the value, the timestamp
//! (`timeInSeconds` + `offsetInNanos`) and the quality the payload carried are what
//! `GetAssetPropertyValue` and `GetAssetPropertyValueHistory` report for that property.
//!
//! EVERY member of an entry "accepts substitution templates", which is what makes one rule
//! serve a fleet: the entry id, the asset, the property, the alias, each value, each timestamp
//! and each quality are rendered for the message being acted on
//! ([`super::substitution_template`]) before the call is made, so a payload naming its own
//! asset and property lands on that property and a topic whose entry renders a different
//! property per topic lands on that one. An `entryId` the action leaves out "defaults to a new
//! UUID", which is what IoT SiteWise keys the per-entry outcome by.
//!
//! The values are TYPED by the variant the action names, while the action states each one as
//! text ("a string that contains the double value of the value entry"): the rendered text is
//! read as the number, the boolean or the string that variant holds, and a text that is no
//! value of it leaves the action unperformed rather than performed on a guessed reading — the
//! reading the whole engine takes ([`super`]).
//!
//! WHO the ingestion is performed as is the action's own `roleArn`, "the ARN of the role that
//! grants IoT permission to send an asset property value to IoT SiteWise
//! (`"Action": "iotsitewise:BatchPutAssetPropertyValue"`)". AWS IoT acts AS that role, so the
//! call is signed with the credential of a SESSION of it ([`RoleSession`]) and IoT SiteWise
//! authorizes it against the policies in force on that role, exactly as it authorizes any other
//! signed request — including the per-entry decision that service takes ("IoT SiteWise
//! authorizes access to each BatchPutAssetPropertyValue entry individually"). An entry the role
//! is not authorized for is therefore an entry IoT SiteWise reports as refused and stores
//! nothing of, while the entries it does admit land: a role scoped to one asset, or to an asset
//! hierarchy path, ingests inside that scope and nothing outside it.
//!
//! The call goes over the emulator's own IN-PROCESS transport, through the one hop this tree
//! puts such an ingestion over ([`::service_common::iotsitewise_client`]) — a signed request
//! carrying the entries as IoT SiteWise's own batch takes them — so the asset property a rule
//! names is the one this emulator serves itself: no socket is opened and no host name is
//! resolved.

use ::serde_json::{json, Value};

use super::substitution_template::Parameters;
use crate::ops::types::{
    AssetPropertyValue, AssetPropertyVariant, IotSiteWiseAction, PutAssetPropertyValueEntry,
};

/// The IAM action an `iotSiteWise` rule action performs on the asset property it names, which
/// the action's own documentation states for the role it carries:
/// `iotsitewise:BatchPutAssetPropertyValue`.
pub const BATCH_PUT_ASSET_PROPERTY_VALUE_ACTION: &str = "iotsitewise:BatchPutAssetPropertyValue";

/// The shape of the action this engine names in a rule-failure report, as the model names it.
pub const FAILED_ACTION: &str = "IotSiteWiseAction";

/// How many entries ONE call carries: "you can specify up to 10 entries per request"
/// (`BatchPutAssetPropertyValueRequest$entries`), so an action naming more than that is
/// ingested as several calls rather than as one the target would refuse whole.
const MAX_ENTRIES_PER_CALL: usize = 10;

/// How many entries of one action ONE published message ingests — the EMULATOR's own ceiling on
/// the work a single publish can ask of the target, which is otherwise the length of a list a
/// caller stores (`PutAssetPropertyValueEntryList` carries no maximum). Far above any entry list
/// a client under test writes; past it NOTHING of the action is ingested and the engine says so
/// in its log ([`exceeds_the_entry_ceiling`]), because an action reported as performed with part
/// of its write dropped would hide that drop.
pub const MAX_ENTRIES_PER_MESSAGE: usize = 100;

/// The three values a quality may be: "must be `GOOD`, `BAD`, or `UNCERTAIN`"
/// (`AssetPropertyValue$quality`).
const QUALITIES: [&str; 3] = ["GOOD", "BAD", "UNCERTAIN"];

/// Why an `iotSiteWise` action ingests NOTHING for a message, which is an action this engine
/// leaves unperformed rather than performed on a value it had to guess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoEntries {
    /// The named member carries a substitution template this engine does not evaluate over the
    /// message ([`super::substitution_template`]).
    Unrenderable(&'static str),
    /// The named member rendered to text that is no value of the type it states, carried here
    /// as it rendered.
    NotTheStatedType(&'static str, String),
    /// The entry names neither an `(assetId, propertyId)` pair nor a `propertyAlias`, so it
    /// addresses no asset property at all.
    AddressesNoProperty,
}

/// What an ingestion did NOT do, as the rule-failure report carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotIngested {
    /// The property the action named, as the ACTION named it — the `assetId/propertyId` pair or
    /// the alias, rendered for this message.
    pub addressed: String,
    /// Why nothing was written there, in the words of whatever refused it.
    pub message: String,
}

/// The entries `action` ingests for the message `parameters` is about: every member of every
/// entry as it was rendered for that message, typed as the variant it states.
///
/// The whole action is unperformed when ANY of its entries cannot be rendered, which is the
/// reading this engine takes of a parameter it cannot compute ([`super`]): an action that
/// ingested part of its entries would report a write a rule never made. For the same reason
/// nothing is rendered for an action naming more entries than one message ingests
/// ([`MAX_ENTRIES_PER_MESSAGE`]), which its caller weighs before asking.
pub fn ingested_entries(
    action: &IotSiteWiseAction,
    parameters: &Parameters,
) -> Result<Vec<Value>, NoEntries> {
    action
        .put_asset_property_value_entries
        .iter()
        .map(|entry| ingested_entry(entry, parameters))
        .collect()
}

/// Whether `action` names more entries than one published message ingests
/// ([`MAX_ENTRIES_PER_MESSAGE`]), so the caller can say in its log that the rest were left
/// alone.
#[must_use]
pub fn exceeds_the_entry_ceiling(action: &IotSiteWiseAction) -> bool {
    action.put_asset_property_value_entries.len() > MAX_ENTRIES_PER_MESSAGE
}

/// One entry as the ingestion carries it: the `PutAssetPropertyValueEntry` document IoT
/// SiteWise's own batch takes, with every member rendered for this message.
fn ingested_entry(
    entry: &PutAssetPropertyValueEntry,
    parameters: &Parameters,
) -> Result<Value, NoEntries> {
    let asset_id = rendered_member(entry.asset_id.as_deref(), "assetId", parameters)?;
    let property_id = rendered_member(entry.property_id.as_deref(), "propertyId", parameters)?;
    let property_alias =
        rendered_member(entry.property_alias.as_deref(), "propertyAlias", parameters)?;
    if !(asset_id.is_some() && property_id.is_some()) && property_alias.is_none() {
        return Err(NoEntries::AddressesNoProperty);
    }
    // "Optional. A unique identifier for this entry that you can define to better track which
    // message caused an error in case of failure. Accepts substitution templates. Defaults to a
    // new UUID" — the default is minted here because the target keys its per-entry outcome by
    // this id and models it required.
    let entry_id = rendered_member(entry.entry_id.as_deref(), "entryId", parameters)?
        .unwrap_or_else(super::super::fresh_uuid);
    let property_values = entry
        .property_values
        .iter()
        .map(|value| ingested_value(value, parameters))
        .collect::<Result<Vec<Value>, NoEntries>>()?;
    let mut ingested = ::serde_json::Map::new();
    ingested.insert(ENTRY_ID.to_string(), json!(entry_id));
    for (member, rendered) in [
        (ASSET_ID, asset_id),
        (PROPERTY_ID, property_id),
        (PROPERTY_ALIAS, property_alias),
    ] {
        // A member the action does not state is no part of the entry: the target reads the two
        // identifying forms apart by which members the entry carries at all.
        if let Some(rendered) = rendered {
            ingested.insert(member.to_string(), json!(rendered));
        }
    }
    ingested.insert(PROPERTY_VALUES.to_string(), json!(property_values));
    Ok(Value::Object(ingested))
}

/// The members an entry carries, as the IoT SiteWise model names them on the wire.
const ENTRY_ID: &str = "entryId";
const ASSET_ID: &str = "assetId";
const PROPERTY_ID: &str = "propertyId";
const PROPERTY_ALIAS: &str = "propertyAlias";
const PROPERTY_VALUES: &str = "propertyValues";

/// One timestamp-quality-value point as the ingestion carries it: the variant the action names,
/// the instant it stamps and the quality it states, each rendered for this message.
fn ingested_value(
    value: &AssetPropertyValue,
    parameters: &Parameters,
) -> Result<Value, NoEntries> {
    let timestamp = ingested_timestamp(value, parameters)?;
    // The value travels as the action spelled it, so IoT SiteWise judges a value outside the
    // three it names; only the rendering is this engine's.
    let quality = rendered_member(value.quality.as_deref(), "quality", parameters)?;
    let mut ingested = ::serde_json::Map::new();
    ingested.insert("value".to_string(), ingested_variant(&value.value, parameters)?);
    ingested.insert("timestamp".to_string(), timestamp);
    if let Some(quality) = quality {
        ingested.insert("quality".to_string(), json!(quality));
    }
    Ok(Value::Object(ingested))
}

/// The instant one point is stamped with: "a string that contains the time in seconds since
/// epoch" and, optionally, "the nanosecond time offset".
fn ingested_timestamp(
    value: &AssetPropertyValue,
    parameters: &Parameters,
) -> Result<Value, NoEntries> {
    let seconds = parameters
        .rendered(&value.timestamp.time_in_seconds)
        .ok_or(NoEntries::Unrenderable("timeInSeconds"))?;
    let time_in_seconds = seconds
        .trim()
        .parse::<i64>()
        .map_err(|_| NoEntries::NotTheStatedType("timeInSeconds", seconds.clone()))?;
    let stated_offset = rendered_member(
        value.timestamp.offset_in_nanos.as_deref(),
        "offsetInNanos",
        parameters,
    )?;
    let mut timestamp = ::serde_json::Map::new();
    timestamp.insert("timeInSeconds".to_string(), json!(time_in_seconds));
    if let Some(offset) = stated_offset {
        let offset_in_nanos = offset
            .trim()
            .parse::<i32>()
            .map_err(|_| NoEntries::NotTheStatedType("offsetInNanos", offset.clone()))?;
        timestamp.insert("offsetInNanos".to_string(), json!(offset_in_nanos));
    }
    Ok(Value::Object(timestamp))
}

/// The value one point carries, typed as the variant the action names: the action states every
/// one as TEXT ("a string that contains the double value of the value entry"), so the rendered
/// text is read as the value that variant holds.
fn ingested_variant(
    variant: &AssetPropertyVariant,
    parameters: &Parameters,
) -> Result<Value, NoEntries> {
    match variant {
        AssetPropertyVariant::stringValue(stated) => Ok(json!({
            "stringValue": parameters
                .rendered(stated)
                .ok_or(NoEntries::Unrenderable("stringValue"))?,
        })),
        AssetPropertyVariant::integerValue(stated) => {
            let rendered = parameters
                .rendered(stated)
                .ok_or(NoEntries::Unrenderable("integerValue"))?;
            let number = rendered.trim().parse::<i32>().map_err(|_| {
                NoEntries::NotTheStatedType("integerValue", rendered.clone())
            })?;
            Ok(json!({ "integerValue": number }))
        }
        AssetPropertyVariant::doubleValue(stated) => {
            let rendered = parameters
                .rendered(stated)
                .ok_or(NoEntries::Unrenderable("doubleValue"))?;
            let number = rendered
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .ok_or_else(|| NoEntries::NotTheStatedType("doubleValue", rendered.clone()))?;
            Ok(json!({ "doubleValue": number }))
        }
        AssetPropertyVariant::booleanValue(stated) => {
            let rendered = parameters
                .rendered(stated)
                .ok_or(NoEntries::Unrenderable("booleanValue"))?;
            // "A string that contains the boolean value (`true` or `false`) of the value entry."
            let boolean = rendered.trim().parse::<bool>().map_err(|_| {
                NoEntries::NotTheStatedType("booleanValue", rendered.clone())
            })?;
            Ok(json!({ "booleanValue": boolean }))
        }
    }
}

/// What an OPTIONAL member of an entry is worth for this message, and `None` for one the action
/// does not state: the one rendering every such member goes through, so none of them can be
/// read differently.
fn rendered_member(
    stated: Option<&str>,
    member: &'static str,
    parameters: &Parameters,
) -> Result<Option<String>, NoEntries> {
    match stated {
        None => Ok(None),
        Some(stated) => parameters
            .rendered(stated)
            .map(Some)
            .ok_or(NoEntries::Unrenderable(member)),
    }
}

/// Whether `quality` is one of the three values the model names for it — the catalog
/// [`QUALITIES`] carries, read off `AssetPropertyValue$quality`'s own documentation.
///
/// Nothing here refuses on it: the value travels as the action spelled it and IoT SiteWise
/// judges it. It is published so a caller of this module can tell a quality the target will
/// take from one it will not.
#[must_use]
pub fn is_a_quality(quality: &str) -> bool {
    QUALITIES.contains(&quality)
}

/// Ingest `entries` into IoT SiteWise, signed as `session` where one was opened for the action's
/// role and with the emulator's own credential otherwise.
///
/// `Err` is what was NOT written, worded by whatever refused it — IoT SiteWise's own message,
/// which is what the rule's `errorAction` reports. An entry the target reports as refused is a
/// failure of the action even when its siblings landed: the action was asked to write it and
/// nothing of it was stored.
pub async fn batch_put(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: Option<&RoleSession>,
    entries: &[Value],
) -> Result<(), NotIngested> {
    let callback = ctx.callback();
    for batch in entries.chunks(MAX_ENTRIES_PER_CALL) {
        let refused = ::service_common::iotsitewise_client::batch_put_asset_property_value(
            callback,
            region,
            session.map(RoleSession::credential),
            batch,
        )
        .await
        .map_err(|message| NotIngested {
            addressed: addressed(batch.first()),
            message,
        })?;
        // "A list of the errors (if any) associated with the batch put request. Each error entry
        // contains the entryId of the entry that failed": the entry it names is the one nothing
        // was written for, so that is the resource the failure reports.
        if let Some(refused) = refused.first() {
            return Err(NotIngested {
                addressed: addressed(
                    batch
                        .iter()
                        .find(|entry| member_of(entry, ENTRY_ID) == Some(&refused.entry_id)),
                ),
                message: refused.error_message.clone(),
            });
        }
    }
    Ok(())
}

/// The text member `member` of one rendered entry, and `None` for an entry carrying none.
fn member_of<'a>(entry: &'a Value, member: &str) -> Option<&'a str> {
    entry.get(member).and_then(Value::as_str)
}

/// The property an entry addresses, as the ACTION named it: the `assetId/propertyId` pair or the
/// alias, rendered for the message — never an ARN derived from it, because what a consumer of
/// the rule-failure report joins the failure against is the rule's own configuration.
fn addressed(entry: Option<&Value>) -> String {
    let Some(entry) = entry else {
        return String::new();
    };
    match (member_of(entry, ASSET_ID), member_of(entry, PROPERTY_ID)) {
        (Some(asset), Some(property)) => format!("{asset}/{property}"),
        _ => member_of(entry, PROPERTY_ALIAS).unwrap_or_default().to_string(),
    }
}

/// The SESSION of an action's role the ingestion is made as.
///
/// A role is never acted as directly but through a session of it, so the call is signed with the
/// credential of a session of the role the action names — which is what IoT SiteWise then
/// resolves as the caller, and so what makes its per-entry authorization the decision about
/// THAT role's policies. The session is named for the rules engine
/// ([`super::ROLE_SESSION_NAME`]), the same name a refusal of one of its actions blames, so the
/// two cannot disagree.
///
/// It lives for the ONE ingestion and is forgotten on every path out of it ([`forget`]): a
/// credential nothing holds can sign nothing. Nothing here constructs an access key id, a secret
/// or a session token, and none of them is reported to a caller, written to a file or logged.
#[derive(Clone)]
pub struct RoleSession {
    access_key_id: String,
    secret_access_key: String,
    session_token: String,
}

/// Prints the access key id, which names the credential this session is forgotten by, and never
/// its secrets.
impl ::std::fmt::Debug for RoleSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("RoleSession")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

impl RoleSession {
    /// This session's credential, as the ingestion signs with it.
    #[must_use]
    pub fn credential(&self) -> ::service_common::iotsitewise_client::CallCredential<'_> {
        ::service_common::iotsitewise_client::CallCredential {
            access_key_id: &self.access_key_id,
            secret_access_key: &self.secret_access_key,
            session_token: Some(&self.session_token),
        }
    }
}

/// How long the session one ingestion is made with lasts: `sts:AssumeRole` documents 3600
/// seconds as the default duration of a role session ("`DurationSeconds` … Default: 3600
/// seconds"), and one ingestion is made well inside it.
const SESSION_SECONDS: i32 = 3600;

/// The range `Role$MaxSessionDuration` may carry: "Minimum value of 3600. Maximum value of
/// 43200" (`UpdateRole`). A stored value outside it is not a maximum AWS could have recorded, so
/// it caps nothing and the default duration stands.
const MAX_SESSION_DURATION_RANGE: ::std::ops::RangeInclusive<i32> = 3600..=43_200;

/// Open the session the ingestion for `role_arn` is made as, or `None` when none can be opened.
///
/// `None` is an ingestion made with the credential the framework hands this emulator's handlers,
/// which is what every other in-process call between two of its services presents: a role ARN
/// this account's IAM holds no record of (it may belong to another account), no token service to
/// mint with, no credential store to mint in, or a mint the registry refused. Withholding the
/// write because the session could not be opened would withhold one AWS makes.
pub fn open<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    iam: Option<&::engine::ServiceState<super::super::rule_action_role::IamState>>,
    role_arn: &str,
) -> Option<RoleSession> {
    use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

    let account = ::service_common::arn::parse(role_arn)?.account.to_string();
    // The role as IAM holds it: an ARN this account has no record of is a role nothing can be
    // shown about, so no session of it is opened.
    let (role_arn, role_id, max_session_duration) = {
        let held = iam?.lock();
        let role = held.roles.values().find(|role| role.arn == role_arn)?;
        (
            role.arn.clone(),
            role.role_id.clone(),
            role.max_session_duration
                .filter(|duration| MAX_SESSION_DURATION_RANGE.contains(duration))
                .unwrap_or(SESSION_SECONDS),
        )
    };
    let registry = sts_store::service_state(engine)?;
    let identity = sts_store::Identity {
        user_id: format!("{role_id}:{}", super::ROLE_SESSION_NAME),
        account,
        // The session ARN the called service resolves and a refusal of the call names, shaped by
        // the tree's one reading of an assumed-role session's principal.
        arn: ::service_common::iam_role::assumed_role_session_arn(
            &role_arn,
            super::ROLE_SESSION_NAME,
        ),
    };
    let request = sts_store::NewSession {
        role_arn: Some(role_arn),
        role_id: Some(role_id),
        ..sts_store::NewSession::new(
            identity,
            sts_store::SessionKind::AssumedRole,
            SESSION_SECONDS.min(max_session_duration),
        )
    };
    let minted = sts_store::mint_role_session(
        engine,
        ctx.credential_store(),
        &registry,
        ::std::time::SystemTime::now(),
        request,
    )
    .ok()?;
    Some(RoleSession {
        access_key_id: minted.credentials.access_key_id,
        secret_access_key: minted.credentials.secret_access_key,
        session_token: minted.credentials.session_token,
    })
}

/// Forget the session one ingestion was minted, in both stores that held it: the credential store
/// (so a request presenting it no longer verifies) and the token service's own registry (so it
/// names no identity either).
pub fn forget<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    session: Option<RoleSession>,
) {
    use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

    let Some(session) = session else {
        return;
    };
    let credentials = ctx.credential_store();
    sts_store::forget_audited_session(engine, &session.access_key_id);
    if let Some(registry) = sts_store::service_state(engine) {
        registry.lock().discard(&session.access_key_id, credentials);
        return;
    }
    let _ = credentials.delete(&session.access_key_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::AssetPropertyTimestamp;

    /// The topic every row below publishes to, and the message it publishes.
    const TOPIC: &str = "sim2real/line-7/reading";
    const PAYLOAD: &str = r#"{"entry":"e-1","asset":"a-1","prop":"p-1","reading":100.375,
        "sec":1760000000,"nanos":250000000,"grade":"UNCERTAIN","count":42,"on":true,
        "label":"warm","empty":null}"#;

    /// An action with one entry addressing the pair, carrying one value of `variant`.
    fn action(variant: AssetPropertyVariant, quality: Option<&str>) -> IotSiteWiseAction {
        IotSiteWiseAction {
            role_arn: "arn:aws:iam::123456789012:role/rule-sitewise-writer".to_string(),
            put_asset_property_value_entries: vec![PutAssetPropertyValueEntry {
                entry_id: Some("${entry}".to_string()),
                asset_id: Some("${asset}".to_string()),
                property_id: Some("${prop}".to_string()),
                property_alias: None,
                property_values: vec![AssetPropertyValue {
                    value: variant,
                    timestamp: AssetPropertyTimestamp {
                        time_in_seconds: "${sec}".to_string(),
                        offset_in_nanos: Some("${nanos}".to_string()),
                    },
                    quality: quality.map(str::to_string),
                }],
            }],
        }
    }

    /// RULE: every member of an entry is rendered over the published message and then read as
    /// the type its variant states, so a payload's own value, instant and quality are what the
    /// entry carries; a member that renders to nothing and one that renders to text of another
    /// type each ingest nothing.
    #[test]
    fn an_entry_is_each_member_rendered_over_the_message() {
        // The rows differ along the VARIANT the action names and the kind of text each renders
        // to: a fraction, a whole number, a boolean, a string, a literal, text that is no value
        // of the variant, and an attribute the message does not carry.
        let rows: &[(&str, AssetPropertyVariant, Result<Value, NoEntries>)] = &[
            (
                "a double from the payload",
                AssetPropertyVariant::doubleValue("${reading}".to_string()),
                Ok(json!({"doubleValue": 100.375})),
            ),
            (
                "a double stated as a literal",
                AssetPropertyVariant::doubleValue("1.5".to_string()),
                Ok(json!({"doubleValue": 1.5})),
            ),
            (
                "an integer from the payload",
                AssetPropertyVariant::integerValue("${count}".to_string()),
                Ok(json!({"integerValue": 42})),
            ),
            (
                "a boolean from the payload",
                AssetPropertyVariant::booleanValue("${on}".to_string()),
                Ok(json!({"booleanValue": true})),
            ),
            (
                "a string from the payload",
                AssetPropertyVariant::stringValue("${label}".to_string()),
                Ok(json!({"stringValue": "warm"})),
            ),
            (
                "arithmetic over the payload",
                AssetPropertyVariant::doubleValue("${reading * 2}".to_string()),
                Ok(json!({"doubleValue": 200.75})),
            ),
            (
                "a double the message has no value for",
                AssetPropertyVariant::doubleValue("${absent}".to_string()),
                Err(NoEntries::Unrenderable("doubleValue")),
            ),
            (
                "a double that renders to text",
                AssetPropertyVariant::doubleValue("${label}".to_string()),
                Err(NoEntries::NotTheStatedType(
                    "doubleValue",
                    "warm".to_string(),
                )),
            ),
            (
                "an integer that renders to a fraction",
                AssetPropertyVariant::integerValue("${reading}".to_string()),
                Err(NoEntries::NotTheStatedType(
                    "integerValue",
                    "100.375".to_string(),
                )),
            ),
            (
                "a boolean that renders to a number",
                AssetPropertyVariant::booleanValue("${count}".to_string()),
                Err(NoEntries::NotTheStatedType(
                    "booleanValue",
                    "42".to_string(),
                )),
            ),
        ];
        let parameters = Parameters::of(TOPIC, PAYLOAD.as_bytes());
        for (case, variant, expected) in rows {
            let actual = ingested_entries(&action(variant.clone(), Some("${grade}")), &parameters)
                .map(|entries| entries[0][PROPERTY_VALUES][0]["value"].clone());
            match expected {
                Ok(value) => assert_eq!(
                    actual.as_ref().ok(),
                    Some(value),
                    "case {case:?}: expected {value:?}, got {actual:?}"
                ),
                Err(reason) => assert_eq!(
                    actual.as_ref().err(),
                    Some(reason),
                    "case {case:?}: expected {reason:?}, got {actual:?}"
                ),
            }
        }
    }

    /// RULE: the entry addresses the property the rendered members name, carries the instant and
    /// the quality the message supplies, and defaults its `entryId` to a fresh UUID when the
    /// action states none.
    #[test]
    fn the_entry_addresses_the_property_the_message_names() {
        let parameters = Parameters::of(TOPIC, PAYLOAD.as_bytes());
        let entries = ingested_entries(
            &action(
                AssetPropertyVariant::doubleValue("${reading}".to_string()),
                Some("${grade}"),
            ),
            &parameters,
        )
        .expect("every member of the entry renders");
        let entry = &entries[0];
        assert_eq!(
            (
                member_of(entry, ENTRY_ID),
                member_of(entry, ASSET_ID),
                member_of(entry, PROPERTY_ID)
            ),
            (Some("e-1"), Some("a-1"), Some("p-1")),
            "case \"the pair the payload names\": got {entry}"
        );
        let value = &entry[PROPERTY_VALUES][0];
        assert_eq!(
            value["timestamp"],
            json!({"timeInSeconds": 1_760_000_000, "offsetInNanos": 250_000_000}),
            "case \"the instant the payload carries\": got {value}"
        );
        assert_eq!(
            value["quality"],
            json!("UNCERTAIN"),
            "case \"the quality the payload carries\": got {value}"
        );
        assert!(
            is_a_quality("UNCERTAIN") && !is_a_quality("MAYBE"),
            "case \"the catalog the model names\": UNCERTAIN is a quality and MAYBE is not"
        );

        // An entry stating no id of its own: "defaults to a new UUID", one per entry.
        let mut without_id = action(
            AssetPropertyVariant::doubleValue("${reading}".to_string()),
            None,
        );
        without_id.put_asset_property_value_entries[0].entry_id = None;
        let minted: Vec<String> = [&without_id, &without_id]
            .iter()
            .map(|action| {
                member_of(
                    &ingested_entries(action, &parameters).expect("the entry renders")[0],
                    ENTRY_ID,
                )
                .unwrap_or_default()
                .to_string()
            })
            .collect();
        assert_eq!(
            minted[0].len(),
            36,
            "case \"the defaulted entryId\": expected the 36-character UUID form, got {:?}",
            minted[0]
        );
        assert_ne!(
            minted[0], minted[1],
            "case \"two defaulted entryIds\": each entry gets its own, got {:?} twice",
            minted[0]
        );
    }

    /// One row of the addressing table: what the case is, and the `assetId`, `propertyId` and
    /// `propertyAlias` the entry states.
    type AddressingRow<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);

    /// RULE: an entry that names neither an `(assetId, propertyId)` pair nor a `propertyAlias`
    /// addresses no asset property, so nothing is ingested for it.
    #[test]
    fn an_entry_addressing_no_property_ingests_nothing() {
        let parameters = Parameters::of(TOPIC, PAYLOAD.as_bytes());
        let rows: &[AddressingRow<'_>] = &[
            ("the pair", Some("${asset}"), Some("${prop}"), None),
            ("an alias", None, None, Some("/line/${prop}")),
            ("the assetId alone", Some("${asset}"), None, None),
            ("the propertyId alone", None, Some("${prop}"), None),
            ("neither form", None, None, None),
        ];
        for (case, asset, property, alias) in rows {
            let mut stated = action(
                AssetPropertyVariant::doubleValue("${reading}".to_string()),
                None,
            );
            let entry = &mut stated.put_asset_property_value_entries[0];
            entry.asset_id = asset.map(str::to_string);
            entry.property_id = property.map(str::to_string);
            entry.property_alias = alias.map(str::to_string);
            let addressed = asset.is_some() && property.is_some() || alias.is_some();
            let actual = ingested_entries(&stated, &parameters);
            assert_eq!(
                actual.is_ok(),
                addressed,
                "case {case:?}: expected addressed={addressed}, got {actual:?}"
            );
        }
    }
}
