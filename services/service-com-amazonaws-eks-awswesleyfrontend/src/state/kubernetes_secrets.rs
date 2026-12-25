// SPDX-License-Identifier: CC0-1.0

//! The Secrets one cluster's API server holds.
//!
//! A Secret is how sensitive configuration reaches what runs on a cluster: a client
//! creates one through the published API server address and a workload mounts it or
//! reads it from the environment. The collection therefore serves the CREATE as well
//! as the reads — a `405` says the verb is unsupported by the resource, which is a
//! permanent answer a client gives up on — and the create is also what every RBAC
//! differential over secrets is driven with, since the Kubernetes `view` role may not
//! read a Secret while `admin` may ([`super::kubernetes_rbac`]).
//!
//! The members are core/v1's own: `type` ("used to facilitate programmatic handling of
//! secret data", defaulting to [`DEFAULT_SECRET_TYPE`]), `data` — "the secret data …
//! each value must be a base64 encoded string" — and `stringData`, the write-only
//! convenience member, "provided as a write-only input field for convenience. All keys
//! and values are merged into the data field on write, overwriting any existing
//! values", which is why a read reports `data` alone.
//!
//! The objects live inside their namespace ([`super::kubernetes_objects`]), so deleting
//! the cluster takes them with it and two clusters never share one. Every answer is
//! computed from what the write stored.

use super::kubernetes_lists::{listed, ListRequest};
use super::kubernetes_metadata::{invalid_member, string_value_map, ObjectMetadata};
use super::kubernetes_objects::{
    deleted_status_json, manifest_name, new_object_uid, ApiRefusal, ClusterObjects,
    CORE_API_VERSION,
};
use super::kubernetes_resource_versions::admits_write;
use super::*;

/// How many Secrets one namespace holds.
///
/// CHOSEN, not published: the Kubernetes API puts no limit on how many Secrets a
/// namespace holds, and a caller can create them without end, so the store needs a
/// bound of its own. It is the bound this plane already puts on the ConfigMaps, the
/// pods and the service accounts of one namespace, far above the handful a cluster of
/// this emulator is driven with.
pub const MAX_SECRETS_PER_NAMESPACE: usize = 256;

/// The most bytes one Secret's `data` holds.
///
/// PUBLISHED: "Individual secrets are limited to 1MiB in size" (Kubernetes Secret
/// concept documentation) — the same ceiling the ConfigMap concept states, measured the
/// same way: over the keys and the values as STORED, a value by the bytes it decodes to
/// rather than by the base64 text that carries them.
pub const MAX_SECRET_BYTES: usize = 1024 * 1024;

/// The resource a Secret is addressed and refused by.
pub const SECRETS_RESOURCE: &str = "secrets";

/// The `kind` a Secret carries.
pub const SECRET_KIND: &str = "Secret";

/// The `type` a Secret carries when its manifest names none: "Used to facilitate
/// programmatic handling of secret data… The default is `Opaque`, arbitrary
/// user-defined data" (core/v1 `Secret$type`).
pub const DEFAULT_SECRET_TYPE: &str = "Opaque";

/// One Secret: the data a client stored under a name, as it reads back.
#[derive(Debug)]
pub struct SecretObject {
    pub uid: String,
    pub created_at: SystemTime,
    /// The revision the write that last stored this Secret was stamped with, which a
    /// client hands back to update it ([`super::kubernetes_resource_versions`]).
    pub resource_version: u64,
    /// The labels and annotations the manifest carried.
    pub metadata: ObjectMetadata,
    /// `type`: what the data is for, [`DEFAULT_SECRET_TYPE`] when the manifest named
    /// none.
    pub secret_type: String,
    /// `data`: the secret values, by key, kept in the base64 the member carries them
    /// in — the values a `stringData` of the write merged in included.
    pub data: BTreeMap<String, String>,
}

impl SecretObject {
    /// This Secret as the object a client reads: the keys it was stored with, under
    /// the metadata the server minted for it.
    ///
    /// `data` is reported in base64, which is the encoding the member is declared in,
    /// and an empty one is left out rather than reported as an empty object — how the
    /// API server reports a Secret carrying none. `stringData` is never reported: it
    /// is "a write-only input field", merged into `data` by the write that carried it.
    #[must_use]
    pub fn to_json(&self, namespace: &str, name: &str) -> ::serde_json::Value {
        let mut document = ::serde_json::Map::new();
        document.insert("kind".to_string(), ::serde_json::json!(SECRET_KIND));
        document.insert("apiVersion".to_string(), ::serde_json::json!(CORE_API_VERSION));
        document.insert(
            "metadata".to_string(),
            self.metadata.render(
                name,
                Some(namespace),
                &self.uid,
                self.created_at,
                self.resource_version,
            ),
        );
        if !self.data.is_empty() {
            document.insert("data".to_string(), ::serde_json::json!(self.data));
        }
        document.insert("type".to_string(), ::serde_json::json!(self.secret_type));
        ::serde_json::Value::Object(document)
    }
}

impl ClusterObjects {
    /// `POST /api/v1/namespaces/{namespace}/secrets`: store the Secret the manifest
    /// names and answer it as the object that was stored.
    pub fn create_secret(
        &mut self,
        namespace: &str,
        manifest: &::serde_json::Value,
        now: SystemTime,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let name = manifest_name(manifest, SECRET_KIND)?;
        let (secret_type, data) = secret_body(&name, manifest)?;
        let metadata = ObjectMetadata::from_manifest(SECRET_KIND, &name, manifest)?;
        self.admit_into_quotas(
            namespace,
            SECRETS_RESOURCE,
            None,
            &name,
            &super::kubernetes_resource_quotas::object_usage(SECRETS_RESOURCE, ""),
        )?;
        let resource_version = self.versions.next();
        // The manifest is read and validated first — a refused manifest stores nothing
        // wherever it was addressed — and only then is the namespace resolved: an
        // object cannot be created in a namespace that does not exist.
        let held = self.namespace_for_create(namespace, SECRETS_RESOURCE, &name)?;
        if held.secrets.contains_key(&name) {
            return Err(ApiRefusal::already_exists(SECRETS_RESOURCE, &name));
        }
        if held.secrets.len() >= MAX_SECRETS_PER_NAMESPACE {
            return Err(ApiRefusal::too_many(
                SECRETS_RESOURCE,
                MAX_SECRETS_PER_NAMESPACE,
            ));
        }
        held.secrets.insert(
            name.clone(),
            SecretObject {
                uid: new_object_uid(),
                created_at: now,
                resource_version,
                metadata,
                secret_type,
                data,
            },
        );
        self.secret_json(namespace, &name)
    }

    /// `PUT /api/v1/namespaces/{namespace}/secrets/{name}`: replace what the Secret
    /// holds, keeping the identity the create minted for it — which is what an update
    /// of an object does.
    ///
    /// The manifest is read and validated exactly as a create's is, so an update cannot
    /// store what a create would have refused; a manifest naming a different object
    /// than the path addresses is refused the way the API server refuses one, before
    /// anything is written. One carrying a `metadata.resourceVersion` asks for the
    /// write to be made only while the object still stands at that revision
    /// ([`super::kubernetes_resource_versions`]).
    pub fn replace_secret(
        &mut self,
        namespace: &str,
        name: &str,
        manifest: &::serde_json::Value,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let named = manifest_name(manifest, SECRET_KIND)?;
        if named != name {
            return Err(ApiRefusal::bad_request(format!(
                "the name of the object ({named}) does not match the name on the URL ({name})"
            )));
        }
        let (secret_type, data) = secret_body(name, manifest)?;
        let metadata = ObjectMetadata::from_manifest(SECRET_KIND, name, manifest)?;
        let held = self
            .namespaces
            .get_mut(namespace)
            .ok_or_else(|| ApiRefusal::not_found("namespaces", namespace))?;
        let secret = held
            .secrets
            .get_mut(name)
            .ok_or_else(|| ApiRefusal::not_found(SECRETS_RESOURCE, name))?;
        admits_write(
            SECRETS_RESOURCE,
            // The core group, which a refusal names no group for.
            None,
            name,
            secret.resource_version,
            manifest,
        )?;
        let resource_version = self.versions.next();
        // The object's own identity is the create's: a replace changes what it carries,
        // not which object it is, so the uid and the creation instant stand. The
        // revision does NOT: the object stands at the revision of this write.
        secret.resource_version = resource_version;
        secret.metadata = metadata;
        secret.secret_type = secret_type;
        secret.data = data;
        self.secret_json(namespace, name)
    }

    /// `GET /api/v1/namespaces/{namespace}/secrets/{name}`.
    pub fn secret_json(
        &self,
        namespace: &str,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let secret = self
            .namespace(namespace)?
            .secrets
            .get(name)
            .ok_or_else(|| ApiRefusal::not_found(SECRETS_RESOURCE, name))?;
        Ok(secret.to_json(namespace, name))
    }

    /// `GET /api/v1/namespaces/{namespace}/secrets`: the namespace's Secrets, as the
    /// `SecretList` a client reads — one chunk of it ([`super::kubernetes_lists`]).
    pub fn secret_list_json(
        &self,
        namespace: &str,
        request: &ListRequest,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let names: Vec<String> = self.namespace(namespace)?.secrets.keys().cloned().collect();
        Ok(listed("SecretList", &names, request, |name| {
            self.secret_json(namespace, name).ok()
        }))
    }

    /// `DELETE /api/v1/namespaces/{namespace}/secrets/{name}`: give the Secret up,
    /// answered with the `Status` a delete is answered with.
    ///
    /// What read the Secret keeps what it read: a workload is configured by the values
    /// it was given, and removing the object does not reach back into it.
    pub fn delete_secret(
        &mut self,
        namespace: &str,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let held = self
            .namespaces
            .get_mut(namespace)
            .ok_or_else(|| ApiRefusal::not_found("namespaces", namespace))?;
        held.secrets
            .remove(name)
            .ok_or_else(|| ApiRefusal::not_found(SECRETS_RESOURCE, name))?;
        Ok(deleted_status_json(SECRETS_RESOURCE, name, None))
    }
}

/// The `type` and the `data` a Secret manifest states, as the object will hold them.
///
/// `data` carries base64 ("each value must be a base64 encoded string"), so a value
/// that is not base64 encodes no data and the manifest is refused rather than stored;
/// `stringData` carries the values as text and "all keys and values are merged into the
/// data field on write, overwriting any existing values", so each is encoded and
/// written over the `data` entry of the same key. Both are string-to-string maps, read
/// through the shared reader of such a member ([`string_value_map`]), so an entry whose
/// value is not a string is refused in the same wording a label of that shape is.
fn secret_body(
    name: &str,
    manifest: &::serde_json::Value,
) -> Result<(String, BTreeMap<String, String>), ApiRefusal> {
    let mut data = string_value_map(SECRET_KIND, name, "data", manifest.get("data"))?;
    let mut stored_bytes = 0usize;
    for (key, value) in &data {
        let decoded = ::aws_smithy_types::base64::decode(value).map_err(|_| {
            invalid_member(
                SECRET_KIND,
                name,
                &format!("data[{key}]"),
                "must be base64-encoded data",
            )
        })?;
        stored_bytes = stored_bytes.saturating_add(key.len()).saturating_add(decoded.len());
    }
    let string_data =
        string_value_map(SECRET_KIND, name, "stringData", manifest.get("stringData"))?;
    for (key, value) in string_data {
        stored_bytes = stored_bytes
            .saturating_add(key.len())
            .saturating_add(value.len());
        data.insert(key, ::aws_smithy_types::base64::encode(value.as_bytes()));
    }
    if stored_bytes > MAX_SECRET_BYTES {
        return Err(ApiRefusal::invalid(format!(
            "Secret \"{name}\" is invalid: []: Too long: must have at most \
             {MAX_SECRET_BYTES} bytes"
        )));
    }
    let secret_type = match manifest.get("type") {
        None | Some(::serde_json::Value::Null) => DEFAULT_SECRET_TYPE.to_string(),
        Some(::serde_json::Value::String(stated)) => stated.clone(),
        Some(_) => {
            return Err(invalid_member(
                SECRET_KIND,
                name,
                "type",
                "must be a string",
            ))
        }
    };
    Ok((secret_type, data))
}
