// SPDX-License-Identifier: GPL-2.0-only
/*
 * Experimental one-frame TX probe for the exact PW6 5.17.1.0.4 WLAN build.
 *
 * Loading this module never transmits, changes channels, enables monitor mode,
 * or patches firmware. A privileged write, explicit enable_tx=1, a runtime
 * driver address, matching ARM instructions and an available budget are needed.
 * A successful write proves only that the vendor driver accepted the request;
 * an independent receiver must prove over-the-air transmission.
 */
#include <linux/capability.h>
#include <linux/etherdevice.h>
#include <linux/fs.h>
#include <linux/ieee80211.h>
#include <linux/init.h>
#include <linux/jiffies.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/netdevice.h>
#include <linux/rtnetlink.h>
#include <linux/slab.h>
#include <linux/uaccess.h>
#include <linux/utsname.h>
#include <net/cfg80211.h>
#include <net/net_namespace.h>

#define MAX_FRAME 2304
#define REQUEST_HEADER 8
#define TOKEN_BURST 8
#define MAX_TX_BUDGET 65536
#define MAX_TX_LIFETIME_MS 315000
#define LEASE_BYTES 16
#define TARGET_KERNEL "5.15.41-lab126"
#define TARGET_DRIVER "wlan_drv_gen4m"
#define TARGET_SHA256 "bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb"
#define MGMT_TX_OFFSET 0xa3678

static char ifname[IFNAMSIZ] = "wlan0";
static unsigned int tx_address;
static bool enable_tx;
static bool wait_ack;
static bool direct_msdu;
static bool force_ofdm12;
static bool allow_renew;
static unsigned int tx_budget = 1;
static unsigned int tx_lifetime_ms = 15000;
static unsigned int tx_rate = 100;
module_param_string(ifname, ifname, sizeof(ifname), 0400);
module_param(tx_address, uint, 0400);
module_param(enable_tx, bool, 0400);
module_param(wait_ack, bool, 0400);
module_param(direct_msdu, bool, 0400);
module_param(force_ofdm12, bool, 0400);
module_param(allow_renew, bool, 0400);
module_param(tx_budget, uint, 0400);
module_param(tx_lifetime_ms, uint, 0400);
module_param(tx_rate, uint, 0400);
MODULE_PARM_DESC(tx_address, "Current mtk_cfg80211_mgmt_tx address from exact driver kallsyms");
MODULE_PARM_DESC(enable_tx, "Explicitly permit writes; false by default");
MODULE_PARM_DESC(wait_ack, "Request vendor ACK status; false by default, enable for unicast probes");
MODULE_PARM_DESC(direct_msdu, "Use individually guarded low-level vendor MSDU APIs; false by default");
MODULE_PARM_DESC(force_ofdm12, "Direct mode only: explicitly use verified OFDM12 rate code; false by default");
MODULE_PARM_DESC(allow_renew, "Explicitly permit root-only live-epoch lease renewal; false by default");
MODULE_PARM_DESC(tx_budget, "Maximum attempted frames before reload; 1 by default, maximum 65536");
MODULE_PARM_DESC(tx_lifetime_ms, "TX admission window from first valid attempt; default 15000, maximum 315000 ms");
MODULE_PARM_DESC(tx_rate, "TX admission tokens per second; default 100, maximum 200, burst 8");

static DEFINE_MUTEX(probe_mutex);
static unsigned int attempted;
static int last_result;
static u64 last_cookie;
static bool session_started;
static unsigned long session_deadline, refill_tick;
static unsigned int tokens = TOKEN_BURST, token_remainder, rate_refused;
static u32 lease_epoch, epoch_baseline, epoch_budget;

static u32 epoch_used(void)
{
    return allow_renew ? attempted - epoch_baseline : attempted;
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
    if (*milliseconds < 100 || *milliseconds > MAX_TX_LIFETIME_MS ||
        !*budget || *budget > maximum_budget) return -EINVAL;
    return 0;
}

static ssize_t renew_lease(const char __user *input)
{
    u8 record[LEASE_BYTES];
    u32 milliseconds, budget, expected;
    int result;
    if (!allow_renew || !enable_tx || !direct_msdu) return -EACCES;
    if (copy_from_user(record, input, sizeof(record))) return -EFAULT;
    result = parse_renewal(record, MAX_TX_BUDGET, &milliseconds, &budget, &expected);
    if (result) return result;
    mutex_lock(&probe_mutex);
    if (!session_started || time_after_eq(jiffies, session_deadline)) result = -ETIME;
    else if (epoch_used() >= epoch_budget) result = -EDQUOT;
    else if (expected != lease_epoch) result = -ESTALE;
    else if (lease_epoch == U32_MAX) result = -EOVERFLOW;
    else {
        session_deadline = jiffies + msecs_to_jiffies(milliseconds);
        epoch_baseline = attempted;
        epoch_budget = budget;
        lease_epoch++;
        /* Never reset tokens, refill_tick, rate_refused or cumulative counters. */
    }
    mutex_unlock(&probe_mutex);
    return result ? result : LEASE_BYTES;
}

/* Called under probe_mutex after the frame and driver identity are validated.
 * Rate refusal allocates no vendor packet and consumes no attempt budget.
 * There is no timer callback or automatic transmission to outlive the module.
 */
static int admit_tx(void)
{
    unsigned long now = jiffies;
    unsigned long elapsed;
    unsigned int scaled, added;

    if (session_started && time_after_eq(now, session_deadline))
        return -ETIME;
    if (!session_started) {
        session_started = true;
        session_deadline = now + msecs_to_jiffies(tx_lifetime_ms);
        refill_tick = now;
    }
    elapsed = now - refill_tick;
    if (elapsed >= HZ) {
        tokens = TOKEN_BURST;
        token_remainder = 0;
    } else if (elapsed) {
        /* elapsed < HZ and rate <= 200: this multiplication fits a u32. */
        scaled = elapsed * tx_rate + token_remainder;
        added = scaled / HZ;
        token_remainder = scaled % HZ;
        tokens = min_t(unsigned int, TOKEN_BURST, tokens + added);
    }
    refill_tick = now;
    if (!tokens) {
        rate_refused++;
        return -EAGAIN;
    }
    tokens--;
    return 0;
}

typedef int (*vendor_tx_fn)(struct wiphy *, struct wireless_dev *,
                            struct cfg80211_mgmt_tx_params *, u64 *);

#include "vendor_guards.h"

static bool verify_direct_apis(struct module *owner)
{
    unsigned int i;
    unsigned long base = (unsigned long)owner->core_layout.base;
    for (i = 0; i < ARRAY_SIZE(direct_guards); i++) {
        const struct vendor_guard *g = &direct_guards[i];
        unsigned long address = base + g->offset + g->check_offset;
        if (!within_module_core(address + g->length - 1, owner) ||
            memcmp((void *)address, g->code, g->length))
            return false;
    }
    return true;
}

static u8 *get_adapter(struct net_device *dev)
{
    u8 *glue = wiphy_priv(dev->ieee80211_ptr->wiphy);
    u8 *adapter;
    if (glue != *(void **)netdev_priv(dev))
        return NULL;
    /* Both offsets are read directly in nicProcessRxInterrupt/GLUE ioctl code. */
    adapter = READ_ONCE(*(u8 **)(glue + 0x694));
    if (!adapter || READ_ONCE(*(u8 **)(adapter + 0x30f8)) != glue)
        return NULL;
    return adapter;
}

static int send_direct(struct module *owner, struct net_device *dev,
                       const u8 *frame, unsigned int len)
{
    typedef void *(*alloc_fn)(void *, u32, const char *);
    typedef void (*free_fn)(void *, void *);
    typedef u32 (*done_fn)(void *, void *, u32);
    typedef void (*set_packet_fn)(void *, void *, u8, u8, u8, u16, done_fn, u8);
    typedef void (*option_fn)(void *, u32, u8);
    typedef void (*control_fn)(void *, u8, u8);
    typedef u32 (*enqueue_fn)(void *, void *);
    typedef u8 (*bss_fn)(struct net_device *);
    typedef void (*fixed_rate_fn)(void *, u16, u8, u8, u8);
    unsigned long base = (unsigned long)owner->core_layout.base;
    u8 *adapter, *packet;
    void *msdu;
    u8 bss, station;
    bool multicast = is_multicast_ether_addr(frame + 4);

    if (!verify_direct_apis(owner))
        return -ESTALE;
    adapter = get_adapter(dev);
    if (!adapter)
        return -ENODEV;
    bss = ((bss_fn)(base + direct_guards[6].offset))(dev);
    if (bss >= 5)
        return -ENODEV;
    msdu = ((alloc_fn)(base + direct_guards[0].offset))(adapter, len + 8,
                                                        "kodrop_tx_probe");
    if (!msdu)
        return -ENOMEM;
    /* Verified in _mtk_cfg80211_mgmt_tx at 0xa33f4 and cnmPktAlloc at 0xe8b3c:
     * MSDU+8 is its allocated packet buffer. MAC_TX_RESERVED_FIELD is zero.
     */
    packet = READ_ONCE(*(u8 **)((u8 *)msdu + 8));
    if (!packet) {
        ((free_fn)(base + direct_guards[1].offset))(adapter, msdu);
        return -ENOMEM;
    }
    memcpy(packet, frame, len);
    station = multicast ? 0xff : 0xfe;
    ((set_packet_fn)(base + direct_guards[2].offset))(
        adapter, msdu, bss, station, 24, len,
        (done_fn)(base + direct_guards[7].offset), 0);
    /* Exact nicTxFillDescByPktOption tests option bit0 and sets TXD NO_ACK. */
    ((option_fn)(base + direct_guards[3].offset))(msdu, 1,
                                                   multicast || !wait_ack);
    ((control_fn)(base + direct_guards[4].offset))(msdu, 1, 1); /* FORCE_TX */
    if (force_ofdm12) {
        /* Exact .rodata OFDM table+0x21f4 contains rate codes in order:
         * 6,9,12,18,24,36,48,54 Mbps; its third entry is 0x004a.
         * This API sets rate_mode=1, so ProcessMng will not overwrite it
         * with the associated BSS's lowest rate (possibly 2.4-GHz CCK).
         * Remaining fields match the ordinary lowest-fixed-rate setup.
         */
        ((fixed_rate_fn)(base + direct_guards[8].offset))(msdu, 0x4a, 0, 0, 0);
    }
    pr_info("kodrop_tx_probe: direct MSDU bss=%u sta=%u no_ack=%u len=%u force_ofdm12=%u\n",
            bss, station, multicast || !wait_ack, len, force_ofdm12);
    /* Enqueue consumes/frees the MSDU on both success and error branches.
     * The completion stays entirely in driver-owned nicTxDummyTxDone code.
     */
    return (int)((enqueue_fn)(base + direct_guards[5].offset))(adapter, msdu);
}

/* First 16 bytes of mtk_cfg80211_mgmt_tx in TARGET_SHA256.
 * There are no relocations in these instructions. All are ARM, not Thumb.
 */
static const u8 expected_code[] = {
    0x00, 0x00, 0x52, 0xe3, 0x10, 0x00, 0x00, 0x0a,
    0x04, 0xe0, 0x2d, 0xe5, 0x1c, 0xd0, 0x4d, 0xe2,
};

static struct module *pin_vendor(struct net_device *netdev)
{
    struct device *dev;
    struct module *owner;

    /* The inspected Kindle exposes driver/module through wlan0/device. */
    for (dev = &netdev->dev; dev; dev = dev->parent) {
        if (!dev->driver)
            continue;
        owner = dev->driver->owner;
        if (owner && !strcmp(module_name(owner), TARGET_DRIVER) &&
            try_module_get(owner))
            return owner;
    }
    return NULL;
}

static bool read_dummy_counters(u32 *success, u32 *failure)
{
    struct net_device *dev;
    struct module *owner;
    u8 *adapter;
    bool valid = false;
    rtnl_lock();
    dev = dev_get_by_name(&init_net, ifname);
    if (!dev || !netif_running(dev) || !dev->ieee80211_ptr)
        goto put_dev;
    owner = pin_vendor(dev);
    if (!owner)
        goto put_dev;
    if (verify_direct_apis(owner)) {
        adapter = get_adapter(dev);
        if (adapter) {
            /* Exact nicTxDummyTxDone increments these two u32 counters. */
            *success = READ_ONCE(*(u32 *)(adapter + 0x49670));
            *failure = READ_ONCE(*(u32 *)(adapter + 0x49674));
            valid = true;
        }
    }
    module_put(owner);
put_dev:
    if (dev)
        dev_put(dev);
    rtnl_unlock();
    return valid;
}

/* Only local-source AWDL vendor actions or experimental non-QoS AWDL data.
 * QoS frames require 26-byte header handling, while the inspected AIS TX path
 * explicitly sets a 24-byte header. Do not silently pretend QoS is supported.
 */
static bool valid_frame(const u8 *frame, size_t len, struct net_device *dev)
{
    const struct ieee80211_hdr *hdr = (const void *)frame;
    static const u8 awdl_action[] = {0x7f, 0x00, 0x17, 0xf2, 0x08};
    static const u8 awdl_llc[] = {0xaa, 0xaa, 0x03, 0x00, 0x17, 0xf2, 0x08, 0x00};
    u16 fc;

    if (len < 32)
        return false;
    fc = le16_to_cpu(hdr->frame_control);
    if ((fc & (IEEE80211_FCTL_TODS | IEEE80211_FCTL_FROMDS |
               IEEE80211_FCTL_PROTECTED | IEEE80211_FCTL_ORDER)) ||
        !ether_addr_equal(hdr->addr2, dev->dev_addr))
        return false;
    if ((fc & (IEEE80211_FCTL_FTYPE | IEEE80211_FCTL_STYPE)) ==
        (IEEE80211_FTYPE_MGMT | IEEE80211_STYPE_ACTION))
        return !memcmp(frame + 24, awdl_action, sizeof(awdl_action));
    if ((fc & (IEEE80211_FCTL_FTYPE | IEEE80211_FCTL_STYPE)) ==
        (IEEE80211_FTYPE_DATA | IEEE80211_STYPE_DATA))
        return !memcmp(frame + 24, awdl_llc, sizeof(awdl_llc));
    return false;
}

static ssize_t probe_write(struct file *file, const char __user *input,
                           size_t count, loff_t *pos)
{
    struct net_device *dev;
    struct wireless_dev *wdev;
    struct module *owner = NULL;
    struct cfg80211_mgmt_tx_params params = {0};
    u8 *request;
    size_t len;
    int result;
    u64 cookie = 0;

    if (!capable(CAP_NET_ADMIN) || !capable(CAP_SYS_RAWIO))
        return -EPERM;
    if (!enable_tx || !tx_address)
        return -EACCES;
    if (count == LEASE_BYTES)
        return renew_lease(input);
    if (count < REQUEST_HEADER + 32 || count > REQUEST_HEADER + MAX_FRAME)
        return -EMSGSIZE;
    request = memdup_user(input, count);
    if (IS_ERR(request))
        return PTR_ERR(request);
    len = request[4] | ((size_t)request[5] << 8);
    if (memcmp(request, "KTX1", 4) || request[6] || request[7] ||
        len != count - REQUEST_HEADER) {
        result = -EINVAL;
        goto free_request;
    }

    mutex_lock(&probe_mutex);
    if (epoch_used() >= (allow_renew ? epoch_budget : tx_budget)) {
        result = -EDQUOT;
        goto unlock;
    }
    rtnl_lock();
    dev = dev_get_by_name(&init_net, ifname);
    if (!dev) {
        result = -ENODEV;
        goto unlock_rtnl;
    }
    if (!netif_running(dev) || !dev->ieee80211_ptr) {
        result = -ENODEV;
        goto put_netdev;
    }
    wdev = dev->ieee80211_ptr;
    owner = pin_vendor(dev);
    if (!owner) {
        result = -ENODEV;
        goto put_netdev;
    }
    if ((tx_address & 3) ||
        tx_address != (unsigned long)owner->core_layout.base + MGMT_TX_OFFSET ||
        !within_module_core(tx_address, owner) ||
        !within_module_core(tx_address + sizeof(expected_code) - 1, owner) ||
        memcmp((const void *)tx_address, expected_code, sizeof(expected_code))) {
        result = -ESTALE;
        goto put_vendor;
    }
    if (!valid_frame(request + REQUEST_HEADER, len, dev)) {
        result = -EINVAL;
        goto put_vendor;
    }
    result = admit_tx();
    if (result)
        goto put_vendor;

    /* The inspected wrapper copies the buffer before returning and queues
     * MID_MNY_AIS_MGMT_TX. It is normally invoked under RTNL by cfg80211.
     * No ADAPTER/MSDU layout is guessed here.
     */
    params.buf = request + REQUEST_HEADER;
    params.len = len;
    params.wait = 100;
    params.no_cck = true;
    params.dont_wait_for_ack = !wait_ack;
    attempted++;
    if (direct_msdu)
        result = send_direct(owner, dev, params.buf, params.len);
    else
        result = ((vendor_tx_fn)tx_address)(wdev->wiphy, wdev, &params, &cookie);
    last_result = result;
    last_cookie = cookie;
    pr_info("kodrop_tx_probe: attempt=%u vendor_result=%d cookie=%llu (queue result only)\n",
            attempted, result, cookie);
put_vendor:
    module_put(owner);
put_netdev:
    dev_put(dev);
unlock_rtnl:
    rtnl_unlock();
unlock:
    mutex_unlock(&probe_mutex);
free_request:
    kfree(request);
    /* Vendor WLAN_STATUS failures are not Linux errno values. Preserve them
     * in status/logging while returning a valid errno to the write syscall.
     */
    if (result)
        return result < 0 && result >= -4095 ? result : -EIO;
    return count;
}

static ssize_t probe_read(struct file *file, char __user *output,
                          size_t count, loff_t *pos)
{
    char status[1024];
    int len;
    u32 done_ok = 0, done_fail = 0;
    bool done_valid = false;
    unsigned int remaining_ms;
    unsigned long now;

    mutex_lock(&probe_mutex);
    now = jiffies;
    remaining_ms = !session_started ? tx_lifetime_ms :
        time_after_eq(now, session_deadline) ? 0 :
        jiffies_to_msecs(session_deadline - now);
    if (direct_msdu && enable_tx)
        done_valid = read_dummy_counters(&done_ok, &done_fail);
    len = scnprintf(status, sizeof(status),
                    "experimental=1 enabled=%u attempted=%u budget=%u vendor_result=%d cookie=%llu queued_only=1 direct_msdu=%u wait_ack=%u done_valid=%u done_ok=%u done_fail=%u session_started=%u lifetime_ms=%u remaining_ms=%u tx_rate=%u burst=%u rate_refused=%u force_ofdm12=%u allow_renew=%u lease_epoch=%u lease_remaining_ms=%u epoch_budget=%u epoch_used=%u\n",
                    enable_tx, attempted, tx_budget, last_result, last_cookie,
                    direct_msdu, wait_ack, done_valid, done_ok, done_fail,
                    session_started, tx_lifetime_ms, remaining_ms, tx_rate,
                    TOKEN_BURST, rate_refused, force_ofdm12, allow_renew, lease_epoch,
                    remaining_ms, allow_renew ? epoch_budget : tx_budget, epoch_used());
    mutex_unlock(&probe_mutex);
    return simple_read_from_buffer(output, count, pos, status, len);
}

static const struct file_operations probe_ops = {
    .owner = THIS_MODULE,
    .read = probe_read,
    .write = probe_write,
    .llseek = no_llseek,
};
static struct miscdevice probe_device = {
    .minor = MISC_DYNAMIC_MINOR,
    .name = "kodrop_tx_probe",
    .fops = &probe_ops,
    .mode = 0600,
};

static bool valid_limits(void)
{
    return tx_budget && tx_budget <= MAX_TX_BUDGET && tx_rate && tx_rate <= 200 &&
        tx_lifetime_ms >= 100 && tx_lifetime_ms <= MAX_TX_LIFETIME_MS &&
        (!force_ofdm12 || direct_msdu) && (!allow_renew || (enable_tx && direct_msdu));
}

static int __init probe_init(void)
{
    BUILD_BUG_ON(offsetof(struct cfg80211_mgmt_tx_params, wait) != 8);
    BUILD_BUG_ON(offsetof(struct cfg80211_mgmt_tx_params, buf) != 12);
    BUILD_BUG_ON(offsetof(struct cfg80211_mgmt_tx_params, len) != 16);
    BUILD_BUG_ON(offsetof(struct cfg80211_mgmt_tx_params, no_cck) != 20);
    BUILD_BUG_ON(offsetof(struct cfg80211_mgmt_tx_params, dont_wait_for_ack) != 21);
    if (sizeof(void *) != 4 || strcmp(utsname()->release, TARGET_KERNEL))
        return -ENODEV;
    if (!valid_limits())
        return -EINVAL;
    if (allow_renew) {
        session_started = true;
        session_deadline = jiffies + msecs_to_jiffies(tx_lifetime_ms);
        epoch_budget = tx_budget;
    }
    return misc_register(&probe_device);
}
static void __exit probe_exit(void)
{
    misc_deregister(&probe_device);
}
module_init(probe_init);
module_exit(probe_exit);
MODULE_LICENSE("GPL");
MODULE_INFO(kodrop_driver_sha256, TARGET_SHA256);
MODULE_DESCRIPTION("Experimental PW6 AWDL TX feasibility probe; no automatic transmission");
