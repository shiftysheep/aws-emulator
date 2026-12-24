// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier of a `.../methods/{httpMethod}/integration[/responses/{statusCode}]`
//! address a refusal names when the address resolves to nothing.
//!
//! A refusal names the FIRST LINK OF THE ADDRESS that does not resolve, so a caller reads off
//! the sentence which record it has to create before the call it tried can work: the resource
//! above every method is resolved first and reported as the resource; a verb that names no
//! method of that resource is reported as the METHOD ([`NO_SUCH_METHOD`]), whatever the call
//! below it was reaching for, because the method is the link that is missing and a repair flow
//! has to `PutMethod` before it can `PutIntegration`; a method that stands with an empty
//! integration slot is reported as the INTEGRATION ([`NO_SUCH_INTEGRATION`]); and the
//! `statusCode` half below the integration is reported as the status code once the integration
//! stands.
//!
//! Shared by every call addressed at a method, at an integration or at one of its integration
//! responses, so each one resolves the chain the same way and states the same sentence for the
//! same unresolvable record.

use super::*;

impl ResourceEntry {
    /// The method a `.../methods/{httpMethod}` address names on this resource, or the
    /// sentence that address is refused with.
    ///
    /// A method's verb is an IDENTIFIER resolved exactly as the request spelled it
    /// ([`crate::ops::put_method::method_key`]), so a verb outside the catalog — or one of
    /// them in another letter case — names no method here.
    pub fn method(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.methods
            .get(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The same lookup as [`Self::method`], for a call that WRITES on the method it
    /// addresses — its integration, or one of that integration's responses.
    pub fn method_mut(&mut self, http_method: &str) -> Result<&mut MethodEntry, String> {
        self.methods
            .get_mut(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }
}

impl MethodEntry {
    /// The integration this method carries, or the sentence an address below an empty slot
    /// is refused with.
    ///
    /// An integration carries no identifier of its own — it is the ONE record the method
    /// holds — so the slot being empty is what makes it absent, and this sentence is reached
    /// only once the method above it STANDS: a verb that names no method of the resource is
    /// reported as the method instead ([`ResourceEntry::method`]).
    pub fn integration(&self) -> Result<&GetIntegrationOutput, String> {
        self.integration
            .as_ref()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::integration`], for a call that WRITES through the
    /// integration — one of its integration responses.
    pub fn integration_mut(&mut self) -> Result<&mut GetIntegrationOutput, String> {
        self.integration
            .as_mut()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}
