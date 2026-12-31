// SPDX-License-Identifier: CC0-1.0

//! One security group's settings, in the form this service's wire carries them: the stored
//! `SecurityGroupSettings` plus the members the service reports and the on-disk model does
//! not declare, with the schema and the codec written out instead of derived.
//!
//! # Why this module exists
//!
//! `#[smithy_macros::smithy(shape = ...)]` derives a structure's `Schema`, its serializer
//! and its deserializer from the model's member list and admits EXACTLY that list: a Rust
//! field with no member behind it is a compile error, so a member the service really
//! answers with and the on-disk model omits cannot be declared through the derive at all.
//! The group's effective policy carries a whole family of them — the per-capability
//! switches (`canAddContact`, `canCreateRoom`, `canStartCall`, …), the two recorded
//! sub-documents (`readReceiptConfig`, `trustedDataFormat`), the upload bound
//! (`maxUploadSize`) and the directory members — beside the ones
//! `smithy_query(query="shape",shape="SecurityGroupSettings")` does list. Three MODELLED
//! sub-documents are in the same position one level down: `calling`,
//! `passwordRequirements` and `shredder` each carry a member the model does not declare.
//!
//! # What is stored and what is projected
//!
//! The settings a request can name are STATE: they are stored on the group's record
//! ([`crate::state::SecurityGroupRecord`]), seeded from
//! [`crate::state::default_security_group_settings`] and written by the create and the
//! update, and this module reports them unchanged.
//!
//! The members below that the model does not declare are not state: no input shape of this
//! API carries any of them — `SecurityGroupSettingsRequest` names eight members and
//! `UpdateSecurityGroupRequest` takes the modelled `SecurityGroupSettings` — so no request
//! can set one and every group of this service reports the same value for each. They are
//! therefore PROJECTED from the service's fixed policy rather than stored per group, which
//! is also why a later model refresh that declares one only has to move it onto the record.
//!
//! The one exception is `passwordRequirements.regex`, which is DERIVED from the five
//! numbers the group stores: it states the same minimum length the policy does, so it
//! cannot drift from the policy a password is actually measured against.
//!
//! # What is deliberately absent
//!
//! For the same reason the derive's own output would be inert here: the constraint traits
//! (the validating walk runs on operation INPUTS only, and this shape is reported, never
//! read from a request), the `@http` chain (baked on only for an operation's input) and
//! `@jsonName` (no member below declares one: each one's wire name IS its member name).
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model update
//! rewrites it and lists only the modules the generator rendered, which drops a
//! hand-authored module's `mod` line and stops the crate building.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeType};

use crate::ops::types::{member_schema, RECORDED_NAMESPACE, SERVICE_NAMESPACE};

/// `SecurityGroupSettings$awsNetworkType`: which generation of Wickr network the group
/// belongs to. Every network this service mints is of the one kind, so every group of it
/// reports that kind.
const AWS_NETWORK_TYPE: &str = "legacy";

/// `SecurityGroupSettings$trustedDataFormat.provider`: the trusted-data-format provider the
/// service names, with no URL of its own until a network is configured for one —
/// `enableTrustedDataFormat` being off, nothing is sent through it.
const TRUSTED_DATA_FORMAT_PROVIDER: &str = "virtru";

/// `SecurityGroupSettings$trustedDataFormat.url`: no endpoint, on the same terms.
const TRUSTED_DATA_FORMAT_URL: &str = "";

/// `SecurityGroupSettings$inviteUser`: how a member of the group may invite another user.
/// The service's default policy for a new group.
const INVITE_USER: i32 = 2;

/// `SecurityGroupSettings$chimeLauncherIntegEnabled`, `$activeDirectoryOutOfSync` and the
/// two members of `$readReceiptConfig`: the first value of each, the feature behind it
/// being unconfigured for every group this service holds. The wire carries each of them as
/// a NUMBER rather than as a flag, which is why they are counts here.
const UNCONFIGURED_MODE: i32 = 0;

/// `SecurityGroupSettings$verificationMode`: how a member's contacts are verified. The
/// service's default policy for a new group.
const VERIFICATION_MODE: i32 = 1;

/// One value of the service's fixed policy, as the wire writes it.
enum Fixed {
    /// A capability switch.
    Flag(bool),
    /// A mode or a count.
    Count(i32),
    /// A size in bytes.
    Size(i64),
    /// A name the service states.
    Text(&'static str),
}

/// One security group's settings as this service reports them.
///
/// Holds the record's own settings and writes the service's fixed policy around them, so
/// every operation that reports a group reports ONE document.
#[derive(Debug, Clone, Default)]
pub struct SecurityGroupSettings {
    /// The settings the store holds for this group, as the model declares them.
    pub stored: crate::ops::types::SecurityGroupSettings,
}

impl From<crate::ops::types::SecurityGroupSettings> for SecurityGroupSettings {
    fn from(stored: crate::ops::types::SecurityGroupSettings) -> Self {
        Self { stored }
    }
}

impl SecurityGroupSettings {
    // The three MODELLED sub-documents, written here rather than by the derived shape
    // because each carries a member the model does not declare (see this module's note).
    pub const M_CALLING: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroupSettings$calling",
        SERVICE_NAMESPACE,
        "calling",
        ShapeType::Structure,
        2,
    );
    pub const M_PASSWORD_REQUIREMENTS: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroupSettings$passwordRequirements",
        SERVICE_NAMESPACE,
        "passwordRequirements",
        ShapeType::Structure,
        24,
    );
    pub const M_SHREDDER: Schema = member_schema(
        "com.amazonaws.wickr#SecurityGroupSettings$shredder",
        SERVICE_NAMESPACE,
        "shredder",
        ShapeType::Structure,
        28,
    );

    // The members the model does not declare, appended after the modelled ones.
    pub const M_ACTIVE_DIRECTORY_OUT_OF_SYNC: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$activeDirectoryOutOfSync",
        RECORDED_NAMESPACE,
        "activeDirectoryOutOfSync",
        ShapeType::Integer,
        36,
    );
    pub const M_ALLOW_COMBINED_DASHBOARD: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$allowCombinedDashboard",
        RECORDED_NAMESPACE,
        "allowCombinedDashboard",
        ShapeType::Boolean,
        37,
    );
    pub const M_AWS_NETWORK_TYPE: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$awsNetworkType",
        RECORDED_NAMESPACE,
        "awsNetworkType",
        ShapeType::String,
        38,
    );
    pub const M_CAN_ADD_CONTACT: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$canAddContact",
        RECORDED_NAMESPACE,
        "canAddContact",
        ShapeType::Boolean,
        39,
    );
    pub const M_CAN_CHANGE_PASSWORD: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$canChangePassword",
        RECORDED_NAMESPACE,
        "canChangePassword",
        ShapeType::Boolean,
        40,
    );
    pub const M_CAN_CREATE_ROOM: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$canCreateRoom",
        RECORDED_NAMESPACE,
        "canCreateRoom",
        ShapeType::Boolean,
        41,
    );
    pub const M_CAN_START_CALL: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$canStartCall",
        RECORDED_NAMESPACE,
        "canStartCall",
        ShapeType::Boolean,
        42,
    );
    pub const M_CERTIFICATE_PINNING_ENABLED: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$certificatePinningEnabled",
        RECORDED_NAMESPACE,
        "certificatePinningEnabled",
        ShapeType::Boolean,
        43,
    );
    pub const M_CHIME_LAUNCHER_INTEG_ENABLED: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$chimeLauncherIntegEnabled",
        RECORDED_NAMESPACE,
        "chimeLauncherIntegEnabled",
        ShapeType::Integer,
        44,
    );
    pub const M_ENABLE_BOT_BUTTONS_IN_ROOMS: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$enableBotButtonsInRooms",
        RECORDED_NAMESPACE,
        "enableBotButtonsInRooms",
        ShapeType::Boolean,
        45,
    );
    pub const M_ENABLE_CLIENT_METRICS: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$enableClientMetrics",
        RECORDED_NAMESPACE,
        "enableClientMetrics",
        ShapeType::Boolean,
        46,
    );
    pub const M_ENABLE_MLS_PROTOCOL: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$enableMlsProtocol",
        RECORDED_NAMESPACE,
        "enableMlsProtocol",
        ShapeType::Boolean,
        47,
    );
    pub const M_ENABLE_RICH_PROFILE_CARD: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$enableRichProfileCard",
        RECORDED_NAMESPACE,
        "enableRichProfileCard",
        ShapeType::Boolean,
        48,
    );
    pub const M_ENABLE_TRUSTED_DATA_FORMAT: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$enableTrustedDataFormat",
        RECORDED_NAMESPACE,
        "enableTrustedDataFormat",
        ShapeType::Boolean,
        49,
    );
    pub const M_FRIEND_FINDER: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$friendFinder",
        RECORDED_NAMESPACE,
        "friendFinder",
        ShapeType::Boolean,
        50,
    );
    pub const M_INVITE_USER: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$inviteUser",
        RECORDED_NAMESPACE,
        "inviteUser",
        ShapeType::Integer,
        51,
    );
    pub const M_LEGACY_DOWNLOAD: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$legacyDownload",
        RECORDED_NAMESPACE,
        "legacyDownload",
        ShapeType::Boolean,
        52,
    );
    pub const M_MAX_UPLOAD_SIZE: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$maxUploadSize",
        RECORDED_NAMESPACE,
        "maxUploadSize",
        ShapeType::Long,
        53,
    );
    pub const M_ONLY_SHOW_IN_NETWORK: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$onlyShowInNetwork",
        RECORDED_NAMESPACE,
        "onlyShowInNetwork",
        ShapeType::Boolean,
        54,
    );
    pub const M_READ_RECEIPT_CONFIG: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$readReceiptConfig",
        RECORDED_NAMESPACE,
        "readReceiptConfig",
        ShapeType::Structure,
        55,
    );
    pub const M_TRUSTED_DATA_FORMAT: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$trustedDataFormat",
        RECORDED_NAMESPACE,
        "trustedDataFormat",
        ShapeType::Structure,
        56,
    );
    pub const M_USE_DIRECTORY_SEARCH: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$useDirectorySearch",
        RECORDED_NAMESPACE,
        "useDirectorySearch",
        ShapeType::Boolean,
        57,
    );
    pub const M_USE_HOSTED_FEDERATED_CALLS: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$useHostedFederatedCalls",
        RECORDED_NAMESPACE,
        "useHostedFederatedCalls",
        ShapeType::Boolean,
        58,
    );
    pub const M_VERIFICATION_MODE: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupSettings$verificationMode",
        RECORDED_NAMESPACE,
        "verificationMode",
        ShapeType::Integer,
        59,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.wickr#SecurityGroupSettings",
            SERVICE_NAMESPACE,
            "SecurityGroupSettings",
        ),
        ShapeType::Structure,
        // The modelled members keep the schema the derive renders for them (the stored
        // shape writes those itself); named here are the three sub-documents this shape
        // writes and the members the model does not declare.
        &[
            &Self::M_CALLING,
            &Self::M_PASSWORD_REQUIREMENTS,
            &Self::M_SHREDDER,
            &Self::M_ACTIVE_DIRECTORY_OUT_OF_SYNC,
            &Self::M_ALLOW_COMBINED_DASHBOARD,
            &Self::M_AWS_NETWORK_TYPE,
            &Self::M_CAN_ADD_CONTACT,
            &Self::M_CAN_CHANGE_PASSWORD,
            &Self::M_CAN_CREATE_ROOM,
            &Self::M_CAN_START_CALL,
            &Self::M_CERTIFICATE_PINNING_ENABLED,
            &Self::M_CHIME_LAUNCHER_INTEG_ENABLED,
            &Self::M_ENABLE_BOT_BUTTONS_IN_ROOMS,
            &Self::M_ENABLE_CLIENT_METRICS,
            &Self::M_ENABLE_MLS_PROTOCOL,
            &Self::M_ENABLE_RICH_PROFILE_CARD,
            &Self::M_ENABLE_TRUSTED_DATA_FORMAT,
            &Self::M_FRIEND_FINDER,
            &Self::M_INVITE_USER,
            &Self::M_LEGACY_DOWNLOAD,
            &Self::M_MAX_UPLOAD_SIZE,
            &Self::M_ONLY_SHOW_IN_NETWORK,
            &Self::M_READ_RECEIPT_CONFIG,
            &Self::M_TRUSTED_DATA_FORMAT,
            &Self::M_USE_DIRECTORY_SEARCH,
            &Self::M_USE_HOSTED_FEDERATED_CALLS,
            &Self::M_VERIFICATION_MODE,
        ],
    );
}

pub static SECURITY_GROUP_SETTINGS_SCHEMA: &Schema = &SecurityGroupSettings::SCHEMA;

impl SerializableStruct for SecurityGroupSettings {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        // Every modelled member the group stores, written by the modelled shape itself —
        // less the three sub-documents whose recorded form carries a member the model does
        // not declare, which are written below from the same stored values.
        let mut modelled = self.stored.clone();
        let calling = modelled.calling.take();
        let password_requirements = modelled.password_requirements.take();
        let shredder = modelled.shredder.take();
        modelled.serialize_members(s)?;

        if let Some(stored) = calling.as_ref() {
            s.write_struct(&Self::M_CALLING, &CallingSettings { stored })?;
        }
        if let Some(stored) = password_requirements.as_ref() {
            s.write_struct(
                &Self::M_PASSWORD_REQUIREMENTS,
                &PasswordRequirements { stored },
            )?;
        }
        if let Some(stored) = shredder.as_ref() {
            s.write_struct(&Self::M_SHREDDER, &ShredderSettings { stored })?;
        }

        // The service's fixed policy: the capabilities, bounds and names every group of
        // this service reports, no input shape of this API carrying one of them.
        for (member, value) in [
            (
                &Self::M_ACTIVE_DIRECTORY_OUT_OF_SYNC,
                // No group here mirrors a directory group (`activeDirectoryGuid` is null on
                // every one of them), so none of them is in a drifted state.
                Fixed::Count(UNCONFIGURED_MODE),
            ),
            (&Self::M_ALLOW_COMBINED_DASHBOARD, Fixed::Flag(true)),
            (&Self::M_AWS_NETWORK_TYPE, Fixed::Text(AWS_NETWORK_TYPE)),
            (&Self::M_CAN_ADD_CONTACT, Fixed::Flag(true)),
            (&Self::M_CAN_CHANGE_PASSWORD, Fixed::Flag(true)),
            (&Self::M_CAN_CREATE_ROOM, Fixed::Flag(true)),
            (&Self::M_CAN_START_CALL, Fixed::Flag(true)),
            (&Self::M_CERTIFICATE_PINNING_ENABLED, Fixed::Flag(false)),
            (
                &Self::M_CHIME_LAUNCHER_INTEG_ENABLED,
                Fixed::Count(UNCONFIGURED_MODE),
            ),
            (&Self::M_ENABLE_BOT_BUTTONS_IN_ROOMS, Fixed::Flag(false)),
            (&Self::M_ENABLE_CLIENT_METRICS, Fixed::Flag(true)),
            (&Self::M_ENABLE_MLS_PROTOCOL, Fixed::Flag(false)),
            (&Self::M_ENABLE_RICH_PROFILE_CARD, Fixed::Flag(false)),
            (&Self::M_ENABLE_TRUSTED_DATA_FORMAT, Fixed::Flag(false)),
            (&Self::M_FRIEND_FINDER, Fixed::Flag(true)),
            (&Self::M_INVITE_USER, Fixed::Count(INVITE_USER)),
            (&Self::M_LEGACY_DOWNLOAD, Fixed::Flag(false)),
            (
                &Self::M_MAX_UPLOAD_SIZE,
                Fixed::Size(crate::state::DEFAULT_MAX_UPLOAD_SIZE_BYTES),
            ),
            (&Self::M_ONLY_SHOW_IN_NETWORK, Fixed::Flag(false)),
            (&Self::M_USE_DIRECTORY_SEARCH, Fixed::Flag(false)),
            (&Self::M_USE_HOSTED_FEDERATED_CALLS, Fixed::Flag(false)),
            (
                &Self::M_VERIFICATION_MODE,
                Fixed::Count(VERIFICATION_MODE),
            ),
        ] {
            match value {
                Fixed::Flag(flag) => s.write_boolean(member, flag)?,
                Fixed::Count(count) => s.write_integer(member, count)?,
                Fixed::Size(size) => s.write_long(member, size)?,
                Fixed::Text(text) => s.write_string(member, text)?,
            }
        }

        s.write_struct(&Self::M_READ_RECEIPT_CONFIG, &RecordedReadReceiptConfig)?;
        s.write_struct(&Self::M_TRUSTED_DATA_FORMAT, &RecordedTrustedDataFormat)
    }
}

/// The group's calling permissions as the wire carries them: the modelled three, plus the
/// four kinds of call the model does not declare a member for.
struct CallingSettings<'a> {
    stored: &'a crate::ops::types::CallingSettings,
}

impl CallingSettings<'_> {
    const M_CAN_ADD_TO_CALL: Schema = member_schema(
        "com.amazonaws.wickr.recorded#CallingSettings$canAddtoCall",
        RECORDED_NAMESPACE,
        "canAddtoCall",
        ShapeType::Boolean,
        3,
    );
    const M_CAN_START_GROUP_CALL: Schema = member_schema(
        "com.amazonaws.wickr.recorded#CallingSettings$canStartGroupCall",
        RECORDED_NAMESPACE,
        "canStartGroupCall",
        ShapeType::Boolean,
        4,
    );
    const M_CAN_START_ROOM_CALL: Schema = member_schema(
        "com.amazonaws.wickr.recorded#CallingSettings$canStartRoomCall",
        RECORDED_NAMESPACE,
        "canStartRoomCall",
        ShapeType::Boolean,
        5,
    );
    const M_CAN_START_SCREEN_SHARE: Schema = member_schema(
        "com.amazonaws.wickr.recorded#CallingSettings$canStartScreenShare",
        RECORDED_NAMESPACE,
        "canStartScreenShare",
        ShapeType::Boolean,
        6,
    );
}

impl SerializableStruct for CallingSettings<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.stored.serialize_members(s)?;
        // The kinds of call the model names no member for. No input shape of this API
        // carries one of them, so each is part of the service's fixed policy exactly as the
        // members on the settings themselves are: a member of any group may start a group
        // call, a room call or a screen share, and may add another member to a call.
        for member in [
            &Self::M_CAN_ADD_TO_CALL,
            &Self::M_CAN_START_GROUP_CALL,
            &Self::M_CAN_START_ROOM_CALL,
            &Self::M_CAN_START_SCREEN_SHARE,
        ] {
            s.write_boolean(member, true)?;
        }
        Ok(())
    }
}

/// The group's password policy as the wire carries it: the five numbers it stores, plus
/// the pattern form of the same policy, which the model declares no member for.
struct PasswordRequirements<'a> {
    stored: &'a crate::ops::types::PasswordRequirements,
}

impl PasswordRequirements<'_> {
    const M_REGEX: Schema = member_schema(
        "com.amazonaws.wickr.recorded#PasswordRequirements$regex",
        RECORDED_NAMESPACE,
        "regex",
        ShapeType::String,
        5,
    );
}

impl SerializableStruct for PasswordRequirements<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.stored.serialize_members(s)?;
        s.write_string(
            &Self::M_REGEX,
            &crate::state::password_requirements_regex(self.stored),
        )
    }
}

/// The group's shredder configuration as the wire carries it: the two members it stores,
/// plus whether the shredder may run unattended, which the model declares no member for.
struct ShredderSettings<'a> {
    stored: &'a crate::ops::types::ShredderSettings,
}

impl ShredderSettings<'_> {
    const M_CAN_PROCESS_IN_BACKGROUND: Schema = member_schema(
        "com.amazonaws.wickr.recorded#ShredderSettings$canProcessInBackground",
        RECORDED_NAMESPACE,
        "canProcessInBackground",
        ShapeType::Boolean,
        2,
    );
}

impl SerializableStruct for ShredderSettings<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.stored.serialize_members(s)?;
        // Whether the shredder may run unattended, which the model names no member for and
        // no input shape of this API carries: part of the service's fixed policy, like the
        // calling permissions above.
        s.write_boolean(&Self::M_CAN_PROCESS_IN_BACKGROUND, true)
    }
}

/// The read-receipt configuration a security group reports: a shape the model declares no
/// member of `SecurityGroupSettings` for, so it is written out whole.
struct RecordedReadReceiptConfig;

impl RecordedReadReceiptConfig {
    const M_STATUS: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupReadReceiptConfig$status",
        RECORDED_NAMESPACE,
        "status",
        ShapeType::Integer,
        0,
    );
    const M_TIMESTAMP: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupReadReceiptConfig$timestamp",
        RECORDED_NAMESPACE,
        "timestamp",
        ShapeType::Integer,
        1,
    );
}

impl SerializableStruct for RecordedReadReceiptConfig {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_integer(&Self::M_STATUS, UNCONFIGURED_MODE)?;
        s.write_integer(&Self::M_TIMESTAMP, UNCONFIGURED_MODE)
    }
}

/// The trusted-data-format configuration a security group reports, on the same terms.
struct RecordedTrustedDataFormat;

impl RecordedTrustedDataFormat {
    const M_PROVIDER: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupTrustedDataFormat$provider",
        RECORDED_NAMESPACE,
        "provider",
        ShapeType::String,
        0,
    );
    const M_URL: Schema = member_schema(
        "com.amazonaws.wickr.recorded#SecurityGroupTrustedDataFormat$url",
        RECORDED_NAMESPACE,
        "url",
        ShapeType::String,
        1,
    );
}

impl SerializableStruct for RecordedTrustedDataFormat {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_PROVIDER, TRUSTED_DATA_FORMAT_PROVIDER)?;
        s.write_string(&Self::M_URL, TRUSTED_DATA_FORMAT_URL)
    }
}
