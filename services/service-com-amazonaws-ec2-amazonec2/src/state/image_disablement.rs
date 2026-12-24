// SPDX-License-Identifier: CC0-1.0

//! Whether one AMI of the account is USABLE: the `Image$State` reading `DisableImage` takes
//! away and `EnableImage` gives back, and what losing it does to the image's sharing.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.
//!
//! "Sets the AMI state to `disabled` and removes all launch permissions from the AMI. A
//! disabled AMI can't be used for instance launches. A disabled AMI can't be shared. If an AMI
//! was public or previously shared, it is made private. If an AMI was shared with an Amazon Web
//! Services account, organization, or Organizational Unit, they lose access to the disabled
//! AMI" (`DisableImage`): disabling is therefore TWO facts of one image written together — the
//! state it stands in and who may launch from it — so
//! [`ComAmazonawsEc2Amazonec2State::disable_image`] is the one writer of both and no caller can
//! leave an image `disabled` that is still shared.
//!
//! "Re-enables a disabled AMI. The re-enabled AMI is marked as `available` and can be used for
//! instance launches, appears in describe operations, and can be shared. Amazon Web Services
//! accounts, organizations, and Organizational Units that lost access to the AMI when it was
//! disabled do not regain access automatically" (`EnableImage`): the other end therefore writes
//! the STATE alone ([`ComAmazonawsEc2Amazonec2State::enable_image`]) and only over a DISABLED
//! image — the grants the disable dropped are gone, "once the AMI is available, it can be shared
//! with them again" through `ModifyImageAttribute` like any other share, and an image standing
//! in a state its own lifecycle owes a move out of is left where it is rather than carried to
//! `available` early.
//!
//! Neither end is a move the clock owes: the state the call answers is the state the image
//! stands in by the time it is answered, which is why both are written inside the call and read
//! straight back out of the store ([`ComAmazonawsEc2Amazonec2State::image_state`]).
//!
//! The state is also a fact the LAUNCH path reads: "a disabled AMI can't be used for instance
//! launches", so [`require_image_not_disabled`] is the one refusal that rule is answered with —
//! the AMI is no longer USABLE rather than absent, so the id earns the same
//! `InvalidAMIID.Unavailable` a deregistered image's id does, under the sentence EC2 words that
//! cause with ([`image_disabled_for_launch`]).

use super::{
    ComAmazonawsEc2Amazonec2State, IMAGE_STATE_AVAILABLE, IMAGE_STATE_DISABLED,
    INVALID_AMI_ID_UNAVAILABLE, echoed_resource_id,
};
use crate::scaffolded::Scaffolded;

/// Is the AMI `image_id` names one its owner has DISABLED?
///
/// Read off the one member a disablement writes ([`IMAGE_STATE_DISABLED`]), so every rule that
/// turns on "this AMI is out of use" asks the same question of the same fact. An id this store
/// holds no image for is not disabled: it is absent, which is the resolvers' own answer.
pub fn image_is_disabled(store: &ComAmazonawsEc2Amazonec2State, image_id: &str) -> bool {
    store
        .images
        .get(image_id)
        .is_some_and(|image| image.state.as_deref() == Some(IMAGE_STATE_DISABLED))
}

/// Refuse a LAUNCH from an AMI its owner has DISABLED: HTTP 400
/// [`INVALID_AMI_ID_UNAVAILABLE`], `AMI '<id>' is disabled, and cannot be run`.
///
/// "A disabled AMI can't be used for instance launches" (`DisableImage`): the image is still
/// there and the id still reads — what it has lost is its usability — so the launch earns the
/// code EC2 answers for an AMI id that is no longer usable, the one a deregistered image's id
/// earns too ([`super::invalid_ami_id_unavailable`]), under the sentence EC2 words THIS cause
/// with: it names the AMI and says what is wrong with it. The fixed text is EC2's; its one
/// variable part is the id the REQUEST carried, echoed under the bound every quoted id of this
/// crate is held to ([`echoed_resource_id`]).
pub fn image_disabled_for_launch<E>(image_id: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_AMI_ID_UNAVAILABLE,
        400,
        format!(
            "AMI '{}' is disabled, and cannot be run",
            echoed_resource_id(image_id)
        ),
    )
}

/// Refuse an `ImageId` a call means to LAUNCH from whose image its owner has DISABLED, through
/// the one wording of that refusal ([`image_disabled_for_launch`]).
pub fn require_image_not_disabled<E>(
    store: &ComAmazonawsEc2Amazonec2State,
    image_id: &str,
) -> Result<(), Scaffolded<E>> {
    if image_is_disabled(store, image_id) {
        return Err(image_disabled_for_launch(image_id));
    }
    Ok(())
}

impl ComAmazonawsEc2Amazonec2State {
    /// The `Image$State` the AMI `image_id` stands in, as the store holds it: `None` for an
    /// image that carries none, or no image at all.
    ///
    /// The read-back both ends of the disablement answer from, so what a caller is told is the
    /// state a later `DescribeImages` of the same image reports.
    pub fn image_state(&self, image_id: &str) -> Option<String> {
        self.images.get(image_id).and_then(|image| image.state.clone())
    }

    /// Disable the AMI `image_id` names, and answer whether there was one to disable.
    ///
    /// The ONE writer of a disablement, so the two facts it writes cannot drift apart: the
    /// image is left in [`IMAGE_STATE_DISABLED`] — which is what keeps it out of a report that
    /// did not ask for disabled images — and every launch permission on it is dropped through
    /// the one writer of that whole attribute
    /// ([`Self::reset_image_launch_permissions`]), so a public image is made private and an
    /// account, organization or organizational unit it was shared with loses access.
    ///
    /// Repeating it is idempotent: an image already disabled and shared with nobody is left
    /// exactly as it stands.
    pub fn disable_image(&mut self, image_id: &str) -> bool {
        if !self.set_image_state(image_id, IMAGE_STATE_DISABLED) {
            return false;
        }
        // "Removes all launch permissions from the AMI … if an AMI was public or previously
        // shared, it is made private": the attribute goes back to the launch permissions a
        // register gives an image, which is exactly what its reset writes — the explicit
        // grants dropped and the `all` group (the image's own `Public` member) taken away.
        self.reset_image_launch_permissions(image_id);
        true
    }

    /// Re-enable the AMI `image_id` names, and answer whether it is `available` afterwards.
    ///
    /// The mirror of [`Self::disable_image`] for the STATE and for nothing else: "re-enables a
    /// DISABLED AMI … the re-enabled AMI is marked as `available`", and the accounts,
    /// organizations and Organizational Units that lost access when it was disabled "do not
    /// regain access automatically", so the launch permissions are left exactly as the disable
    /// left them.
    ///
    /// Only a DISABLED image is written: the state of an image that stands anywhere else is the
    /// state its own lifecycle put it in — a `pending` AMI a copy is still assembling reaches
    /// `available` on the store's clock
    /// ([`Self::materialize_due_image_copies`]) and nothing else may carry it there early — so
    /// this answers whether the image is `available`, which an already-available AMI is and an
    /// image the clock still owes its move is not.
    pub fn enable_image(&mut self, image_id: &str) -> bool {
        if super::image_is_disabled(self, image_id) {
            self.set_image_state(image_id, IMAGE_STATE_AVAILABLE);
        }
        self.image_state(image_id).as_deref() == Some(IMAGE_STATE_AVAILABLE)
    }

    /// Write `state` as the `Image$State` of the AMI `image_id` names, and answer whether
    /// there was such an image to write to.
    ///
    /// The one place that member is written after the image is stored, so the two ends of the
    /// disablement put the state in the same place and every read of the image reports what
    /// the last change left. `state` is a member of the `ImageState` catalog
    /// (`crate::ops::types::IMAGE_STATE_VALUES`) and so is of bounded size, nothing
    /// caller-chosen reaching it: the store's byte budget is unchanged by it, the way
    /// `Image$Public` is.
    fn set_image_state(&mut self, image_id: &str, state: &str) -> bool {
        let Some(image) = self.images.get_mut(image_id) else {
            return false;
        };
        image.state = Some(state.to_string());
        true
    }
}
