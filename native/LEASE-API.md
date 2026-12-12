# Explicit native lease renewal

Renewal is disabled by default. Continuous sessions must explicitly load both
helpers with `allow_renew=1` and their usual enable parameters. Device nodes
remain root-only; writes require `CAP_NET_ADMIN` and `CAP_SYS_RAWIO`.
Existing finite mode, default budgets, frame checks, driver opcode guards, and
rate limits are unchanged.

Write one complete 16-byte record to `/dev/kodrop_rx_probe` or
`/dev/kodrop_tx_probe`:

| Offset | Value |
| --- | --- |
| 0 | ASCII `KRL1` |
| 4 | Little-endian u32 lease duration in milliseconds, 100..315000 |
| 8 | Little-endian u32 replacement epoch budget, 1..262144 RX or 1..65536 TX |
| 12 | Little-endian u32 expected current `lease_epoch` |

A successful write returns 16 and increments the epoch. Epoch starts at 0;
wrap is refused. Reopen the status endpoint after writing to verify the new
epoch: these status files do not support seeking. TX records still use `KTX1`
and retain all existing validation.

Status includes `allow_renew`, `lease_epoch`, `lease_remaining_ms`, `epoch_budget`,
and `epoch_used`, alongside cumulative `attempted`/`inspections`. Renewal replaces
the budget and establishes a new baseline; it does not bank unused credits,
reset cumulative counters, refill TX tokens, transmit packets, configure a radio,
or attach an observer. In renewable mode TX's initial lease begins at module
load. Finite TX mode still starts its admission deadline at the first validated
attempt. The runtime requests 30-second leases and renews only while its separate
GUI/service heartbeat checks pass.

Expired leases cannot be revived. An exhausted epoch cannot be renewed after a
consumer may already have observed EOF. Detached/invalid RX remains detached.
Typical errors are `EACCES` for renewal not enabled, `ETIME` for expiry,
`EDQUOT` for exhausted credits, `ESTALE` for an old epoch, `EOVERFLOW` at the epoch
counter limit, and `ENODEV` for detached RX. Invalid length/magic/ranges fail;
no failure changes a lease or sends a frame.

RX renewal holds RTNL and the driver's waitqueue lock; seqcount snapshots keep
deadline/budget/baseline consistent for concurrent readers. The old delayed-work
callback rechecks the current deadline under RTNL before detaching, so a callback
already waiting when renewal wins cannot undo that renewal. Module removal still
cancels delayed work synchronously before releasing device/module references.
TX uses its existing admission mutex for both renewal and frame admission.

`python3 native/test_limits.py -v` exercises finite boundaries and 32-bit jiffies
wrap. `python3 native/test_leases.py -v` runs the actual extracted renewal code
with fake locks/workqueue primitives, covering CAS replay, exhausted/expired
grants, detached RX, token retention, epoch overflow, and the old-expiry race.
These offline checks supplement ABI verification and independent review; they
do not claim a live renewal test.
