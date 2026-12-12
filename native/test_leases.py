#!/usr/bin/env python3
"""Run extracted lease code with fake locking/workqueue primitives, no device I/O."""
import re
import unittest
from pathlib import Path
from test_limits import exercise

ROOT = Path(__file__).resolve().parent


def function(source, name):
    body = re.search(r"static [^\n]*\b" + name + r"\([^)]*\)\n\{.*?^\}",
                     source, re.S | re.M).group()
    return body.replace("unsigned long", "uint32_t")


COMMON = r'''
#include <string.h>
#include <stddef.h>
#include <sys/types.h>
typedef uint8_t u8;
typedef uint32_t u32;
typedef long long loff_t;
#define __user
#define U32_MAX UINT32_MAX
#define HZ 100
#define READ_ONCE(x) (x)
#define time_before(a,b) ((int32_t)((uint32_t)(a)-(uint32_t)(b))<0)
#define time_after_eq(a,b) (!time_before(a,b))
#define msecs_to_jiffies(ms) (((ms)+9U)/10U)
static uint32_t jiffies;
static bool copy_failed;
static int copy_from_user(void *to,const void *from,size_t count) {
    if(copy_failed)return 1; memcpy(to,from,count);return 0;
}
static void put32(u8 *p,u32 n) {p[0]=n;p[1]=n>>8;p[2]=n>>16;p[3]=n>>24;}
static void request(u8 *p,u32 ms,u32 budget,u32 epoch) {
    memcpy(p,"KRL1",4);put32(p+4,ms);put32(p+8,budget);put32(p+12,epoch);
}
'''


class RenewableLeases(unittest.TestCase):
    def test_tx_cas_expiry_and_budget_without_transmit_or_token_reset(self):
        source = (ROOT / "tx-helper/kodrop_tx_probe.c").read_text()
        constants = "\n".join(re.findall(r"^#define (?:MAX_TX_\w+|LEASE_BYTES).*$", source, re.M))
        program = COMMON + constants + r'''
static int probe_mutex;
static void mutex_lock(int *p) {(void)p;}
static void mutex_unlock(int *p) {(void)p;}
static bool allow_renew=true,enable_tx=true,direct_msdu=true,session_started=true;
static uint32_t session_deadline=2000;
static u32 lease_epoch,epoch_baseline=100,epoch_budget=100,attempted=123;
static unsigned tokens=1,rate_refused=13,refill_tick=44;
'''
        program += "\n".join(function(source,n) for n in ["epoch_used","parse_renewal","renew_lease"])
        program += r'''
int main(void) {
    u8 record[16];u32 ms,budget,expected;
    jiffies=1000;request(record,30000,8192,0);
    assert(renew_lease((char*)record)==16);
    assert(lease_epoch==1 && session_deadline==4000 && epoch_used()==0);
    assert(attempted==123 && tokens==1 && rate_refused==13 && refill_tick==44);
    assert(renew_lease((char*)record)==-ESTALE);
    request(record,30000,8192,1);attempted+=8192;
    assert(renew_lease((char*)record)==-EDQUOT);
    attempted=epoch_baseline;jiffies=session_deadline;
    assert(renew_lease((char*)record)==-ETIME && lease_epoch==1);
    jiffies=1000;lease_epoch=U32_MAX;request(record,30000,8192,U32_MAX);
    assert(renew_lease((char*)record)==-EOVERFLOW && lease_epoch==U32_MAX);
    allow_renew=false;assert(renew_lease((char*)record)==-EACCES);allow_renew=true;
    request(record,315001,8192,0);assert(parse_renewal(record,65536,&ms,&budget,&expected)==-EINVAL);
    request(record,30000,65537,0);assert(parse_renewal(record,65536,&ms,&budget,&expected)==-EINVAL);
    request(record,99,1,0);assert(parse_renewal(record,65536,&ms,&budget,&expected)==-EINVAL);
    lease_epoch=7;epoch_baseline=U32_MAX-10U;epoch_budget=100;attempted=5;
    session_deadline=2000;jiffies=1000;assert(epoch_used()==16);
    request(record,30000,8192,7);assert(renew_lease((char*)record)==16);
    assert(attempted==5 && epoch_baseline==5 && epoch_used()==0);
    return 0;
}
'''
        exercise(program, ("-Wno-misleading-indentation",))

    def test_rx_renewal_serializes_old_expiry_and_never_reattaches(self):
        source = (ROOT / "rx-helper/kodrop_rx_probe.c").read_text()
        constants = "\n".join(re.findall(r"^#define (?:MAX_LEASE_MS|MAX_INSPECTIONS|LEASE_BYTES).*$",source,re.M))
        program = COMMON + constants + r'''
struct file {int unused;};struct work_struct {int unused;};
struct fake_wait {int lock;};static struct fake_wait wait;
static struct fake_wait *driver_wait=&wait;
static bool allow_renew=true,enable_capture=true,attached=true,active=true,privileged=true;
static int lease_sequence,inspections=123;
static u32 lease_epoch,epoch_baseline=100,epoch_budget=100,max_inspections=100;
static uint32_t observation_deadline=2000;
struct capture_lease {uint32_t deadline;u32 epoch,budget,used;};
static int atomic_read(int *p) {return *p;}
static unsigned read_seqcount_begin(int *p) {(void)p;return 0;}
static bool read_seqcount_retry(int*p,unsigned n) {(void)p;(void)n;return false;}
static void write_seqcount_begin(int*p) {(void)p;}
static void write_seqcount_end(int*p) {(void)p;}
#define CAP_NET_ADMIN 1
#define CAP_SYS_RAWIO 2
static bool capable(int cap) {(void)cap;return privileged;}
static int rt,expiry_work,system_wq,schedules,releases;static uint32_t scheduled;
static void rtnl_lock(void) {assert(!rt);rt=1;}
static void rtnl_unlock(void) {assert(rt);rt=0;}
#define spin_lock_irqsave(lock,flags) do{assert(rt);(void)(lock);flags=0;}while(0)
#define spin_unlock_irqrestore(lock,flags) do{(void)(lock);(void)(flags);}while(0)
static int mod_delayed_work(int queue, int *work,uint32_t delay) {
    (void)queue;(void)work;assert(rt);schedules++;scheduled=delay;return 0;
}
static void release_device(void) {assert(rt);releases++;active=false;attached=false;driver_wait=NULL;}
'''
        program += "\n".join(function(source,n) for n in ["snapshot_lease","parse_renewal","probe_write","expire_observer"])
        program += r'''
int main(void) {
    u8 record[16];request(record,30000,262144,0);jiffies=1000;
    assert(probe_write(NULL,(char*)record,16,NULL)==16);
    assert(lease_epoch==1 && observation_deadline==4000 && epoch_baseline==123);
    assert(inspections==123 && snapshot_lease().used==0 && schedules==1 && scheduled==3000);
    assert(probe_write(NULL,(char*)record,16,NULL)==-ESTALE);
    jiffies=2000;expire_observer(NULL); /* Old timer already waiting when renewed. */
    assert(attached && active && releases==0 && schedules==2 && scheduled==2000);
    request(record,30000,262144,1);inspections=epoch_baseline+epoch_budget;
    assert(probe_write(NULL,(char*)record,16,NULL)==-EDQUOT);
    inspections=epoch_baseline;jiffies=4000;
    assert(probe_write(NULL,(char*)record,16,NULL)==-ETIME && lease_epoch==1);
    expire_observer(NULL);assert(!attached && !active && releases==1);
    assert(probe_write(NULL,(char*)record,16,NULL)==-ENODEV);
    privileged=false;assert(probe_write(NULL,(char*)record,16,NULL)==-EPERM);
    privileged=true;allow_renew=false;assert(probe_write(NULL,(char*)record,16,NULL)==-EACCES);
    allow_renew=true;attached=true;active=true;driver_wait=&wait;jiffies=1000;
    observation_deadline=2000;lease_epoch=7;epoch_baseline=U32_MAX-10U;epoch_budget=100;inspections=5;
    assert(snapshot_lease().used==16);request(record,30000,262144,7);
    assert(probe_write(NULL,(char*)record,16,NULL)==16);
    assert(inspections==5 && epoch_baseline==5 && snapshot_lease().used==0);
    lease_epoch=U32_MAX;request(record,30000,262144,U32_MAX);
    assert(probe_write(NULL,(char*)record,16,NULL)==-EOVERFLOW);
    return 0;
}
'''
        # Keep the extracted kernel code unchanged: GCC's host -Wextra flags
        # the int/sizeof conditional in its ssize_t return, unlike Clang.
        # Negative errno return values are still checked by the assertions.
        exercise(program, ("-Wno-unused-parameter", "-Wno-misleading-indentation",
                           "-Wno-sign-compare"))


if __name__ == "__main__":
    unittest.main()
