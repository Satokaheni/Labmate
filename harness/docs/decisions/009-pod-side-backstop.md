# 009: The pod-side backstop

Date: 2026-12-05

## Question

On the S1 pod (2026-12-05) the pod's own runpodctl answered "Unauthorized" even to a read of its own pod, so the pod-side backup delete almost certainly cannot work. The Mac-side hard stop is tested and deleted the S1 pod cleanly. What should S2 do?

## Options

- **Mac timer; pod side honest.** The pod-side arming tests its own access and refuses loudly instead of pretending.
- **Account key on the pod.** It would be visible in get-pod output and the console, and could create or delete anything on the account.
- **Drop the pod backstop.**

## Pick

"Mac timer; pod side honest (Recommended)", by Zach, 2026-12-05.

The independent subagent (Fable 5.2, blind to the controller's pick) chose the same. An account-wide key readable in get-pod output and the console is a bigger exposure than a runaway pod at $0.69/h (about $16 a day).

Its counter-argument: the Mac timer is a single point of failure. If the Mac sleeps, loses network or dies, the pod bills. Its key-free second line is to keep the prepaid balance low with auto-pay off, so the balance itself caps spend. That is unverified; the account is PREPAID.

Built (task 9):
- the arm-time probe requires exit 0, no "unauthorized" or "Error", and the pod's own row;
- a missing `timeout` means not armed;
- the armed message says only read access was verified.

## Measurement

The S1 evidence: the pod's own runpodctl answered "Unauthorized" even to a read of its own pod (2026-12-05), and the Mac-side hard stop deleted that pod cleanly.
