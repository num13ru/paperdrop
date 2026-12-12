// SPDX-License-Identifier: GPL-2.0-only
/* Exact-build, count-only RX feasibility observer for PW6 firmware 5.17.1.0.4.
 * Adds an ordinary non-exclusive priority waiter before the processing thread.
 * Never dequeues, acknowledges, frees or modifies packets; no radio changes,
 * protected-memory patches. Default output is counts only. An additional
 * explicit opt-in can export peer AWDL actions through a bounded ring.
 * Disabled unless enabled; bounded by deadline/budget with automatic detach.
 * Deployment requires independent review and exact driver hash/config checks.
 */
#include <linux/atomic.h>
#include <linux/capability.h>
#include <linux/etherdevice.h>
#include <linux/fs.h>
#include <linux/init.h>
#include <linux/jiffies.h>
#include <linux/miscdevice.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/netdevice.h>
#include <linux/rtnetlink.h>
#include <linux/poll.h>
#include <linux/skbuff.h>
#include <linux/slab.h>
#include <linux/seqlock.h>
#include <linux/uaccess.h>
#include <linux/utsname.h>
#include <linux/vmalloc.h>
#include <linux/wait.h>
#include <linux/workqueue.h>
#include <net/cfg80211.h>
#include <net/net_namespace.h>
#include <asm/unaligned.h>

#define TARGET_KERNEL "5.15.41-lab126"
#define TARGET_DRIVER "wlan_drv_gen4m"
#define TARGET_SHA256 "bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb"
#define GLUE_ADAPTER 0x694
#define GLUE_MAIN_WAIT 0x71c
#define GLUE_RX_LOCK 0x448
#define ADAPTER_GLUE 0x30f8
#define ADAPTER_BYTES 0x4a650
#define ADAPTER_RX_HEAD 0x2804
#define ADAPTER_RX_TAIL 0x2808
#define ADAPTER_RX_COUNT 0x280c
#define RFB_SKB 0x08
#define RFB_BUFFER 0x0c
#define RFB_STATUS 0x14
#define RFB_PACKET_TYPE 0x3c
#define RFB_BYTES 0x80
#define RX_BUFFER_BYTES 2352
#define MAX_QUEUE_COUNT 4096
#define PER_WAKE_LIMIT 16
#define MAX_EXPORT_FRAME 2304
#define RING_SLOTS 32
#define MAX_CAPTURE_SECONDS 315
#define MAX_INSPECTIONS 262144
#define MAX_LEASE_MS 315000
#define LEASE_BYTES 16

static char ifname[IFNAMSIZ] = "wlan0";
static bool enable_capture;
static bool export_actions;
static bool allow_renew;
static unsigned int capture_seconds = 5, max_inspections = 256;
module_param_string(ifname, ifname, sizeof(ifname), 0400);
module_param(enable_capture, bool, 0400);
module_param(export_actions, bool, 0400);
module_param(allow_renew, bool, 0400);
module_param(capture_seconds, uint, 0400);
module_param(max_inspections, uint, 0400);
MODULE_PARM_DESC(enable_capture, "Attach count-only RX observer; false by default");
MODULE_PARM_DESC(export_actions, "Explicit opt-in to bounded peer AWDL action export; false by default");
MODULE_PARM_DESC(allow_renew, "Explicitly permit root-only live-epoch lease renewal; false by default");
MODULE_PARM_DESC(capture_seconds, "Automatic detach deadline, 1 through 315 seconds");
MODULE_PARM_DESC(max_inspections, "Descriptor observation budget, 1 through 262144");

static atomic_t wakeups = ATOMIC_INIT(0), inspections = ATOMIC_INIT(0);
static atomic_t data_descriptors = ATOMIC_INIT(0), management_descriptors = ATOMIC_INIT(0);
static atomic_t action_observations = ATOMIC_INIT(0), awdl_observations = ATOMIC_INIT(0);
static atomic_t psf_observations = ATOMIC_INIT(0), mif_observations = ATOMIC_INIT(0);
static atomic_t lock_busy = ATOMIC_INIT(0), invalid_descriptors = ATOMIC_INIT(0);
static atomic_t invalid_queues = ATOMIC_INIT(0), last_awdl_channel = ATOMIC_INIT(0);
static atomic_t peer_awdl_observations = ATOMIC_INIT(0), own_awdl_observations = ATOMIC_INIT(0);
static atomic_t exported_records = ATOMIC_INIT(0), export_drops = ATOMIC_INIT(0);
static atomic_t frame_consumer = ATOMIC_INIT(0);
struct frame_record { u16 length, channel; u8 frame[MAX_EXPORT_FRAME]; };
static struct frame_record frame_ring[RING_SLOTS];
static unsigned int read_index, write_index, queued_records;
static DEFINE_SPINLOCK(frame_lock);
static DEFINE_MUTEX(frame_read_mutex);
static DECLARE_WAIT_QUEUE_HEAD(frame_wait);
static u8 local_mac[ETH_ALEN];
static bool frames_registered;
static struct net_device *held_dev;
static struct module *held_vendor;
static u8 *glue, *adapter;
static wait_queue_head_t *driver_wait;
static wait_queue_entry_t observer;
static unsigned long observation_deadline;
static seqcount_t lease_sequence = SEQCNT_ZERO(lease_sequence);
static u32 lease_epoch, epoch_baseline, epoch_budget;
/* attached is changed only under RTNL; the callback never changes the list. */
static bool attached, active, notifier_registered;
static void release_device(void);

struct capture_lease { unsigned long deadline; u32 epoch, budget, used; };
static struct capture_lease snapshot_lease(void)
{
    struct capture_lease view;
    unsigned int sequence;
    do {
        sequence = read_seqcount_begin(&lease_sequence);
        view.deadline = observation_deadline;
        view.epoch = lease_epoch;
        view.budget = allow_renew ? epoch_budget : max_inspections;
        view.used = (u32)atomic_read(&inspections) - (allow_renew ? epoch_baseline : 0);
    } while (read_seqcount_retry(&lease_sequence, sequence));
    return view;
}
static bool capture_running(void)
{
    struct capture_lease view = snapshot_lease();
    return READ_ONCE(active) && time_before(jiffies, view.deadline) && view.used < view.budget;
}

/* Called only under the driver queue lock. No allocation or blocking lock. */
static void export_peer_action(const u8 *frame, unsigned int length, unsigned int channel)
{
    struct frame_record *record;
    unsigned long flags;

    if (!export_actions)
        return;
    if (length > MAX_EXPORT_FRAME || !spin_trylock_irqsave(&frame_lock, flags)) {
        atomic_inc(&export_drops);
        return;
    }
    if (queued_records == RING_SLOTS) {
        atomic_inc(&export_drops);
    } else {
        record = &frame_ring[write_index];
        record->length = length;
        record->channel = channel;
        memcpy(record->frame, frame, length);
        write_index = (write_index + 1) % RING_SLOTS;
        WRITE_ONCE(queued_records, queued_records + 1);
        atomic_inc(&exported_records);
    }
    spin_unlock_irqrestore(&frame_lock, flags);
}

struct code_guard { unsigned int offset, words; u32 expected[4]; };
/* Relocation-free ARM instructions from TARGET_SHA256. These check actual
 * offset-bearing instructions and bounds, not merely a generic prologue.
 */
static const struct code_guard guards[] = {
    {0x00c5c, 2, {0xe30a0650, 0xe3400004}},
    {0x00c70, 3, {0xe30a2650, 0xe3402004, 0xe3a01000}},
    {0x3cef8, 4, {0xe92d4070, 0xe2504000, 0x0a000015, 0xe2846a03}},
    {0x3cf2c, 3, {0xe59610f8, 0xe3a0000a, 0xe2811e57}},
    {0x3cf3c, 4, {0xe59600f8, 0xe1a03005, 0xe3a02001, 0xe2800e71}},
    {0x3cf4c, 3, {0xe1a01002, 0xe8bd4070, 0xe280000c}},
    {0x3c3ec, 4, {0xe28b9a03, 0xe28d2038, 0xe3a01006, 0xe59900f8}},
    {0x3c40c, 4, {0xe59a880c, 0xe3a03000, 0xe59a7804, 0xe3a01006}},
    {0x3c41c, 3, {0xe58a3804, 0xe58a3808, 0xe58a380c}},
    {0x59344, 2, {0xe2833f43, 0xe0850103}},
    {0x73e88, 1, {0xe596a694}},
    {0x39750, 3, {0xe5911008, 0xe3510000, 0x0a00000e}},
    {0x3976c, 2, {0xe594300c, 0xe5843014}},
    {0x39798, 1, {0xe3a02080}},
    {0x397ac, 2, {0xe3a01e93, 0xe59000f8}},
    {0x598f8, 4, {0xe59030bc, 0xe3a01000, 0xe59020b0, 0xe2800018}},
    {0x38de0, 3, {0xe5915014, 0xe5963000, 0xe3550000}},
    {0x38df0, 4, {0xe1d510b2, 0xe593c034, 0xe1d500b0, 0xe1a014a1}},
    {0x38e7c, 3, {0xe5842028, 0xe1a00006, 0xe1c432bc}},
    {0x3c464, 4, {0xe5d4303c, 0xe3530006, 0x0a000054, 0xe3530007}},
};

static bool linear_range(const void *pointer, size_t length)
{
    unsigned long address = (unsigned long)pointer;
    return pointer && length && address <= ULONG_MAX - (length - 1) &&
           virt_addr_valid(pointer) &&
           virt_addr_valid((const u8 *)pointer + length - 1);
}
static bool valid_object(const void *pointer, size_t length)
{
    unsigned long address = (unsigned long)pointer, last, page;

    if (!pointer || (address & 3) || !length || address > ULONG_MAX - (length - 1))
        return false;
    if (linear_range(pointer, length))
        return true;
    /* wlanAdapterCreate explicitly uses vmalloc(0x4a650). Validate every
     * covered vmalloc page; do not treat arbitrary non-linear pointers as safe.
     * Module/ioremap addresses outside this range remain rejected.
     */
    last = address + length - 1;
    if (address < VMALLOC_START || last >= VMALLOC_END)
        return false;
    for (page = address & PAGE_MASK; page <= (last & PAGE_MASK); page += PAGE_SIZE) {
        if (!vmalloc_to_page((const void *)page))
            return false;
    }
    return true;
}

/* Called under the driver's RX queue lock. Observations can repeat across
 * wakeups and must not be presented as unique received-frame counts.
 */
static void inspect_descriptor(u8 *rfb)
{
    static const u8 apple_awdl[] = {0x7f, 0x00, 0x17, 0xf2, 0x08};
    struct sk_buff *skb;
    u8 *raw, *frame, *end;
    unsigned int bytes, groups, offset, type, frame_length;
    u16 control;

    type = READ_ONCE(rfb[RFB_PACKET_TYPE]);
    if (type == 2) atomic_inc(&data_descriptors);
    else if (type == 7) atomic_inc(&management_descriptors);
    else return;
    raw = READ_ONCE(*(u8 **)(rfb + RFB_STATUS));
    skb = READ_ONCE(*(struct sk_buff **)(rfb + RFB_SKB));
    if (!valid_object(skb, sizeof(*skb)) || !linear_range(raw, 20) ||
        raw != READ_ONCE(*(u8 **)(rfb + RFB_BUFFER)) || raw != READ_ONCE(skb->data))
        goto invalid;
    end = skb_end_pointer(skb);
    if ((unsigned long)end < (unsigned long)raw || (unsigned long)end - (unsigned long)raw < 20)
        goto invalid;
    bytes = get_unaligned_le16(raw);
    if (bytes < 20 || bytes > RX_BUFFER_BYTES ||
        bytes > (unsigned long)end - (unsigned long)raw || !linear_range(raw, bytes))
        goto invalid;
    groups = (get_unaligned_le16(raw + 2) >> 9) & 15;
    offset = 20 + ((groups & 8) ? 16 : 0) + ((groups & 1) ? 16 : 0)
                + ((groups & 2) ? 8 : 0) + ((groups & 4) ? 24 : 0)
                + ((raw[6] >> 5) & 2);
    if (offset + 24 > bytes) return;
    frame = raw + offset;
    frame_length = bytes - offset;
    control = get_unaligned_le16(frame);
    if ((control & 0x00ff) != 0xd0) return;
    atomic_inc(&action_observations);
    /* Ordered/protected or DS frames are outside this first probe. */
    if ((control & 0xc300) || frame_length < 40 ||
        memcmp(frame + 24, apple_awdl, sizeof(apple_awdl))) return;
    atomic_inc(&awdl_observations);
    if (frame[30] == 0) atomic_inc(&psf_observations);
    else if (frame[30] == 3) atomic_inc(&mif_observations);
    atomic_set(&last_awdl_channel, raw[5]);
    if (ether_addr_equal_unaligned(frame + 10, local_mac)) {
        atomic_inc(&own_awdl_observations);
    } else {
        atomic_inc(&peer_awdl_observations);
        export_peer_action(frame, frame_length, raw[5]);
    }
    return;
invalid:
    atomic_inc(&invalid_descriptors);
}

static int observe_wakeup(wait_queue_entry_t *entry, unsigned int mode,
                          int wake_flags, void *key)
{
    spinlock_t *queue_lock = (spinlock_t *)(glue + GLUE_RX_LOCK);
    unsigned long flags;
    unsigned int count, limit, i, previous_exports = atomic_read(&exported_records);
    u8 *rfb, *tail, *next;

    if (!capture_running()) return 0;
    atomic_inc(&wakeups);
    /* The waitqueue spinlock is held: never wait on a driver lock. */
    if (!spin_trylock_irqsave(queue_lock, flags)) { atomic_inc(&lock_busy); return 0; }
    count = READ_ONCE(*(u32 *)(adapter + ADAPTER_RX_COUNT));
    rfb = READ_ONCE(*(u8 **)(adapter + ADAPTER_RX_HEAD));
    tail = READ_ONCE(*(u8 **)(adapter + ADAPTER_RX_TAIL));
    if (count > MAX_QUEUE_COUNT || (!count && (rfb || tail)) ||
        (count && (!valid_object(rfb, RFB_BYTES) || !valid_object(tail, RFB_BYTES) ||
                   READ_ONCE(*(u8 **)tail)))) goto invalid_queue;
    limit = min_t(unsigned int, count, PER_WAKE_LIMIT);
    for (i = 0; i < limit && capture_running(); i++) {
        if (!valid_object(rfb, RFB_BYTES)) goto invalid_queue;
        next = READ_ONCE(*(u8 **)rfb);
        if (next == rfb || (i + 1 == count && (rfb != tail || next)) ||
            (i + 1 < count && !next)) goto invalid_queue;
        atomic_inc(&inspections);
        inspect_descriptor(rfb);
        rfb = next;
    }
    spin_unlock_irqrestore(queue_lock, flags);
    if (export_actions && (atomic_read(&exported_records) != previous_exports || !capture_running()))
        wake_up_interruptible(&frame_wait);
    return 0; /* Never consume a wakeup or stop other waiters. */
invalid_queue:
    atomic_inc(&invalid_queues);
    WRITE_ONCE(active, false);
    spin_unlock_irqrestore(queue_lock, flags);
    if (export_actions)
        wake_up_interruptible(&frame_wait);
    return 0;
}

static void detach_observer(void)
{
    ASSERT_RTNL();
    WRITE_ONCE(active, false);
    if (attached) {
        /* Serializes with executing callbacks through the waitqueue lock. */
        remove_wait_queue(driver_wait, &observer);
        WRITE_ONCE(attached, false);
    }
    if (export_actions)
        wake_up_interruptible(&frame_wait);
}
static void expire_observer(struct work_struct *work);
static DECLARE_DELAYED_WORK(expiry_work, expire_observer);
static void expire_observer(struct work_struct *work)
{
    struct capture_lease view;
    unsigned long now;
    /* Also release the vendor pin, so a lost SSH session cannot indefinitely
     * prevent the normal Wi-Fi driver from unloading after the deadline.
     */
    rtnl_lock();
    view = snapshot_lease();
    now = jiffies;
    /* A renewal may win RTNL while an old timer callback is waiting for it.
     * Never detach a renewed observer using that callback's obsolete deadline.
     */
    if (attached && active && time_before(now, view.deadline))
        mod_delayed_work(system_wq, &expiry_work, view.deadline - now);
    else
        release_device();
    rtnl_unlock();
}
static int device_event(struct notifier_block *block, unsigned long event, void *ptr)
{
    if ((event == NETDEV_GOING_DOWN || event == NETDEV_UNREGISTER) &&
        netdev_notifier_info_to_dev(ptr) == held_dev)
        detach_observer();
    return NOTIFY_DONE;
}
static struct notifier_block device_notifier = { .notifier_call = device_event };

static bool verify_code(struct module *owner)
{
    unsigned long base = (unsigned long)owner->core_layout.base;
    size_t i;
    for (i = 0; i < ARRAY_SIZE(guards); i++) {
        const void *address = (const void *)(base + guards[i].offset);
        size_t length = guards[i].words * sizeof(u32);
        if (!within_module_core((unsigned long)address, owner) ||
            !within_module_core((unsigned long)address + length - 1, owner) ||
            memcmp(address, guards[i].expected, length)) {
            pr_info("kodrop_rx_probe: attach_reject stage=code_guard offset=0x%x\n", guards[i].offset);
            return false;
        }
    }
    return true;
}
static int reject_layout(const char *stage, unsigned int detail)
{
    pr_info("kodrop_rx_probe: attach_reject stage=%s detail=0x%x\n", stage, detail);
    return -ESTALE;
}
static int validate_waitqueue(wait_queue_head_t *wait)
{
    struct list_head *head = &wait->head, *next, *previous;
    unsigned long flags;
    int result = -ESTALE;
    if (!valid_object(wait, sizeof(*wait))) return -ESTALE;
    if (!spin_trylock_irqsave(&wait->lock, flags)) return -EBUSY;
    next = READ_ONCE(head->next);
    previous = READ_ONCE(head->prev);
    if ((next == head || valid_object(next, sizeof(*next))) &&
        (previous == head || valid_object(previous, sizeof(*previous))) &&
        READ_ONCE(next->prev) == head && READ_ONCE(previous->next) == head) result = 0;
    spin_unlock_irqrestore(&wait->lock, flags);
    return result;
}
static int attach_observer(void)
{
    struct device *parent;
    struct wireless_dev *wdev;
    void *chip;
    int result;
    unsigned long flags;
    ASSERT_RTNL();
    held_dev = dev_get_by_name(&init_net, ifname);
    if (!held_dev || !netif_running(held_dev) || !held_dev->ieee80211_ptr) return -ENODEV;
    for (parent = &held_dev->dev; parent; parent = parent->parent) {
        if (parent->driver && parent->driver->owner &&
            !strcmp(module_name(parent->driver->owner), TARGET_DRIVER) &&
            try_module_get(parent->driver->owner)) { held_vendor = parent->driver->owner; break; }
    }
    if (!held_vendor) return -ENODEV;
    if (!verify_code(held_vendor)) return -ESTALE;
    wdev = held_dev->ieee80211_ptr;
    ether_addr_copy(local_mac, held_dev->dev_addr);
    glue = wiphy_priv(wdev->wiphy);
    if (!valid_object(glue, GLUE_MAIN_WAIT + sizeof(wait_queue_head_t)))
        return reject_layout("glue_mapping", 0);
    if (glue != READ_ONCE(*(u8 **)netdev_priv(held_dev)))
        return reject_layout("glue_netdev_link", 0);
    adapter = READ_ONCE(*(u8 **)(glue + GLUE_ADAPTER));
    if (!valid_object(adapter, ADAPTER_BYTES))
        return reject_layout("adapter_mapping", ADAPTER_BYTES);
    if (READ_ONCE(*(u8 **)(adapter + ADAPTER_GLUE)) != glue)
        return reject_layout("adapter_glue_link", 0);
    chip = READ_ONCE(*(void **)adapter);
    if (!chip || !within_module_core((unsigned long)chip, held_vendor) ||
        !within_module_core((unsigned long)chip + 0x37, held_vendor))
        return reject_layout("chip_owner", 0);
    if (READ_ONCE(*(u32 *)((u8 *)chip + 0x34)) != 20)
        return reject_layout("chip_rxd_bytes", READ_ONCE(*(u32 *)((u8 *)chip + 0x34)));
    driver_wait = (wait_queue_head_t *)(glue + GLUE_MAIN_WAIT);
    result = validate_waitqueue(driver_wait);
    if (result) {
        pr_info("kodrop_rx_probe: attach_reject stage=waitqueue result=%d\n", result);
        return result;
    }
    init_waitqueue_func_entry(&observer, observe_wakeup);
    /* add_wait_queue preserves PRIORITY, clears EXCLUSIVE, and uses the
     * ordinary kernel list lock. Our callback returns 0 to preserve wakeups.
     */
    observer.flags = WQ_FLAG_PRIORITY;
    spin_lock_irqsave(&driver_wait->lock, flags);
    write_seqcount_begin(&lease_sequence);
    observation_deadline = jiffies + msecs_to_jiffies(capture_seconds * 1000);
    epoch_budget = max_inspections;
    write_seqcount_end(&lease_sequence);
    spin_unlock_irqrestore(&driver_wait->lock, flags);
    WRITE_ONCE(active, true);
    add_wait_queue(driver_wait, &observer);
    WRITE_ONCE(attached, true);
    schedule_delayed_work(&expiry_work, msecs_to_jiffies(capture_seconds * 1000));
    return 0;
}
static void release_device(void)
{
    ASSERT_RTNL(); detach_observer();
    if (held_dev) { dev_put(held_dev); held_dev = NULL; }
    if (held_vendor) { module_put(held_vendor); held_vendor = NULL; }
    glue = adapter = NULL; driver_wait = NULL;
}
static ssize_t probe_read(struct file *file, char __user *out, size_t count, loff_t *pos)
{
    char status[1024];
    struct capture_lease view = snapshot_lease();
    unsigned long now = jiffies;
    unsigned int used = atomic_read(&inspections);
    int length;
    if (!capable(CAP_NET_ADMIN)) return -EPERM;
    length = scnprintf(status, sizeof(status),
        "experimental=1 count_only=%u enabled=%u attached=%u active=%u capture_seconds=%u "
        "max_inspections=%u budget_exhausted=%u wakeups=%u inspections=%u data_descriptors=%u "
        "management_descriptors=%u action_observations=%u awdl_observations=%u "
        "psf_observations=%u mif_observations=%u last_awdl_channel=%u lock_busy=%u "
        "invalid_descriptors=%u invalid_queues=%u peer_awdl_observations=%u own_awdl_observations=%u "
        "exported_records=%u queued_records=%u export_drops=%u raw_payload_export=%u "
        "allow_renew=%u lease_epoch=%u lease_remaining_ms=%u epoch_budget=%u epoch_used=%u\n",
        !export_actions, enable_capture, READ_ONCE(attached), READ_ONCE(active) &&
        time_before(now, view.deadline) && view.used < view.budget,
        capture_seconds, max_inspections, view.used >= view.budget,
        atomic_read(&wakeups), used, atomic_read(&data_descriptors),
        atomic_read(&management_descriptors), atomic_read(&action_observations),
        atomic_read(&awdl_observations), atomic_read(&psf_observations),
        atomic_read(&mif_observations), atomic_read(&last_awdl_channel),
        atomic_read(&lock_busy), atomic_read(&invalid_descriptors), atomic_read(&invalid_queues),
        atomic_read(&peer_awdl_observations), atomic_read(&own_awdl_observations),
        atomic_read(&exported_records), READ_ONCE(queued_records), atomic_read(&export_drops), export_actions,
        allow_renew, view.epoch, time_before(now, view.deadline) && active && view.used < view.budget
            ? jiffies_to_msecs(view.deadline - now) : 0, view.budget, view.used);
    return simple_read_from_buffer(out, count, pos, status, length);
}
static int parse_renewal(const u8 *record, u32 maximum_budget,
                          u32 *milliseconds, u32 *budget, u32 *expected)
{
    if (memcmp(record, "KRL1", 4)) return -EINVAL;
    *milliseconds = record[4] | ((u32)record[5] << 8) |
        ((u32)record[6] << 16) | ((u32)record[7] << 24);
    *budget = record[8] | ((u32)record[9] << 8) |
        ((u32)record[10] << 16) | ((u32)record[11] << 24);
    *expected = record[12] | ((u32)record[13] << 8) |
        ((u32)record[14] << 16) | ((u32)record[15] << 24);
    if (*milliseconds < 100 || *milliseconds > MAX_LEASE_MS ||
        !*budget || *budget > maximum_budget) return -EINVAL;
    return 0;
}
static ssize_t probe_write(struct file *file, const char __user *input,
                            size_t count, loff_t *pos)
{
    u8 record[LEASE_BYTES];
    u32 milliseconds, budget, expected;
    struct capture_lease view;
    unsigned long flags;
    int result;
    if (!capable(CAP_NET_ADMIN) || !capable(CAP_SYS_RAWIO)) return -EPERM;
    if (!allow_renew || !enable_capture) return -EACCES;
    if (count != sizeof(record)) return -EINVAL;
    if (copy_from_user(record, input, sizeof(record))) return -EFAULT;
    result = parse_renewal(record, MAX_INSPECTIONS, &milliseconds, &budget, &expected);
    if (result) return result;
    rtnl_lock();
    if (!attached || !active || !driver_wait) { result = -ENODEV; goto out; }
    /* Serialize budget/deadline replacement with every observer callback. */
    spin_lock_irqsave(&driver_wait->lock, flags);
    view = snapshot_lease();
    if (time_after_eq(jiffies, view.deadline)) result = -ETIME;
    else if (view.used >= view.budget) result = -EDQUOT;
    else if (expected != lease_epoch) result = -ESTALE;
    else if (lease_epoch == U32_MAX) result = -EOVERFLOW;
    else {
        write_seqcount_begin(&lease_sequence);
        observation_deadline = jiffies + msecs_to_jiffies(milliseconds);
        epoch_baseline = (u32)atomic_read(&inspections);
        epoch_budget = budget;
        lease_epoch++;
        write_seqcount_end(&lease_sequence);
    }
    spin_unlock_irqrestore(&driver_wait->lock, flags);
    if (!result) mod_delayed_work(system_wq, &expiry_work, msecs_to_jiffies(milliseconds));
out:
    rtnl_unlock();
    return result ? result : sizeof(record);
}
static const struct file_operations probe_ops = {
    .owner = THIS_MODULE, .read = probe_read, .write = probe_write, .llseek = no_llseek,
};
static struct miscdevice probe_device = {
    .minor = MISC_DYNAMIC_MINOR, .name = "kodrop_rx_probe", .fops = &probe_ops, .mode = 0600,
};

static int frames_open(struct inode *inode, struct file *file)
{
    if (!capable(CAP_NET_ADMIN) || !export_actions)
        return -EPERM;
    if (atomic_cmpxchg(&frame_consumer, 0, 1))
        return -EBUSY;
    return 0;
}
static int frames_release(struct inode *inode, struct file *file)
{
    atomic_set(&frame_consumer, 0);
    return 0;
}
static ssize_t frames_read(struct file *file, char __user *out, size_t count, loff_t *pos)
{
    struct frame_record *record;
    unsigned long flags;
    unsigned int length;
    u8 *buffer;
    ssize_t result;

    if (!capable(CAP_NET_ADMIN) || !export_actions)
        return -EPERM;
    if (!count)
        return 0;
    if (count < 8)
        return -EMSGSIZE;
    if (file->f_flags & O_NONBLOCK) {
        if (!mutex_trylock(&frame_read_mutex))
            return -EAGAIN;
    } else if (mutex_lock_interruptible(&frame_read_mutex)) {
        return -ERESTARTSYS;
    }
    buffer = kmalloc(MAX_EXPORT_FRAME + 8, GFP_KERNEL);
    if (!buffer) { result = -ENOMEM; goto unlock_read; }
    for (;;) {
        spin_lock_irqsave(&frame_lock, flags);
        if (queued_records) {
            record = &frame_ring[read_index];
            length = record->length;
            if (count < length + 8) {
                spin_unlock_irqrestore(&frame_lock, flags);
                result = -EMSGSIZE;
                break;
            }
            memcpy(buffer, "KRX1", 4);
            put_unaligned_le16(length, buffer + 4);
            put_unaligned_le16(record->channel, buffer + 6);
            memcpy(buffer + 8, record->frame, length);
            spin_unlock_irqrestore(&frame_lock, flags);
            /* Keep the front record queued until the user copy succeeds.
             * Only this serialized reader removes it; the producer never
             * overwrites queued records, even while this copy can sleep.
             */
            if (copy_to_user(out, buffer, length + 8)) {
                result = -EFAULT;
                break;
            }
            spin_lock_irqsave(&frame_lock, flags);
            read_index = (read_index + 1) % RING_SLOTS;
            WRITE_ONCE(queued_records, queued_records - 1);
            spin_unlock_irqrestore(&frame_lock, flags);
            result = length + 8;
            break;
        }
        spin_unlock_irqrestore(&frame_lock, flags);
        if (!capture_running()) { result = 0; break; }
        if (file->f_flags & O_NONBLOCK) { result = -EAGAIN; break; }
        if (wait_event_interruptible(frame_wait,
                READ_ONCE(queued_records) || !capture_running())) {
            result = -ERESTARTSYS;
            break;
        }
    }
    kfree(buffer);
unlock_read:
    mutex_unlock(&frame_read_mutex);
    return result;
}
static __poll_t frames_poll(struct file *file, poll_table *wait)
{
    poll_wait(file, &frame_wait, wait);
    if (READ_ONCE(queued_records))
        return EPOLLIN | EPOLLRDNORM;
    if (!capture_running())
        return EPOLLHUP;
    return 0;
}
static const struct file_operations frames_ops = {
    .owner = THIS_MODULE, .open = frames_open, .release = frames_release,
    .read = frames_read, .poll = frames_poll, .llseek = no_llseek,
};
static struct miscdevice frames_device = {
    .minor = MISC_DYNAMIC_MINOR, .name = "kodrop_rx_frames", .fops = &frames_ops, .mode = 0600,
};
static bool valid_capture_limits(void)
{
    return capture_seconds && capture_seconds <= MAX_CAPTURE_SECONDS &&
        max_inspections && max_inspections <= MAX_INSPECTIONS && (!allow_renew || enable_capture);
}

static int __init probe_init(void)
{
    int result;
    BUILD_BUG_ON(sizeof(void *) != 4);
    BUILD_BUG_ON(sizeof(spinlock_t) != 4);
    BUILD_BUG_ON(offsetof(wait_queue_head_t, head) != 4);
    BUILD_BUG_ON(offsetof(struct net_device, ieee80211_ptr) != 0x1d8);
    BUILD_BUG_ON(offsetof(struct sk_buff, data) != 0xbc);
    BUILD_BUG_ON(offsetof(struct sk_buff, tail) != 0xb0);
    if (strcmp(utsname()->release, TARGET_KERNEL)) return -ENODEV;
    if (!valid_capture_limits())
        return -EINVAL;
    if (export_actions && !enable_capture)
        return -EINVAL;
    if (enable_capture && (!capable(CAP_NET_ADMIN) || !capable(CAP_SYS_RAWIO))) return -EPERM;
    result = misc_register(&probe_device);
    if (result || !enable_capture) return result;
    if (export_actions) {
        result = misc_register(&frames_device);
        if (result) goto deregister_misc;
        frames_registered = true;
    }
    result = register_netdevice_notifier(&device_notifier);
    if (result) goto deregister_misc;
    notifier_registered = true;
    rtnl_lock();
    result = attach_observer();
    if (result) release_device();
    rtnl_unlock();
    if (!result) return 0;
    unregister_netdevice_notifier(&device_notifier);
    notifier_registered = false;
deregister_misc:
    if (frames_registered) {
        misc_deregister(&frames_device);
        frames_registered = false;
    }
    misc_deregister(&probe_device);
    return result;
}
static void __exit probe_exit(void)
{
    cancel_delayed_work_sync(&expiry_work);
    if (notifier_registered) unregister_netdevice_notifier(&device_notifier);
    rtnl_lock(); release_device(); rtnl_unlock();
    if (frames_registered) misc_deregister(&frames_device);
    misc_deregister(&probe_device);
}
module_init(probe_init);
module_exit(probe_exit);
MODULE_LICENSE("GPL");
MODULE_INFO(kodrop_driver_sha256, TARGET_SHA256);
MODULE_DESCRIPTION("Exact PW12 bounded RX observer; optional peer-action export, disabled by default");
