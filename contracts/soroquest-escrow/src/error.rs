use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum SoroQuestError {
    // --- Phase 1/2 errors. Numbers are load-bearing (indexers/clients match
    // on them) and must never change. ---
    BountyNotFound = 1,
    BountyNotOpen = 2,
    BountyNotClaimed = 3,
    AlreadyClaimed = 4,
    NotOwner = 5,
    DeadlineNotPassed = 6,
    InvalidAmount = 7,
    InvalidDeadline = 8,
    TransferFailed = 9,

    // --- Phase 3: escrow-protection errors. ---
    /// The owner tried to claim their own bounty (claim_bounty no longer
    /// returns `NotOwner` for this case).
    OwnerCannotClaimOwnBounty = 10,
    /// `post_bounty`'s `arbiter` must differ from `owner`.
    ArbiterCannotBeOwner = 11,
    /// `claim_bounty`'s caller must differ from the bounty's arbiter.
    ClaimantCannotBeArbiter = 12,
    /// Caller is not the bounty's recorded claimant.
    NotClaimant = 13,
    /// Caller is not the bounty's recorded arbiter.
    NotArbiter = 14,
    /// The action requires the bounty to be in the `Submitted` state.
    BountyNotSubmitted = 15,
    /// The action requires the bounty to be in the `Disputed` state.
    BountyNotDisputed = 16,
    /// `approve_completion` requires `Claimed`, `Submitted` or `Disputed`.
    BountyNotApprovable = 17,
    /// `release_after_review` called before `review_ends` has passed.
    ReviewWindowNotOver = 18,
    /// `reject_work` called after `review_ends` has passed.
    ReviewWindowOver = 19,
    /// `split_unresolved` called before `dispute_ends` has passed.
    DisputeWindowNotOver = 20,
    /// `resolve_dispute` called after `dispute_ends` has passed.
    DisputeWindowOver = 21,
    /// `claim_bounty` or `submit_work` called after `claim_deadline`.
    ClaimDeadlinePassed = 22,
    /// `post_bounty`'s `claim_deadline` is further out than the allowed cap.
    ClaimDeadlineTooFar = 23,
    /// `post_bounty`'s `review_window` is outside the allowed bounds.
    InvalidReviewWindow = 24,
    /// `reject_work` requires a non-empty `reason`.
    ReasonRequired = 25,
    /// `title` exceeds the maximum allowed length.
    TitleTooLong = 26,
    /// `description` exceeds the maximum allowed length.
    DescriptionTooLong = 27,
    /// `link` exceeds the maximum allowed length.
    LinkTooLong = 28,
    /// `reason` exceeds the maximum allowed length.
    ReasonTooLong = 29,
    /// `submit_work` called with an empty `link`.
    LinkRequired = 30,
}
