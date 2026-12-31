// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-wickr-wickradminapi service.
//!
//! The network is this service's primary resource: users and security groups are
//! nested under one, which is why both are keyed by `networkId` here and why
//! deleting a network drops its whole subtree.
//!
//! Besides the store itself this module holds the few helpers more than one
//! operation needs — id minting, the opaque pagination token codec, the clock,
//! and the two content-derived user identifiers — so the per-operation files in
//! `ops/` share one implementation instead of three copies.

use std::collections::{BTreeMap, BTreeSet};

/// The bot accounts of a network: the record, the id minting and the view every
/// operation that reports a bot answers from.
mod bots;
/// The tag set of a network: resolving the ARN that names one, and the form a read of
/// the set reports it in.
mod network_tags;
/// The password policy a security group imposes on the accounts created under it.
mod password_policy;

pub use bots::*;
pub use network_tags::*;
pub use password_policy::*;

/// The first `networkId` a store mints.
///
/// `NetworkId` is `^[0-9]{8}$` (exactly 8 digits), so ids run from 10000000 to
/// 99999999: starting at the low end of the 8-digit range keeps every minted id
/// inside the pattern without relying on leading zeros.
const FIRST_NETWORK_ID: u32 = 10_000_000;

/// The last `networkId` the 8-digit `NetworkId` pattern can express.
const LAST_NETWORK_ID: u32 = 99_999_999;

/// The largest `userId` the modelled `UserId` (len 1..10, `^[0-9]+$`) can express.
const LAST_USER_ID: u64 = 9_999_999_999;

/// The longest name a network may carry, from the
/// `CreateNetworkRequest$networkName` documentation: "Must be between 1 and 20
/// characters."
pub const NETWORK_NAME_MAX_CHARS: usize = 20;

/// The shortest name a network may carry.
///
/// RECORDED behaviour, since the member documentation states only the upper end
/// of the range the service enforces: the recorded wire refuses a
/// three-character name as an invalid name while longer names are created, so the
/// lower end the service enforces sits above three. This is the least restrictive
/// bound consistent with that recording — no name is refused for being short
/// unless the service is known to refuse it — and it is the one part of the name
/// rule the documentation does not corroborate, so a later recording that creates
/// a shorter name moves it.
pub const NETWORK_NAME_MIN_CHARS: usize = 4;

/// The characters a name may carry besides a letter or a digit of any script.
///
/// RECORDED behaviour: the recorded wire CREATES a network whose name carries a
/// period beside letters, digits and a space, so the separators a name is built
/// from include ordinary name punctuation and not only the two joiners. Every
/// other class of character — a symbol, a control character, a line break, a
/// pictograph — is still outside every name this API is known to accept.
pub const NETWORK_NAME_EXTRA_CHARS: [char; 4] = [' ', '-', '_', '.'];

/// Why a `networkName` was refused.
///
/// The service names the member in `ErrorDetail$field` and states this one fixed
/// sentence in `ErrorDetail$reason` for every network name it will not accept —
/// whichever part of the name rule the value broke — so the reason carries no
/// part of the submitted value, neither its length nor the character that made it
/// invalid. It is [`name_invalid_reason`]'s sentence for the spelling this API
/// names that member by on its own wire ("Network Name").
pub const NETWORK_NAME_INVALID_REASON: &str = "Network Name is not a valid name";

/// The member a refusal of a submitted username names in `ErrorDetail$field`: the
/// `username` the request carried.
///
/// Shared by every operation that refuses one, so the two that create an account
/// of a network cannot name the member differently.
pub const USERNAME_FIELD: &str = "username";

/// Why a `username` was refused: an account of the network already holds it.
///
/// `username` "must be unique within the network", and the service states this one
/// fixed sentence as the reason whenever the submitted name is not available to a
/// new account. RECORDED behaviour, the model stating no reason text: like
/// [`NETWORK_NAME_INVALID_REASON`] it is ENTIRELY fixed text, carrying neither the
/// submitted username nor the id of the network, so a refusal discloses nothing
/// about which name the network already holds or which account holds it.
pub const USERNAME_UNAVAILABLE_REASON: &str = "username is unavailable";

/// The member a refusal of a submitted security group id names in
/// `ErrorDetail$field`: the `groupId` the request carried.
///
/// Shared by every operation that refuses one, so no two operations taking a
/// security group id can name the member differently.
pub const GROUP_ID_FIELD: &str = "groupId";

/// Why a `groupId` was refused: the request named no security group at all.
///
/// RECORDED behaviour, the model marking the member optional and stating no
/// reason text: an update of a bot has to restate the group the bot is assigned
/// to, so a request that names none cannot be applied. Like
/// [`USERNAME_UNAVAILABLE_REASON`] it is ENTIRELY fixed text — it names neither
/// the network, nor the account, nor any id — so only the `field` beside it
/// ([`GROUP_ID_FIELD`]) comes from the request shape.
pub const SECURITY_GROUP_ID_REQUIRED_REASON: &str = "Security group id is required";

/// The security group id `value` names, or `None` when it names none.
///
/// `GenericString`'s `^[\S\s]*$` matches every string, including the empty one,
/// so the model expresses no part of this and the service owns all of it: a
/// value naming a group carries at least one non-whitespace character. An absent
/// member and one carrying nothing but padding name the same thing — no group —
/// so an operation that has to be given one refuses both the same way. The id
/// itself is handed back as the request wrote it, since which group it names is
/// the store's answer and not this function's.
pub fn named_security_group(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

/// Whether `name` is a name at all, by the one rule this API applies to every
/// member it calls a name.
///
/// The members that carry a name are modelled as strings whose `^[\S\s]*$`
/// matches everything, so the model expresses no part of this rule and the
/// service owns all of it: a name is non-empty, is built from letters, digits and
/// [`NETWORK_NAME_EXTRA_CHARS`] alone, and neither starts nor ends with a space
/// (which also rules out a name that is only spaces). Anything else — a symbol, a
/// control character or line break, padding, the empty string — is not a name.
///
/// A letter or digit of ANY script counts, which the recorded wire corroborates
/// in neither direction: it carries only names of ASCII letters, digits and these
/// separators. Treating a letter as a letter whatever its script is the reading
/// that refuses nothing the recording shows accepted, so the characters this
/// turns down are exactly those no name is known to be built from — symbols and
/// control characters.
///
/// The LENGTH window is not part of this rule: it is stated per member, by the
/// member's own documentation ([`network_name_is_valid`] applies the one
/// `networkName` documents), because no such window is documented or recorded for
/// the name of a person.
pub fn name_is_valid(name: &str) -> bool {
    if name.is_empty() || name.starts_with(' ') || name.ends_with(' ') {
        return false;
    }
    name.chars()
        .all(|c| c.is_alphanumeric() || NETWORK_NAME_EXTRA_CHARS.contains(&c))
}

/// Whether `name` is a name a network may be created with: a name
/// ([`name_is_valid`]) of [`NETWORK_NAME_MIN_CHARS`] to
/// [`NETWORK_NAME_MAX_CHARS`] characters.
///
/// The length is counted in characters, not bytes, as the member documentation
/// states it.
pub fn network_name_is_valid(name: &str) -> bool {
    let length = name.chars().count();
    (NETWORK_NAME_MIN_CHARS..=NETWORK_NAME_MAX_CHARS).contains(&length) && name_is_valid(name)
}

/// Why a value this API calls a name was refused, for a member whose refusal
/// names the member itself: `<member> is not a valid name`.
///
/// RECORDED behaviour, the model stating no reason text: the sentence is the one
/// shape for every such member — only the member's own name varies, and it is
/// stated in the spelling this API names that member by (the modelled member name
/// for a user's first and last name; "Network Name" for `networkName`, which is
/// why [`NETWORK_NAME_INVALID_REASON`] is written out). It carries no part of the
/// submitted value, so a refusal discloses nothing about what was sent.
pub fn name_invalid_reason(member: &str) -> String {
    format!("{member} is not a valid name")
}

/// The modelled `ValidationError` refusing one input member.
///
/// A field-level refusal is reported as its `reasons` list — one `ErrorDetail`
/// naming the rejected member and stating why it was refused — and nothing else:
/// `ValidationError$message` is left unset, so the body of this error class
/// carries no envelope sentence beside the per-field detail. Shared by every
/// operation that refuses a member, so they cannot disagree about the shape of
/// that body.
pub fn field_validation_error(field: &str, reason: &str) -> crate::ops::types::ValidationError {
    crate::ops::types::ValidationError {
        reasons: Some(vec![crate::ops::types::ErrorDetail {
            field: Some(field.to_string()),
            reason: Some(reason.to_string()),
        }]),
        message: None,
    }
}

/// The id of the security group every new network is seeded with.
///
/// A network has to have at least one security group for `BatchCreateUser` to
/// reference, and a real Wickr network is created with its default group already
/// present.
///
/// RECORDED behaviour decides its WIDTH: `SecurityGroup$id` is a `GenericString`
/// the model constrains in no way, and the ids the wire carries are wide values
/// rather than the first few of a 1-based counter, so the group id space of this
/// service is the same eight-digit space a `networkId` is drawn from and the
/// seeded group takes its low end ([`FIRST_SECURITY_GROUP_ID`] mints from one
/// past it).
pub const DEFAULT_SECURITY_GROUP_ID: &str = "10000000";

/// The name of that seeded group.
///
/// RECORDED behaviour, the model naming no name for it: the wire reports the
/// group a network is created with under this name, in lower case.
pub const DEFAULT_SECURITY_GROUP_NAME: &str = "default";

/// `UserStatus.PENDING` (1): "The user has been invited to the network but has
/// not yet accepted their invitation." The other value `UserStatus` declares,
/// ACTIVE (2), is set by the operation that accepts an invitation, which this
/// slice does not implement, so nothing here reports it.
pub const USER_STATUS_PENDING: i32 = 1;

/// The most users one `BatchCreateUser` call may carry.
///
/// `BatchCreateUserRequest$users` carries no `@length`, so without a cap the work
/// one request does is chosen entirely by the caller. This is the emulator's own
/// server-side batch limit, not a value the model states; a larger batch is
/// refused with the modelled `ValidationError` naming `users`, the way AWS batch
/// APIs refuse an over-long batch rather than accepting it.
pub const MAX_BATCH_USERS: usize = 100;

/// The most items one page of a listing may carry.
///
/// Neither `maxResults` member carries a `@range`, so this is the emulator's own
/// server-side page cap: a request asking for more (or for none at all) is served
/// one page of at most this many items plus a `nextToken`, so no single request
/// can make a listing serialize the whole store.
pub const MAX_PAGE_SIZE: usize = 100;

/// `Network$migrationState` for a network the service reports the SSO redirect
/// URI migration as finished for.
///
/// The model documents the value set — "0 (not started), 1 (in progress), or 2
/// (completed)" — and RECORDED behaviour decides which of the three a network
/// this API created carries: the wire reports the completed state for a network
/// that has just been created, the migration wizard having nothing left to do on
/// a network whose SSO redirect URI is the one it was created with. Nothing in
/// this service runs that wizard, so no other value is reachable and a read
/// reports this one for every live network.
pub const MIGRATION_STATE_COMPLETED: i32 = 2;

/// `Network$standing` for a network that exists and is usable.
///
/// The model documents `standing` as "the current standing or status of the
/// network" without enumerating values, so this is RECORDED behaviour: the wire
/// reports this value for a freshly created, usable network. This emulator
/// reports ONE stable value for every live network rather than inventing
/// transitions it cannot ground.
pub const NETWORK_STANDING_GOOD: i32 = 2;

/// The tag set a network comes into being with: the pairs the create asked to
/// apply and nothing else.
///
/// `NetworkTags` is "a map of tag keys and values associated with a Wickr network"
/// and the tagging operations report that map, so every entry in it is one a
/// caller put there: the service sets no key of its own, and what names the
/// network is `Network$networkArn`, not an entry inside its tags.
pub fn created_network_tags(
    requested: Option<::std::collections::HashMap<String, String>>,
) -> BTreeMap<String, String> {
    requested.unwrap_or_default().into_iter().collect()
}

/// Length of the premium free trial, in days.
///
/// AWS documents the Wickr premium free trial as a 30-day trial (AWS Wickr
/// Administration Guide, "Premium free trial"), so a network created with
/// `enablePremiumFreeTrial` expires its trial 30 days after it was created.
pub const PREMIUM_FREE_TRIAL_DAYS: i64 = 30;

/// Seconds in a day, for the free-trial arithmetic above.
const SECONDS_PER_DAY: i64 = 86_400;

/// The region an ARN carries when the request is unsigned and so names none.
const DEFAULT_REGION: &str = "us-east-1";

/// The fixed text this API refuses a `networkId` the caller cannot be served a
/// network of this account for.
///
/// It carries no variable part: the refusal names neither the member nor the
/// value, so it says nothing about whether a network with that id exists. One
/// sentence, and one class around it — the permission class — wherever the
/// denial is taken: a label this API will not place at all is denied at the
/// boundary in front of the read ([`crate::service::network_ownership`]), and a
/// well-formed id that places as no network of this account is refused by the
/// read itself ([`crate::ops::get_network`]). The caller's credentials were
/// accepted in both, so neither is an authentication refusal.
pub const ACCESS_DENIED_MESSAGE: &str = "Access Denied";

/// The fixed text this API answers for a request naming a network it cannot
/// resolve: a `networkId` it can place as a network of this account that is gone —
/// the deletion `DeleteNetwork` initiated has happened — or an ARN that names no
/// network of this account at all. It names neither the id nor the ARN, so the
/// sentence is one value for every such request.
pub const NETWORK_GONE_MESSAGE: &str = "Network not found";

/// The fixed text this API answers for a `groupId` naming no security group of
/// the network the request named. It names no id either.
pub const SECURITY_GROUP_GONE_MESSAGE: &str = "Security group not found";

/// The fixed text this API refuses a READ of one security group it cannot
/// resolve to a group with — whatever became of the network around it.
///
/// RECORDED behaviour, the model stating no sentence for it: like
/// [`NETWORK_GONE_MESSAGE`] it is ENTIRELY fixed text, naming neither the
/// `groupId` nor the `networkId` the request carried nor the state of the network
/// behind it, so the refusal discloses nothing about what the account holds or
/// used to hold. Shared, so no operation reporting one security group can word it
/// differently.
pub const SECURITY_GROUP_READ_REFUSED_MESSAGE: &str = "invalid security group request";

/// The fixed text this API answers for a `botId` naming no bot of the network the
/// request named.
pub const BOT_GONE_MESSAGE: &str = "Bot not found";

/// The fixed text this API answers for a `userId` naming no user of the network
/// the request named. Like [`BOT_GONE_MESSAGE`] it names no id, so it says
/// nothing about what else the network holds.
///
/// The model's own `GetUser` example states this sentence for the not-found class
/// (`smithy_query(query="operation",operation="GetUser")` names
/// `ResourceNotFoundError` at HTTP 404 for it).
pub const USER_GONE_MESSAGE: &str = "User not found";

/// The fixed text the TAG surface (`/tags/{arn}`) answers for an ARN naming no
/// network of this account.
///
/// RECORDED behaviour: that surface states the resource it could not resolve in
/// resource-oriented words rather than naming the network behind the ARN, so it
/// is a sentence of its own and not [`NETWORK_GONE_MESSAGE`], which stays the
/// answer of the `/networks/{networkId}` readers. It carries no part of the
/// submitted ARN.
pub const TAG_RESOURCE_GONE_MESSAGE: &str = "Resource was not found";

/// How a `networkId` a request named resolves for the caller, which is what the
/// admin API decides before it reports anything about the network behind it.
///
/// A read of one network is answered from this three-way answer rather than from
/// a bare map lookup, so an id the caller cannot be shown to own is never
/// answered with a statement about whether a network holds it. Which answer each
/// resolution gets is decided in one place per reader — for a read of one network,
/// `crate::ops::get_network::network_or_refusal`.
#[derive(Debug)]
pub enum NetworkAccess<'a> {
    /// A network this account owns, which the caller may read.
    Owned(&'a NetworkRecord),
    /// A network this account owned and has deleted: the id can still be placed,
    /// and there is no network left behind it.
    Deleted,
    /// An id this store cannot place as a network of this account at all.
    Unplaceable,
}

/// One stored network — every member of the modelled `Network` shape plus the
/// tag set a read of one reports, so `GetNetwork` and `ListNetworks` read the
/// same record rather than each recomputing half of it.
#[derive(Debug, Clone)]
pub struct NetworkRecord {
    pub network_id: String,
    pub network_name: String,
    pub access_level: String,
    pub aws_account_id: String,
    pub network_arn: String,
    pub standing: i32,
    pub free_trial_expiration: Option<String>,
    pub migration_state: i32,
    pub encryption_key_arn: Option<String>,
    /// The network's tags, by key. Starts as the pairs the create asked to apply
    /// ([`created_network_tags`]) and is what the tagging operations change: every
    /// entry is a caller's own, the service setting none of its own.
    pub tags: BTreeMap<String, String>,
}

/// One stored user of one network.
#[derive(Debug, Clone)]
pub struct UserRecord {
    pub user_id: String,
    pub username: String,
    pub uname: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub security_group_ids: Vec<String>,
    pub is_admin: bool,
    pub suspended: bool,
    pub status: i32,
    pub invite_code: String,
    /// Invite-code lifetime in days, as the request gave it; `None` means the
    /// code does not expire.
    pub invite_code_ttl: Option<i32>,
    pub code_validation: Option<bool>,
    /// When the user was created, in epoch seconds — the base the invite-code
    /// expiry is measured from.
    pub created_at: i64,
}

impl UserRecord {
    /// Whether this user's invite code has expired *as of `now`*.
    ///
    /// Derived from the stored creation instant and TTL on every read, so no
    /// reporting operation has to write to keep it current.
    pub fn invite_expired_at(&self, now: i64) -> bool {
        self.invite_code_ttl
            .is_some_and(|ttl| now >= self.created_at.saturating_add(i64::from(ttl) * SECONDS_PER_DAY))
    }
}

/// `Setting$type` for a setting the model types as `Boolean`. `Setting$type` is
/// "the data type of the setting value (e.g., 'boolean', 'string', 'number')".
const SETTING_TYPE_BOOLEAN: &str = "boolean";

/// `Setting$type` for a setting the model types as a string or as an enum of
/// strings.
const SETTING_TYPE_STRING: &str = "string";

/// `Setting$type` for a setting whose value is a WHOLE NUMBER — the mode a
/// network's read-receipt status names.
///
/// RECORDED behaviour, `Setting$type` enumerating only "e.g., 'boolean',
/// 'string', 'number'": the recorded wire types the read-receipt mode `int`, so
/// that is the spelling this API publishes for an integral setting value.
const SETTING_TYPE_INT: &str = "int";

/// The modes `ReadReceiptConfig$status` names, in the order the model's `Status`
/// enum declares them (`smithy_query(query="shape",shape="Status")`: DISABLED,
/// ENABLED, FORCE_ENABLED).
///
/// The POSITION of a status in this list is the mode number the settings
/// projection reports it as, which is how the recorded wire reports the setting:
/// DISABLED as 0, ENABLED as 1, FORCE_ENABLED as 2.
pub const READ_RECEIPT_STATUSES: [&str; 3] = ["DISABLED", "ENABLED", "FORCE_ENABLED"];

/// `ReadReceiptConfig$status` for a network nobody has configured: the first mode
/// the model declares, which is the one a network reports until an administrator
/// turns read receipts on.
pub const READ_RECEIPT_STATUS_DEFAULT: &str = READ_RECEIPT_STATUSES[0];

/// The mode number `status` names, or `None` when it names no mode the model
/// declares.
///
/// One place, so the projection and anything judging a submitted status cannot
/// disagree about which numbers the modes are.
#[must_use]
pub fn read_receipt_mode(status: &str) -> Option<i32> {
    READ_RECEIPT_STATUSES
        .iter()
        .position(|mode| *mode == status)
        .and_then(|index| i32::try_from(index).ok())
}

/// `ConsentPopupConfig$closeButtonLabel`: "Defaults to \"Acknowledge\" if not
/// provided."
pub const CONSENT_POPUP_CLOSE_BUTTON_LABEL_DEFAULT: &str = "Acknowledge";

/// The `optionName` of `NetworkSettings$enableClientMetrics`.
const OPTION_ENABLE_CLIENT_METRICS: &str = "enableClientMetrics";

/// The `optionName` of `ReadReceiptConfig$status`, under the
/// `NetworkSettings$readReceiptConfig` member that carries it: a leaf of a nested
/// configuration is named by its path, so one flat list can report every setting.
const OPTION_READ_RECEIPT_STATUS: &str = "readReceiptConfig.status";

/// The `optionName` of `NetworkSettings$dataRetention`.
const OPTION_DATA_RETENTION: &str = "dataRetention";

/// The `optionName` of `NetworkSettings$enableTrustedDataFormat`.
const OPTION_ENABLE_TRUSTED_DATA_FORMAT: &str = "enableTrustedDataFormat";

/// The `optionName` of `NetworkSettings$consentPopup`.
///
/// The popup is ONE setting named by that member, whose value is the popup
/// document: `Setting$value` is "the current value of the setting as a string",
/// so a setting whose value is a structure carries it serialized as JSON
/// ([`consent_popup_document`]) rather than as one entry per leaf.
const OPTION_CONSENT_POPUP: &str = "consentPopup";

/// `ConsentPopupConfig$enabled`, as the popup document names it.
const POPUP_MEMBER_ENABLED: &str = "enabled";

/// `ConsentPopupConfig$header`, as the popup document names it.
const POPUP_MEMBER_HEADER: &str = "header";

/// `ConsentPopupConfig$content`, as the popup document names it.
const POPUP_MEMBER_CONTENT: &str = "content";

/// `ConsentPopupConfig$closeButtonLabel`, as the popup document names it.
const POPUP_MEMBER_CLOSE_BUTTON_LABEL: &str = "closeButtonLabel";

/// One network's network-level settings — every leaf of the modelled
/// `NetworkSettings` shape, flattened, so the operation that writes them and the
/// one that reports them share a single record.
///
/// Every leaf is optional: a setting has a value once something gives it one, and
/// a setting nothing has given a value is not part of the network's settings at
/// all. [`Default`] is what a network is created with.
#[derive(Debug, Clone)]
pub struct NetworkSettingsRecord {
    pub enable_client_metrics: Option<bool>,
    pub read_receipt_status: Option<String>,
    pub data_retention: Option<bool>,
    pub enable_trusted_data_format: Option<bool>,
    pub consent_popup_enabled: Option<bool>,
    pub consent_popup_header: Option<String>,
    pub consent_popup_content: Option<String>,
    pub consent_popup_close_button_label: Option<String>,
}

/// The network-level settings a network is created with: sending anonymized
/// client metrics "for service improvement and troubleshooting" is on, an
/// administrator turns it off, and read receipts are at the first mode the
/// model's `Status` enum declares.
///
/// Nothing else is set. Each remaining setting belongs to a feature that is
/// configured per network — a retention bot, an OpenTDF configuration, a consent
/// popup — so until one is configured the network has no value for it to report.
impl Default for NetworkSettingsRecord {
    fn default() -> Self {
        Self {
            enable_client_metrics: Some(true),
            read_receipt_status: Some(READ_RECEIPT_STATUS_DEFAULT.to_string()),
            data_retention: None,
            enable_trusted_data_format: None,
            consent_popup_enabled: None,
            consent_popup_header: None,
            consent_popup_content: None,
            consent_popup_close_button_label: None,
        }
    }
}

impl NetworkSettingsRecord {
    /// Apply the settings a request carries to this record, member by member.
    ///
    /// Every member of `NetworkSettings` is optional, so a request names only the
    /// settings it wants changed: a member it leaves out — at any depth — keeps
    /// the value already stored, and a setting it has never named stays unset.
    /// `ConsentPopupConfig$enabled` is the one required member, so a request that
    /// carries the popup at all states whether it is displayed.
    pub fn merge(&mut self, requested: &crate::ops::types::NetworkSettings) {
        if let Some(enabled) = requested.enable_client_metrics {
            self.enable_client_metrics = Some(enabled);
        }
        if let Some(status) = requested
            .read_receipt_config
            .as_ref()
            .and_then(|config| config.status.as_ref())
        {
            self.read_receipt_status = Some(status.clone());
        }
        if let Some(retention) = requested.data_retention {
            self.data_retention = Some(retention);
        }
        if let Some(trusted) = requested.enable_trusted_data_format {
            self.enable_trusted_data_format = Some(trusted);
        }
        let Some(popup) = requested.consent_popup.as_ref() else {
            return;
        };
        self.consent_popup_enabled = Some(popup.enabled);
        if let Some(header) = popup.header.as_ref() {
            self.consent_popup_header = Some(header.clone());
        }
        if let Some(content) = popup.content.as_ref() {
            self.consent_popup_content = Some(content.clone());
        }
        match popup.close_button_label.as_ref() {
            Some(label) => self.consent_popup_close_button_label = Some(label.clone()),
            // A popup configured without a label is displayed with the one
            // `ConsentPopupConfig$closeButtonLabel` documents as its default, so
            // that is the value the setting takes.
            None => {
                self.consent_popup_close_button_label
                    .get_or_insert_with(|| CONSENT_POPUP_CLOSE_BUTTON_LABEL_DEFAULT.to_string());
            }
        }
    }

    /// This record as the modelled `SettingsList`: one `Setting` per setting of
    /// `NetworkSettings` the network has a value for, named by the MEMBER that
    /// carries it, in the order the model declares the members.
    ///
    /// `Setting$value` is a string whatever the setting's type, and "boolean values
    /// are represented as 'true' or 'false'" (`Setting$value` documentation): a
    /// setting the model types as a structure therefore carries that structure
    /// serialized as JSON under the member's own name, and one it types as an enum
    /// of modes carries the MODE NUMBER of the named mode
    /// ([`READ_RECEIPT_STATUSES`]), so a client reads one value per member of the
    /// shape it wrote.
    pub fn settings_view(&self) -> Vec<crate::ops::types::Setting> {
        let mut settings = Vec::new();
        if let Some(metrics) = self.enable_client_metrics {
            settings.push(boolean_setting(OPTION_ENABLE_CLIENT_METRICS, metrics));
        }
        if let Some(mode) = self
            .read_receipt_status
            .as_deref()
            .and_then(read_receipt_mode)
        {
            settings.push(int_setting(OPTION_READ_RECEIPT_STATUS, mode));
        }
        if let Some(retention) = self.data_retention {
            settings.push(boolean_setting(OPTION_DATA_RETENTION, retention));
        }
        if let Some(trusted) = self.enable_trusted_data_format {
            settings.push(boolean_setting(OPTION_ENABLE_TRUSTED_DATA_FORMAT, trusted));
        }
        if let Some(popup) = self.consent_popup_document() {
            settings.push(string_setting(OPTION_CONSENT_POPUP, &popup));
        }
        settings
    }

    /// The consent popup this network has configured, as the JSON document
    /// `consentPopup`'s setting value carries — or `None` for a network nothing has
    /// configured a popup on, which has no value for that setting at all.
    ///
    /// The document carries the members of `ConsentPopupConfig` the network holds a
    /// value for, under the member names the model declares, so a client parses the
    /// value and reads back the popup it wrote.
    fn consent_popup_document(&self) -> Option<String> {
        let mut document = ::serde_json::Map::new();
        if let Some(enabled) = self.consent_popup_enabled {
            document.insert(POPUP_MEMBER_ENABLED.to_string(), enabled.into());
        }
        for (member, value) in [
            (POPUP_MEMBER_HEADER, self.consent_popup_header.as_deref()),
            (POPUP_MEMBER_CONTENT, self.consent_popup_content.as_deref()),
            (
                POPUP_MEMBER_CLOSE_BUTTON_LABEL,
                self.consent_popup_close_button_label.as_deref(),
            ),
        ] {
            if let Some(value) = value {
                document.insert(member.to_string(), value.into());
            }
        }
        if document.is_empty() {
            return None;
        }
        Some(::serde_json::Value::Object(document).to_string())
    }
}

/// One boolean setting, rendered as the modelled `Setting`.
fn boolean_setting(option_name: &str, value: bool) -> crate::ops::types::Setting {
    crate::ops::types::Setting {
        option_name: option_name.to_string(),
        value: value.to_string(),
        r#type: SETTING_TYPE_BOOLEAN.to_string(),
    }
}

/// One whole-number setting, rendered as the modelled `Setting`: the number as
/// its decimal text, which is what `Setting$value` carries whatever the type.
fn int_setting(option_name: &str, value: i32) -> crate::ops::types::Setting {
    crate::ops::types::Setting {
        option_name: option_name.to_string(),
        value: value.to_string(),
        r#type: SETTING_TYPE_INT.to_string(),
    }
}

/// One string setting, rendered as the modelled `Setting`.
fn string_setting(option_name: &str, value: &str) -> crate::ops::types::Setting {
    crate::ops::types::Setting {
        option_name: option_name.to_string(),
        value: value.to_string(),
        r#type: SETTING_TYPE_STRING.to_string(),
    }
}

/// One stored security group of one network.
#[derive(Debug, Clone)]
pub struct SecurityGroupRecord {
    pub group_id: String,
    pub name: String,
    pub is_default: bool,
    /// When the group was last changed, in epoch seconds — what
    /// `SecurityGroup$modified` reports. A group nothing has changed since it was
    /// stored carries the instant it came into being.
    pub modified_at: i64,
    /// The group's own configuration, as the modelled `SecurityGroupSettings`.
    ///
    /// A group comes into being carrying the service's own defaults for the policy
    /// every group has one of ([`default_security_group_settings`]) — the
    /// federation mode and the two suspension thresholds — with whatever the
    /// create named written over them; every other member is optional and is not
    /// part of the group's configuration until something sets it.
    pub settings: crate::ops::types::SecurityGroupSettings,
}

/// The first group id a network's store mints.
///
/// Every network is seeded with [`DEFAULT_SECURITY_GROUP_ID`], so ids a caller's
/// create is handed start one past it and no minted id can collide with the
/// default group.
const FIRST_SECURITY_GROUP_ID: u32 = 10_000_001;

/// The last group id the eight-digit space those ids are drawn from can express.
const LAST_SECURITY_GROUP_ID: u32 = 99_999_999;

/// The values `federationMode` names, as its documentation enumerates them:
/// "0 (none), 1 (federated - all networks), 2 (restricted - only permitted
/// networks)".
pub const FEDERATION_MODES: [i32; 3] = [0, 1, 2];

/// `SecurityGroupSettings$federationMode` a group comes into being with.
///
/// RECORDED behaviour, the model documenting no default: a group created with an
/// empty settings request federates locally rather than with no network at all,
/// which is the second mode the documentation names — 1 (federated - all
/// networks) — and is the mode that sits beside the global federation the same
/// default policy enables.
pub const DEFAULT_FEDERATION_MODE: i32 = FEDERATION_MODES[1];

/// `SecurityGroupSettings$forceDeviceLockout` a group comes into being with: "the
/// number of failed login attempts before data stored on the device is reset".
///
/// RECORDED behaviour, the model documenting no default: a group created with an
/// empty settings request reports a device threshold ABOVE ONE, so a group is
/// created with a device-reset policy already in force rather than with none.
pub const DEFAULT_FORCE_DEVICE_LOCKOUT: i32 = 9;

/// `SecurityGroupSettings$lockoutThreshold` a group comes into being with: "the
/// number of failed password attempts before a user account is locked out".
///
/// RECORDED behaviour, from the same recording: it is strictly greater than
/// [`DEFAULT_FORCE_DEVICE_LOCKOUT`], which is the relation `forceDeviceLockout`
/// states ("Should be less than lockoutThreshold") — the device is reset before
/// the account is locked out.
pub const DEFAULT_LOCKOUT_THRESHOLD: i32 = 10;

/// `SecurityGroupSettings$maxTtl` a group comes into being with: the longest a
/// message lives before it is deleted from every device, in seconds (90 days).
///
/// RECORDED behaviour, the model documenting no default: a group created with an
/// empty settings request already carries a message expiry, so messages of a new
/// group expire rather than living for ever.
pub const DEFAULT_MAX_TTL_SECONDS: i64 = 7_776_000;

/// `SecurityGroupSettings$maxBor` a group comes into being with: no
/// burn-on-read window, so a message is not deleted on being read until an
/// administrator sets one.
pub const DEFAULT_MAX_BOR_SECONDS: i32 = 0;

/// `SecurityGroupSettings$maxUploadSize` a group comes into being with, in bytes
/// (1 GiB) — the largest file a member may send.
///
/// A member the model does not declare on `SecurityGroupSettings`; the wire
/// carries it beside `maxAutoDownloadSize`.
pub const DEFAULT_MAX_UPLOAD_SIZE_BYTES: i64 = 1_073_741_824;

/// `SecurityGroupSettings$maxAutoDownloadSize` a group comes into being with: the
/// larger of the two values that member documents ("Valid Values [512000
/// (low_quality), 7340032 (high_quality)]").
pub const DEFAULT_MAX_AUTO_DOWNLOAD_SIZE_BYTES: i64 = 7_340_032;

/// `ShredderSettings$intensity` a group comes into being with: one of the values
/// that member documents ("Must be one of [0, 20, 60, 100]"), the rate in
/// MB/minute the shredder runs at on a client.
pub const DEFAULT_SHREDDER_INTENSITY: i32 = 60;

/// `SecurityGroupSettings$ssoMaxIdleMinutes` and
/// `SecurityGroupSettings$maxNonSsoSessionMinutes` a group comes into being with:
/// no session bound at all ("Set to 0 to disable"), the network's own SSO
/// configuration being what imposes one.
pub const DEFAULT_SESSION_MINUTES: i32 = 0;

/// The settings every security group comes into being with: the service's whole
/// default policy, which is what a group created without naming a setting
/// carries.
///
/// `SecurityGroupSettings` is "the comprehensive configuration settings that
/// define capabilities and restrictions for members of this security group", and
/// a group is created FULLY CONFIGURED rather than empty: every capability the
/// shape names has a value from the moment the group exists, so a client can read
/// a new group's effective policy, diff it, or compute a legal next value for a
/// threshold. Every member is written out, with no `..` rest, so a member this
/// shape gains cannot silently be left out of the policy.
///
/// The two members left unset are the two the recorded wire does not carry at all
/// (`enableFileDownload` and `isAtoEnabled`): a group reports them only once
/// something sets them.
#[must_use]
pub fn default_security_group_settings() -> crate::ops::types::SecurityGroupSettings {
    crate::ops::types::SecurityGroupSettings {
        always_reauthenticate: Some(false),
        // A feature list the group carries no entry of until an administrator adds
        // one — an empty list, not an absent member.
        atak_package_values: Some(Vec::new()),
        calling: Some(default_calling_settings()),
        check_for_updates: Some(true),
        enable_atak: Some(false),
        enable_crash_reports: Some(true),
        // The two members the recorded wire does not carry: not part of the
        // default policy, and reported only once something sets them.
        enable_file_download: None,
        enable_guest_federation: Some(false),
        enable_notification_preview: Some(true),
        enable_open_access_option: Some(false),
        enable_restricted_global_federation: Some(false),
        files_enabled: Some(true),
        force_device_lockout: Some(DEFAULT_FORCE_DEVICE_LOCKOUT),
        force_open_access: Some(false),
        force_read_receipts: Some(true),
        global_federation: Some(true),
        is_ato_enabled: None,
        is_link_preview_enabled: Some(true),
        location_allow_maps: Some(true),
        location_enabled: Some(true),
        max_auto_download_size: Some(DEFAULT_MAX_AUTO_DOWNLOAD_SIZE_BYTES),
        max_bor: Some(DEFAULT_MAX_BOR_SECONDS),
        max_ttl: Some(DEFAULT_MAX_TTL_SECONDS),
        message_forwarding_enabled: Some(true),
        password_requirements: Some(default_password_requirements()),
        presence_enabled: Some(true),
        quick_responses: Some(Vec::new()),
        show_master_recovery_key: Some(true),
        shredder: Some(default_shredder_settings()),
        sso_max_idle_minutes: Some(DEFAULT_SESSION_MINUTES),
        max_non_sso_session_minutes: Some(DEFAULT_SESSION_MINUTES),
        federation_mode: Some(DEFAULT_FEDERATION_MODE),
        lockout_threshold: Some(DEFAULT_LOCKOUT_THRESHOLD),
        // The three federation allow-lists: a group permits no named network
        // until an administrator names one, which is an empty list rather than an
        // absent member.
        permitted_networks: Some(Vec::new()),
        permitted_wickr_aws_networks: Some(Vec::new()),
        permitted_wickr_enterprise_networks: Some(Vec::new()),
    }
}

/// The calling permissions a group comes into being with: every kind of call its
/// members may start is allowed, and no call is forced onto TCP.
///
/// `CallingSettings$canVideoCall` is "valid only when audio call (canStart11Call)
/// is enabled", so the two are enabled together.
#[must_use]
pub fn default_calling_settings() -> crate::ops::types::CallingSettings {
    crate::ops::types::CallingSettings {
        can_start11_call: Some(true),
        can_video_call: Some(true),
        force_tcp_call: Some(false),
    }
}

/// The shredder configuration a group comes into being with: the feature is on,
/// a member may run it by hand, and it runs at [`DEFAULT_SHREDDER_INTENSITY`].
#[must_use]
pub fn default_shredder_settings() -> crate::ops::types::ShredderSettings {
    crate::ops::types::ShredderSettings {
        can_process_manually: Some(true),
        intensity: Some(DEFAULT_SHREDDER_INTENSITY),
    }
}

/// The settings a group created with `requested` carries.
///
/// `SecurityGroupSettingsRequest` is "a subset of SecurityGroupSettings
/// containing only the modifiable federation and security settings", and each of
/// its members is the same-named member of `SecurityGroupSettings`, so a created
/// group carries the settings the request named written over the ones every group
/// comes into being with ([`default_security_group_settings`]) — a member the
/// request leaves out keeps the service's default for it, whichever member it is.
pub fn requested_security_group_settings(
    requested: &crate::ops::types::SecurityGroupSettingsRequest,
) -> crate::ops::types::SecurityGroupSettings {
    let defaults = default_security_group_settings();
    crate::ops::types::SecurityGroupSettings {
        lockout_threshold: requested.lockout_threshold.or(defaults.lockout_threshold),
        permitted_networks: requested
            .permitted_networks
            .clone()
            .or(defaults.permitted_networks),
        enable_guest_federation: requested
            .enable_guest_federation
            .or(defaults.enable_guest_federation),
        global_federation: requested.global_federation.or(defaults.global_federation),
        federation_mode: requested.federation_mode.or(defaults.federation_mode),
        enable_restricted_global_federation: requested
            .enable_restricted_global_federation
            .or(defaults.enable_restricted_global_federation),
        permitted_wickr_aws_networks: requested
            .permitted_wickr_aws_networks
            .clone()
            .or(defaults.permitted_wickr_aws_networks),
        permitted_wickr_enterprise_networks: requested
            .permitted_wickr_enterprise_networks
            .clone()
            .or(defaults.permitted_wickr_enterprise_networks),
        ..default_security_group_settings()
    }
}

/// The member a refusal of a `federationMode` naming no mode names.
pub const FEDERATION_MODE_FIELD: &str = "federationMode";

/// How this API words the refusal of a setting whose value names nothing the
/// setting admits: the member it arrived on, and nothing of the value.
#[must_use]
pub fn invalid_setting_value_message(member: &str) -> String {
    format!("invalid value for {member}")
}

/// Why this API will not accept a `securityGroupSettings`.
///
/// Each rule comes from the member documentation, which is where they live: the
/// shapes carry no constraint trait that could have refused any of these values
/// before a handler ran, so the service owns them — and each is refused in the
/// class that rule's own refusal travels in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityGroupSettingsProblem {
    /// `federationMode` names no mode the documentation enumerates, so it names no
    /// mode at all: a value the API does not admit for that member, refused as the
    /// BAD REQUEST it is, naming the member and nothing of the value.
    FederationMode,
    /// The account suspension threshold (`lockoutThreshold`) is not above the
    /// device suspension threshold (`forceDeviceLockout`), which
    /// `forceDeviceLockout` requires ("Should be less than lockoutThreshold"): the
    /// device would never be reset before the account was locked out.
    LockoutThreshold,
    /// `enableRestrictedGlobalFederation` without `globalFederation`: it narrows
    /// global federation, so there is nothing for it to narrow.
    RestrictedGlobalFederation,
}

impl SecurityGroupSettingsProblem {
    /// Whether this refusal is the BAD REQUEST class (HTTP 400) rather than the
    /// field-level validation class (HTTP 422) the other refusals of a member
    /// travel in.
    #[must_use]
    pub fn is_bad_request(&self) -> bool {
        matches!(self, Self::FederationMode)
    }

    /// The input member this refusal is about.
    #[must_use]
    pub fn field(&self) -> &'static str {
        match self {
            Self::FederationMode => FEDERATION_MODE_FIELD,
            Self::LockoutThreshold => "lockoutThreshold",
            Self::RestrictedGlobalFederation => "enableRestrictedGlobalFederation",
        }
    }

    /// The sentence this refusal states. Each is entirely FIXED text but for the
    /// member it names, so a refusal carries no part of the submitted settings.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::FederationMode => invalid_setting_value_message(FEDERATION_MODE_FIELD),
            // RECORDED behaviour, the model stating no sentence for it: the service
            // words this one in the terms its console names the two thresholds by —
            // the account suspension threshold and the device suspension threshold.
            Self::LockoutThreshold => "New account suspension threshold must be greater than the \
                                       current device suspension threshold."
                .to_string(),
            Self::RestrictedGlobalFederation => {
                "enableRestrictedGlobalFederation requires globalFederation to be enabled"
                    .to_string()
            }
        }
    }

    /// The modelled `ValidationError` body this refusal travels in, for the classes
    /// that are not the bad-request one.
    #[must_use]
    pub fn validation_error(&self) -> crate::ops::types::ValidationError {
        match self {
            // RECORDED behaviour: this one is stated as the error's own sentence,
            // with no member named beside it.
            Self::LockoutThreshold => crate::ops::types::ValidationError {
                reasons: None,
                message: Some(self.message()),
            },
            // Every other member-level refusal of this service is its `reasons`
            // list, which is what [`field_validation_error`] states.
            other => field_validation_error(other.field(), &other.message()),
        }
    }
}

/// Why a `securityGroupSettings` was refused, or `None` when the settings are ones
/// this service accepts.
///
/// Stated over `SecurityGroupSettings` — the shape a stored group's settings
/// carry, and the superset `SecurityGroupSettingsRequest` names "a subset of" —
/// so the configuration a group is created with and the configuration an update
/// leaves it in are judged by ONE rule: what is refused is the settings the group
/// would end up carrying, not whichever members a single request named.
pub fn security_group_settings_problem(
    settings: &crate::ops::types::SecurityGroupSettings,
) -> Option<SecurityGroupSettingsProblem> {
    // `federationMode` names one of a closed set of modes, so a number outside
    // that set names no mode at all.
    if settings
        .federation_mode
        .is_some_and(|mode| !FEDERATION_MODES.contains(&mode))
    {
        return Some(SecurityGroupSettingsProblem::FederationMode);
    }
    // The device is reset before the account is locked out, so the account
    // threshold has to sit strictly above the device one.
    if let (Some(lockout), Some(device)) = (settings.lockout_threshold, settings.force_device_lockout)
    {
        if lockout <= device {
            return Some(SecurityGroupSettingsProblem::LockoutThreshold);
        }
    }
    // `enableRestrictedGlobalFederation` "requires globalFederation to be
    // enabled": it narrows global federation, so there is nothing for it to
    // narrow unless global federation is enabled beside it.
    if settings.enable_restricted_global_federation == Some(true)
        && settings.global_federation != Some(true)
    {
        return Some(SecurityGroupSettingsProblem::RestrictedGlobalFederation);
    }
    None
}

/// The settings a group holding `stored` ends up with when an update names
/// `update`.
///
/// `UpdateSecurityGroup` "updates the properties of an existing security group …
/// such as its name or settings", and every member of `SecurityGroupSettings` is
/// optional, so a member the request names is written as it stands and a member
/// it leaves out keeps the value already stored — the same reading
/// [`NetworkSettingsRecord::merge`] takes for the network-level settings. A
/// structure or list member is ONE member: naming it writes that value whole,
/// rather than merging into the one stored under it.
///
/// Every member is written out, with no `..` rest, so a member this shape gains
/// cannot be silently left out of an update.
pub fn merged_security_group_settings(
    stored: &crate::ops::types::SecurityGroupSettings,
    update: &crate::ops::types::SecurityGroupSettings,
) -> crate::ops::types::SecurityGroupSettings {
    crate::ops::types::SecurityGroupSettings {
        always_reauthenticate: update
            .always_reauthenticate
            .or(stored.always_reauthenticate),
        atak_package_values: update
            .atak_package_values
            .clone()
            .or_else(|| stored.atak_package_values.clone()),
        calling: update.calling.clone().or_else(|| stored.calling.clone()),
        check_for_updates: update.check_for_updates.or(stored.check_for_updates),
        enable_atak: update.enable_atak.or(stored.enable_atak),
        enable_crash_reports: update.enable_crash_reports.or(stored.enable_crash_reports),
        enable_file_download: update.enable_file_download.or(stored.enable_file_download),
        enable_guest_federation: update
            .enable_guest_federation
            .or(stored.enable_guest_federation),
        enable_notification_preview: update
            .enable_notification_preview
            .or(stored.enable_notification_preview),
        enable_open_access_option: update
            .enable_open_access_option
            .or(stored.enable_open_access_option),
        enable_restricted_global_federation: update
            .enable_restricted_global_federation
            .or(stored.enable_restricted_global_federation),
        files_enabled: update.files_enabled.or(stored.files_enabled),
        force_device_lockout: update.force_device_lockout.or(stored.force_device_lockout),
        force_open_access: update.force_open_access.or(stored.force_open_access),
        force_read_receipts: update.force_read_receipts.or(stored.force_read_receipts),
        global_federation: update.global_federation.or(stored.global_federation),
        is_ato_enabled: update.is_ato_enabled.or(stored.is_ato_enabled),
        is_link_preview_enabled: update
            .is_link_preview_enabled
            .or(stored.is_link_preview_enabled),
        location_allow_maps: update.location_allow_maps.or(stored.location_allow_maps),
        location_enabled: update.location_enabled.or(stored.location_enabled),
        max_auto_download_size: update
            .max_auto_download_size
            .or(stored.max_auto_download_size),
        max_bor: update.max_bor.or(stored.max_bor),
        max_ttl: update.max_ttl.or(stored.max_ttl),
        message_forwarding_enabled: update
            .message_forwarding_enabled
            .or(stored.message_forwarding_enabled),
        password_requirements: update
            .password_requirements
            .clone()
            .or_else(|| stored.password_requirements.clone()),
        presence_enabled: update.presence_enabled.or(stored.presence_enabled),
        quick_responses: update
            .quick_responses
            .clone()
            .or_else(|| stored.quick_responses.clone()),
        show_master_recovery_key: update
            .show_master_recovery_key
            .or(stored.show_master_recovery_key),
        shredder: update.shredder.clone().or_else(|| stored.shredder.clone()),
        sso_max_idle_minutes: update.sso_max_idle_minutes.or(stored.sso_max_idle_minutes),
        max_non_sso_session_minutes: update
            .max_non_sso_session_minutes
            .or(stored.max_non_sso_session_minutes),
        federation_mode: update.federation_mode.or(stored.federation_mode),
        lockout_threshold: update.lockout_threshold.or(stored.lockout_threshold),
        permitted_networks: update
            .permitted_networks
            .clone()
            .or_else(|| stored.permitted_networks.clone()),
        permitted_wickr_aws_networks: update
            .permitted_wickr_aws_networks
            .clone()
            .or_else(|| stored.permitted_wickr_aws_networks.clone()),
        permitted_wickr_enterprise_networks: update
            .permitted_wickr_enterprise_networks
            .clone()
            .or_else(|| stored.permitted_wickr_enterprise_networks.clone()),
    }
}

/// Per-service state for com-amazonaws-wickr-wickradminapi. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsWickrWickradminapiState {
    /// Networks by `networkId`. `BTreeMap`, so a listing is in id order without
    /// the store having to remember an insertion sequence.
    pub networks: BTreeMap<String, NetworkRecord>,
    /// Users by `networkId`, then by `userId`.
    pub users: BTreeMap<String, BTreeMap<String, UserRecord>>,
    /// Security groups by `networkId`, then by group id.
    pub security_groups: BTreeMap<String, BTreeMap<String, SecurityGroupRecord>>,
    /// Bots by `networkId`, then by `botId`. A bot is an account of one network,
    /// so it is keyed the way a user is and goes with the network.
    bots: BTreeMap<String, BTreeMap<String, BotRecord>>,
    /// Network-level settings by `networkId`, for the networks something has been
    /// set on. A network with no entry here has every setting at the default a new
    /// network carries, which is why reporting its settings never has to create an
    /// entry.
    pub network_settings: BTreeMap<String, NetworkSettingsRecord>,
    /// `userId` by `networkId` then by `username`, so checking that a username is
    /// free is a lookup on borrowed keys rather than a scan of the network's users.
    /// Maintained only by [`Self::insert_user`] and [`Self::remove_network`], which
    /// are the only writers of `users`, so it cannot drift from it.
    username_index: BTreeMap<String, BTreeMap<String, String>>,
    /// The ids of the networks this store has deleted, so a later read can tell
    /// an id whose network is gone from one that never named a network here.
    ///
    /// Written only by [`Self::remove_network`], and bounded twice over: an entry
    /// exists only for an id [`Self::mint_network_id`] handed out, which stops at
    /// [`LAST_NETWORK_ID`], and each entry REPLACES the [`NetworkRecord`] it was
    /// taken from — several times larger — so a deletion never grows the store.
    deleted_networks: BTreeSet<String>,
    /// How many network ids this store has minted. Monotonic and never reset, so
    /// a deleted network's id is never handed out again.
    minted_networks: u32,
    /// How many user ids this store has minted, with the same guarantee.
    minted_users: u64,
    /// How many bot ids this store has minted, with the same guarantee.
    minted_bots: u64,
    /// How many security group ids this store has minted for each `networkId`.
    /// Group ids are scoped to their network, so each network counts its own,
    /// and the count is monotonic so a deleted group's id is never reissued.
    /// An entry exists only for a network [`Self::mint_network_id`] handed out,
    /// and goes with the network in [`Self::remove_network`].
    minted_security_groups: BTreeMap<String, u32>,
    /// The group a `clientToken` created, by `networkId` then by token, so a
    /// retried create is answered with the group the first attempt made instead
    /// of creating a second one. One entry per group created with a token, so it
    /// is bounded by the groups the store holds.
    security_group_tokens: BTreeMap<String, BTreeMap<String, String>>,
}

impl ComAmazonawsWickrWickradminapiState {
    /// Mint the next unused `networkId`, or `None` once the 8-digit id space is
    /// exhausted.
    pub fn mint_network_id(&mut self) -> Option<String> {
        let next = FIRST_NETWORK_ID.checked_add(self.minted_networks)?;
        if next > LAST_NETWORK_ID {
            return None;
        }
        self.minted_networks += 1;
        Some(next.to_string())
    }

    /// Mint the next unused `userId`, or `None` once the id space is exhausted.
    pub fn mint_user_id(&mut self) -> Option<String> {
        let next = self.minted_users.checked_add(1)?;
        if next > LAST_USER_ID {
            return None;
        }
        self.minted_users = next;
        Some(next.to_string())
    }

    /// Mint the next unused group id of `network_id`, or `None` once that
    /// network's id space is exhausted.
    pub fn mint_security_group_id(&mut self, network_id: &str) -> Option<String> {
        let minted = self
            .minted_security_groups
            .entry(network_id.to_string())
            .or_default();
        let next = FIRST_SECURITY_GROUP_ID.checked_add(*minted)?;
        if next > LAST_SECURITY_GROUP_ID {
            return None;
        }
        *minted = minted.checked_add(1)?;
        Some(next.to_string())
    }

    /// The group an earlier create with `client_token` made in `network_id`, if
    /// one did.
    ///
    /// Reporting only — a lookup, never a write.
    pub fn security_group_by_token(
        &self,
        network_id: &str,
        client_token: &str,
    ) -> Option<&SecurityGroupRecord> {
        let group_id = self.security_group_tokens.get(network_id)?.get(client_token)?;
        self.security_group_of(network_id, group_id)
    }

    /// Store `record` under `network_id`, remembering `client_token` as the token
    /// that created it so a retry of the same request resolves to this group.
    pub fn insert_security_group(
        &mut self,
        network_id: &str,
        record: SecurityGroupRecord,
        client_token: Option<&str>,
    ) {
        if let Some(token) = client_token {
            self.security_group_tokens
                .entry(network_id.to_string())
                .or_default()
                .insert(token.to_string(), record.group_id.clone());
        }
        self.security_groups
            .entry(network_id.to_string())
            .or_default()
            .insert(record.group_id.clone(), record);
    }

    /// How `network_id` resolves for the caller: a network this account owns,
    /// one it owned and deleted, or an id this store cannot place at all.
    ///
    /// Reporting only — a lookup, never a write.
    pub fn network_access(&self, network_id: &str) -> NetworkAccess<'_> {
        match self.networks.get(network_id) {
            Some(record) => NetworkAccess::Owned(record),
            None if self.deleted_networks.contains(network_id) => NetworkAccess::Deleted,
            None => NetworkAccess::Unplaceable,
        }
    }

    /// The network-level settings of `network_id` — what has been set on it, or
    /// the defaults it was created with.
    ///
    /// Reporting only: an unconfigured network stores no settings record, and a
    /// read does not create one.
    pub fn settings_of(&self, network_id: &str) -> NetworkSettingsRecord {
        self.network_settings
            .get(network_id)
            .cloned()
            .unwrap_or_default()
    }

    /// The users of `network_id`, in `userId` order.
    pub fn users_of(&self, network_id: &str) -> Vec<UserRecord> {
        self.users
            .get(network_id)
            .map(|users| users.values().cloned().collect())
            .unwrap_or_default()
    }

    /// The user `user_id` names under `network_id`, if this store holds one.
    ///
    /// Nothing stands in for it: a network that is gone holds no user map, so an
    /// id under it resolves to no user here, exactly as an id no account of a live
    /// network ever carried does. Reporting only — a lookup, never a write.
    pub fn user_of(&self, network_id: &str, user_id: &str) -> Option<&UserRecord> {
        self.users.get(network_id)?.get(user_id)
    }

    /// The security group `group_id` names under `network_id`, if this store holds
    /// one.
    ///
    /// Nothing stands in for it: a network that is gone holds no group map, so an
    /// id under it resolves to no group here, exactly as an id no group of a live
    /// network ever carried does. Reporting only — a lookup, never a write.
    pub fn security_group_of(
        &self,
        network_id: &str,
        group_id: &str,
    ) -> Option<&SecurityGroupRecord> {
        self.security_groups.get(network_id)?.get(group_id)
    }

    /// The same security group, to change: the record `group_id` names under
    /// `network_id`, if this store holds one.
    ///
    /// Resolves exactly as [`Self::security_group_of`] does — a group of a
    /// network that is gone is no group here either — so what an update may write
    /// to and what a read reports are the same record.
    pub fn security_group_of_mut(
        &mut self,
        network_id: &str,
        group_id: &str,
    ) -> Option<&mut SecurityGroupRecord> {
        self.security_groups.get_mut(network_id)?.get_mut(group_id)
    }

    /// The security groups of `network_id`, in group id order.
    pub fn security_groups_of(&self, network_id: &str) -> Vec<SecurityGroupRecord> {
        self.security_groups
            .get(network_id)
            .map(|groups| groups.values().cloned().collect())
            .unwrap_or_default()
    }

    /// How many users of `network_id` are active members of `group_id`.
    ///
    /// A user is a member of the groups its own record names, and a suspended
    /// user is not an active one: its account is in the group but cannot be used,
    /// which is the distinction `SecurityGroup$activeMembers` draws by counting
    /// the ACTIVE members rather than every member.
    pub fn active_members_of(&self, network_id: &str, group_id: &str) -> usize {
        self.users.get(network_id).map_or(0, |users| {
            users
                .values()
                .filter(|user| {
                    !user.suspended && user.security_group_ids.iter().any(|id| id == group_id)
                })
                .count()
        })
    }

    /// One stored security group as the modelled `SecurityGroup` shape, with the
    /// membership counts this store holds for it at this instant.
    ///
    /// Shared by every operation that reports a security group, so they cannot
    /// disagree about which members a group carries. Reporting only: the counts
    /// are derived from the users stored under the network, never cached on the
    /// group.
    pub fn security_group_view(
        &self,
        network_id: &str,
        record: &SecurityGroupRecord,
    ) -> crate::service::types_local::security_group_wire::SecurityGroup {
        crate::service::types_local::security_group_wire::SecurityGroup {
            active_members: clamp_to_i32(self.active_members_of(network_id, &record.group_id)),
            bot_members: clamp_to_i32(self.bot_members_of(network_id, &record.group_id)),
            // The GUID of the Active Directory group this one mirrors, which a
            // group has only when the network synchronizes with LDAP — nothing
            // here does, so no group mirrors one.
            active_directory_guid: None,
            id: record.group_id.clone(),
            is_default: record.is_default,
            name: record.name.clone(),
            // `SecurityGroup$modified` is an `Integer` of epoch seconds, so an
            // instant past what that width expresses is reported as the largest
            // one it does rather than wrapping into the past.
            modified: i32::try_from(record.modified_at).unwrap_or(i32::MAX),
            security_group_settings: record.settings.clone().into(),
        }
    }

    /// The user of `network_id` holding `username`, if one does.
    ///
    /// O(log n) through the username index, so deciding a batch of items costs
    /// the batch size times a lookup rather than the batch size times the number
    /// of users already stored.
    pub fn user_by_username(&self, network_id: &str, username: &str) -> Option<&UserRecord> {
        let user_id = self.username_index.get(network_id)?.get(username)?;
        self.users.get(network_id)?.get(user_id)
    }

    /// Store `record` under `network_id`, keeping the username index with it.
    pub fn insert_user(&mut self, network_id: &str, record: UserRecord) {
        self.username_index
            .entry(network_id.to_string())
            .or_default()
            .insert(record.username.clone(), record.user_id.clone());
        self.users
            .entry(network_id.to_string())
            .or_default()
            .insert(record.user_id.clone(), record);
    }

    /// Remove `network_id` and everything stored under it, answering how many
    /// users went with it, or `None` when there was no such network.
    ///
    /// Users and security groups exist only inside a network, so they go with it:
    /// leaving them would let a later reader see the subtree of a network that is
    /// gone.
    pub fn remove_network(&mut self, network_id: &str) -> Option<usize> {
        self.networks.remove(network_id)?;
        // The id outlives the network it named: a read of it afterwards is
        // answered as a network of this account that is gone, not as an id this
        // store knows nothing about.
        self.deleted_networks.insert(network_id.to_string());
        let removed_users = self.users.remove(network_id).unwrap_or_default();
        self.bots.remove(network_id);
        self.security_groups.remove(network_id);
        self.minted_security_groups.remove(network_id);
        self.security_group_tokens.remove(network_id);
        self.network_settings.remove(network_id);
        self.username_index.remove(network_id);
        Some(removed_users.len())
    }
}

/// `count` as the `Integer` the model types a membership count as.
///
/// A count past what that width expresses is reported as the largest one it does
/// rather than wrapping into a negative number of members.
fn clamp_to_i32(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsWickrWickradminapiState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsWickrWickradminapiState>)
}

/// The region the caller signed for, or [`DEFAULT_REGION`] when the request
/// carries no SigV4 credential scope to read one from.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// Seconds since the Unix epoch.
pub fn now_epoch_secs() -> i64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
}

/// `secs` as an RFC 3339 date-time, the form this emulator reports every
/// timestamp the model types as a string in.
pub fn format_epoch_secs(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// The instant a premium free trial started at `created_at` expires, formatted
/// as [`format_epoch_secs`] does.
pub fn free_trial_expiration(created_at: i64) -> String {
    format_epoch_secs(created_at.saturating_add(PREMIUM_FREE_TRIAL_DAYS * SECONDS_PER_DAY))
}

/// The `uname` a user is known by: the SHA-256 of the network id and username,
/// hex encoded.
///
/// `User$uname` is "the unique identifier for the user" and is what
/// `BatchLookupUserUname` resolves, so it has to be stable for the life of the
/// user and distinct between users. Deriving it from the two values that
/// identify the user gives both without a per-call random value.
pub fn derive_uname(network_id: &str, username: &str) -> String {
    use ::sha2::Digest as _;
    ::hex::encode(::sha2::Sha256::digest(
        format!("{network_id}/{username}").as_bytes(),
    ))
}

/// The invite code minted for a user created without one.
///
/// `BatchCreateUserRequestItem$inviteCode` documents "If not provided, one will
/// be generated automatically". The code is derived from the network and the
/// minted user id, so it is unique per user and unchanged on every later read.
pub fn derive_invite_code(network_id: &str, user_id: &str) -> String {
    use ::sha2::Digest as _;
    let digest = ::sha2::Sha256::digest(format!("invite/{network_id}/{user_id}").as_bytes());
    ::hex::encode(&digest[..6]).to_uppercase()
}

/// Encode the index a page resumes at as an opaque continuation token.
///
/// Opaque to the caller by construction: the only thing a client can do with it
/// is hand it back, which is exactly the `@paginated` contract.
pub fn encode_page_token(offset: usize) -> String {
    ::hex::encode(offset.to_string())
}

/// Why a listing's paging arguments were refused. Each listing turns this into
/// its own modelled `ValidationError`, which is the only part that differs
/// between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagingProblem {
    /// `maxResults` was below one.
    MaxResults(i32),
    /// `nextToken` was not a token this service issued.
    NextToken,
}

impl PagingProblem {
    /// The input member the refusal names.
    pub fn field(&self) -> &'static str {
        match self {
            Self::MaxResults(_) => "maxResults",
            Self::NextToken => "nextToken",
        }
    }

    /// Why that member was refused, built from the request.
    pub fn reason(&self) -> String {
        match self {
            Self::MaxResults(max) => format!("maxResults must be at least 1, got {max}"),
            Self::NextToken => {
                "nextToken is not a continuation token this service issued".to_string()
            }
        }
    }
}

/// Validate a listing's paging arguments and answer the item index to resume at.
///
/// Shared by every paginated listing so they refuse the same arguments for the
/// same reasons.
pub fn page_start(
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Result<usize, PagingProblem> {
    if let Some(max) = max_results {
        if max < 1 {
            return Err(PagingProblem::MaxResults(max));
        }
    }
    match next_token {
        Some(token) => decode_page_token(token).ok_or(PagingProblem::NextToken),
        None => Ok(0),
    }
}

/// Decode a token [`encode_page_token`] produced, or `None` when it was not one.
fn decode_page_token(token: &str) -> Option<usize> {
    let raw = ::hex::decode(token).ok()?;
    ::std::str::from_utf8(&raw).ok()?.parse::<usize>().ok()
}

/// Whether a stored value satisfies a filter a listing carries: an absent filter
/// accepts anything, and a present one accepts only an equal stored value.
///
/// Shared by every listing that filters, so they cannot disagree about what a
/// filter means.
pub fn matches_filter(filter: Option<&str>, stored: Option<&str>) -> bool {
    filter.is_none_or(|wanted| stored == Some(wanted))
}

/// `id` zero-padded to the 10 digits this service's numeric ids are at most
/// (`UserId` and `BotId` are both len 1..10, `^[0-9]+$`), so comparing two keys as
/// strings orders them by their numeric value.
pub fn numeric_sort_key(id: &str) -> String {
    format!("{id:0>10}")
}

/// One page of `items` starting at `start`, plus the token for the page after it
/// (`None` when this page reaches the end).
///
/// `max_results` is the page size the caller asked for; it is clamped to
/// [`MAX_PAGE_SIZE`], which is also the page size used when the caller asked for
/// none, so the size of a response is bounded by the server rather than by the
/// store. Whatever the page size, following `nextToken` still walks every item
/// exactly once.
pub fn page<T: Clone>(
    items: &[T],
    start: usize,
    max_results: Option<i32>,
) -> (Vec<T>, Option<String>) {
    let requested = match max_results {
        Some(max) => usize::try_from(max).unwrap_or(0),
        None => MAX_PAGE_SIZE,
    };
    let limit = requested.min(MAX_PAGE_SIZE);
    let end = start.saturating_add(limit).min(items.len());
    let slice = items.get(start..end).unwrap_or_default().to_vec();
    let next = (end < items.len()).then(|| encode_page_token(end));
    (slice, next)
}

/// The sort directions `SortDirection` accepts, as the model declares them.
pub const SORT_DIRECTION_DESC: &str = "DESC";

/// The other one.
pub const SORT_DIRECTION_ASC: &str = "ASC";

/// `User$type` for a human account: the member documents "the descriptive type
/// of the user account (e.g., 'user')".
const USER_TYPE_USER: &str = "user";

/// The `userId` a failed batch item carries when it was refused before an id was
/// minted.
///
/// `BatchUserErrorResponseItem$userId` is `@required`, so an item that never got
/// an id still has to name one. Minted ids start at 1, so `0` can never collide
/// with a real user.
pub const UNASSIGNED_USER_ID: &str = "0";

/// One stored user as the modelled `User` shape, as of the instant `now`.
///
/// Shared by every operation that reports a user so they cannot disagree about
/// which members a user carries.
pub fn user_view(record: &UserRecord, now: i64) -> crate::ops::types::User {
    crate::ops::types::User {
        user_id: Some(record.user_id.clone()),
        first_name: record.first_name.clone(),
        last_name: record.last_name.clone(),
        username: Some(record.username.clone()),
        security_groups: Some(record.security_group_ids.clone()),
        is_admin: Some(record.is_admin),
        suspended: Some(record.suspended),
        status: Some(record.status),
        // Nothing in this slice enables OTP or records a failed challenge, so
        // both report the state a freshly created user is in.
        otp_enabled: Some(false),
        challenge_failures: Some(0),
        is_invite_expired: Some(record.invite_expired_at(now)),
        is_user: Some(true),
        r#type: Some(USER_TYPE_USER.to_string()),
        invite_code: Some(record.invite_code.clone()),
        code_validation: record.code_validation,
        uname: Some(record.uname.clone()),
        // `scimId` is "currently not used"; `cell` and `countryCode` are only set
        // by the operations that collect a phone number, none of which this slice
        // implements, so they are reported absent rather than invented.
        scim_id: None,
        cell: None,
        country_code: None,
    }
}
