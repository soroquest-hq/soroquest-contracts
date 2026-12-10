# Contract Reference

This document outlines the public interface of the SoroQuest Escrow smart
contract.

> **The arbiter is a trusted party.** `resolve_dispute` lets the bounty's
> arbiter unilaterally send the full escrowed amount to either the owner or
> the claimant while a dispute is open. The contract does not verify the
> arbiter's judgment in any way — it only enforces that the arbiter is the
> address chosen by the owner at `post_bounty` time, that it differs from
> both the owner and the claimant, and that it acts within the dispute
> window. Anyone posting or claiming a bounty is trusting that specific
> address to resolve disputes fairly. If the arbiter never acts,
> `split_unresolved` is a permissionless fallback that splits the amount
> evenly once the dispute window has passed.

## Data Types

### `BountyStatus` (Enum)

Represents the lifecycle state of a bounty.

- `Open`: Bounty is funded and available to be claimed.
- `Claimed`: A hunter has claimed the bounty and is working on it.
- `Submitted`: The claimant has submitted work; the owner is reviewing it.
- `Disputed`: The owner has rejected a submission twice; the arbiter is
  reviewing it.
- `Completed`: Work was approved (or a dispute/review resolved in the
  claimant's favor, in full or in part), and funds were released.
- `Cancelled`: Bounty was cancelled (or a dispute resolved in the owner's
  favor), and funds were returned to the owner.

### `Bounty` (Struct)

- `id`, `owner`, `title`, `description`, `amount`, `token`, `status`,
  `claimant`, `created_at` — as in previous phases.
- `arbiter: Address` — set at `post_bounty` time; resolves disputes.
- `review_window: u64` — ledgers given to the owner (and, after escalation,
  the arbiter) to act, set at `post_bounty` time.
- `claim_deadline: u64` — ledger sequence by which the bounty must be
  claimed and, once claimed, by which work must be submitted. Always set
  (no "no deadline" sentinel); a first rejection can push it later.
- `review_ends: u64` — ledger sequence after which `release_after_review`
  becomes callable. `0` until `submit_work` sets it.
- `dispute_ends: u64` — ledger sequence after which `split_unresolved`
  becomes callable. `0` until a second rejection sets it.
- `rejection_count: u32` — how many times `reject_work` has fired.
- `submission_link: Option<String>` — the claimant's most recent submission.
- `last_rejection_reason: Option<String>` — the most recent rejection's
  reason.

### `SoroQuestError` (Enum)

Numbers `1`-`9` are unchanged from earlier phases and never get reused.

- `1` `BountyNotFound`
- `2` `BountyNotOpen` — the action requires `Open` (or, for `cancel_bounty`,
  `Open` or a cancellable `Claimed`).
- `3` `BountyNotClaimed` — the action requires `Claimed`.
- `4` `AlreadyClaimed` — unused directly, covered by `BountyNotOpen`.
- `5` `NotOwner` — the caller is not the bounty's owner.
- `6` `DeadlineNotPassed` — tried to cancel a `Claimed` bounty before
  `claim_deadline`.
- `7` `InvalidAmount` — the bounty amount must be greater than zero.
- `8` `InvalidDeadline` — `claim_deadline` is not in the future.
- `9` `TransferFailed` — rarely returned directly; the SAC interface
  typically panics on transfer failure instead.
- `10` `OwnerCannotClaimOwnBounty` — `claim_bounty` called by the owner.
- `11` `ArbiterCannotBeOwner` — `post_bounty`'s `arbiter` equals `owner`.
- `12` `ClaimantCannotBeArbiter` — `claim_bounty` called by the arbiter.
- `13` `NotClaimant` — caller is not the bounty's recorded claimant.
- `14` `NotArbiter` — caller is not the bounty's recorded arbiter.
- `15` `BountyNotSubmitted` — the action requires `Submitted`.
- `16` `BountyNotDisputed` — the action requires `Disputed`.
- `17` `BountyNotApprovable` — `approve_completion` requires `Claimed`,
  `Submitted` or `Disputed`.
- `18` `ReviewWindowNotOver` — `release_after_review` called at or before
  `review_ends`.
- `19` `ReviewWindowOver` — `reject_work` called after `review_ends`.
- `20` `DisputeWindowNotOver` — `split_unresolved` called at or before
  `dispute_ends`.
- `21` `DisputeWindowOver` — `resolve_dispute` called after `dispute_ends`.
- `22` `ClaimDeadlinePassed` — `claim_bounty` or `submit_work` called after
  `claim_deadline`.
- `23` `ClaimDeadlineTooFar` — `post_bounty`'s `claim_deadline` is further
  out than ~60 days.
- `24` `InvalidReviewWindow` — `post_bounty`'s `review_window` is outside
  `[60, ~30 days]` ledgers.
- `25` `ReasonRequired` — `reject_work` called with an empty `reason`.
- `26` `TitleTooLong`
- `27` `DescriptionTooLong`
- `28` `LinkTooLong`
- `29` `ReasonTooLong`
- `30` `LinkRequired` — `submit_work` called with an empty `link`.

---

## Public Functions

### `post_bounty`

Posts a new bounty and escrows the funds.

**Parameters:**

- `owner: Address` — The creator of the bounty. Must authorize the call.
- `title: String` — Short title of the task (max 100 bytes).
- `description: String` — Detailed description (max 1,000 bytes).
- `amount: i128` — Reward amount in the token's smallest unit.
- `token: Address` — The contract address of the token (e.g., USDC).
- `claim_deadline: u64` — Ledger sequence by which the bounty must be
  claimed (and, once claimed, by which work must be submitted). Must be in
  the future and no more than ~60 days (1,036,800 ledgers) ahead.
- `arbiter: Address` — Trusted third party who resolves disputes. Must
  differ from `owner`.
- `review_window: u64` — Ledgers given to the owner to review a submission
  before `release_after_review` becomes callable, and to the arbiter once a
  dispute opens. Between 60 and 518,400 ledgers (~30 days).

**Returns:** `Result<u64, SoroQuestError>` — The new bounty ID.

```bash
stellar contract invoke --id <CONTRACT_ID> --source <OWNER_SECRET> \
  --network testnet -- post_bounty \
  --owner <OWNER_ADDRESS> --title "Fix bug" --description "Fix the login bug" \
  --amount 10000000 --token <USDC_CONTRACT_ID> --claim_deadline <LEDGER> \
  --arbiter <ARBITER_ADDRESS> --review_window 17280
```

---

### `claim_bounty`

Claims an open bounty. Allowed only while `Open` and only by
`claim_deadline`. The claimant accepts the bounty's fixed `arbiter` and
`review_window` by claiming, and must differ from both the owner and the
arbiter.

**Parameters:** `claimant: Address` (must authorize), `bounty_id: u64`.

**Returns:** `Result<(), SoroQuestError>`

---

### `submit_work`

Submits completed work for review. Allowed only while `Claimed`, only by
the recorded claimant, and only by `claim_deadline`. Starts the review
window (`review_ends = ledger + review_window`).

**Parameters:** `claimant: Address` (must authorize), `bounty_id: u64`,
`link: String` (required, non-empty, max 200 bytes).

**Returns:** `Result<(), SoroQuestError>`

---

### `approve_completion`

Approves the work and releases escrowed funds to the claimant. Allowed from
`Claimed`, `Submitted` or `Disputed`. Emits `completed`.

**Parameters:** `owner: Address` (must authorize), `bounty_id: u64`.

**Returns:** `Result<(), SoroQuestError>`

---

### `reject_work`

Rejects a submission. Allowed only while `Submitted`, only by the owner,
and only by `review_ends`. Requires a non-empty `reason` (max 500 bytes).

The **first** rejection returns the bounty to `Claimed` and extends
`claim_deadline` to the later of its current value and
`ledger + review_window`. The **second** rejection moves the bounty to
`Disputed` and sets `dispute_ends = ledger + review_window`. Always emits
`rejected` (reason and the resulting deadline); the second rejection also
emits `disputed`.

**Parameters:** `owner: Address` (must authorize), `bounty_id: u64`,
`reason: String`.

**Returns:** `Result<(), SoroQuestError>`

---

### `release_after_review`

Releases escrowed funds to the claimant once the review window has elapsed
without a decision. **Permissionless** — anyone may call it; it does not
require any authorization. Allowed only while `Submitted` and only once
`ledger > review_ends`. Emits `completed`.

**Parameters:** `bounty_id: u64`.

**Returns:** `Result<(), SoroQuestError>`

---

### `resolve_dispute`

Lets the arbiter resolve a dispute by sending the full amount to one side.
Allowed only while `Disputed`, only by the recorded arbiter, and only by
`dispute_ends`. Pays the claimant (ending `Completed`) or the owner (ending
`Cancelled`). Emits `resolved` with the amount each side received (one side
is always `0`).

**Parameters:** `arbiter: Address` (must authorize), `bounty_id: u64`,
`pay_claimant: bool`.

**Returns:** `Result<(), SoroQuestError>`

---

### `split_unresolved`

Splits an unresolved dispute's amount in half between the owner and the
claimant (any odd unit goes to the claimant), ending `Completed`.
**Permissionless.** Allowed only while `Disputed` and only once
`ledger > dispute_ends`. Emits `resolved`.

**Parameters:** `bounty_id: u64`.

**Returns:** `Result<(), SoroQuestError>`

---

### `cancel_bounty`

Cancels the bounty and returns funds to the owner. Allowed when `Open`
(always), or when `Claimed` and `claim_deadline` has passed. **Never**
allowed from `Submitted` or `Disputed` — once work has been submitted, the
bounty's outcome is settled through approval, rejection, dispute
resolution, or the permissionless escape hatches above, not cancellation.

**Parameters:** `owner: Address` (must authorize), `bounty_id: u64`.

**Returns:** `Result<(), SoroQuestError>`

---

### `get_bounty`

Retrieves a single bounty by ID. Read-only.

**Parameters:** `bounty_id: u64`.

**Returns:** `Result<Bounty, SoroQuestError>`

---

### `list_bounties`

Lists bounties in the ID range `[start_id, start_id + limit)`, optionally
filtered by status. Reads only that bounded range — never the full bounty
history — so cost does not grow with how many bounties have ever been
posted. Read-only.

**Parameters:**

- `status: Option<BountyStatus>` — Optional status filter.
- `start_id: u64` — First bounty ID to read (1-based). `0`, or a value past
  the current count, returns an empty list.
- `limit: u64` — Maximum IDs to scan, capped at 50.

**Returns:** `Vec<Bounty>`

---

### `get_bounty_count`

Gets the total number of bounties ever created. Read-only.

**Parameters:** None

**Returns:** `u64`
