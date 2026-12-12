#!/usr/bin/env python3
"""Exercise extracted native admission functions without loading any module."""
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def function(source, name):
    return re.search(r"static (?:bool|int) " + name + r"\(void\)\n\{.*?\n\}",
                     source, re.S).group()


def exercise(program, extra_flags=()):
    compiler = shutil.which("cc")
    if not compiler:
        raise unittest.SkipTest("A host C compiler is required")
    with tempfile.TemporaryDirectory(prefix="kodrop-native-limits-") as folder:
        source = Path(folder) / "limits.c"
        binary = Path(folder) / "limits"
        source.write_text("#include <stdbool.h>\n#include <stdint.h>\n"
                          "#include <assert.h>\n#include <errno.h>\n" + program)
        subprocess.run([compiler, "-std=c11", "-Wall", "-Wextra", "-Werror", *extra_flags,
                        str(source), "-o", str(binary)], check=True)
        subprocess.run([str(binary)], check=True)


class NativeLimits(unittest.TestCase):
    def test_tx_limits_remain_opt_in_and_finite(self):
        source = (ROOT / "tx-helper/kodrop_tx_probe.c").read_text()
        constants = "\n".join(re.findall(r"^#define MAX_TX_.*$", source, re.M))
        exercise(constants + "\n" + """
static unsigned tx_budget=1, tx_rate=100, tx_lifetime_ms=15000;
static bool force_ofdm12, direct_msdu, allow_renew, enable_tx;
""" + function(source, "valid_limits") + """
int main(void) {
    assert(valid_limits());
    tx_budget=65536; tx_lifetime_ms=315000; assert(valid_limits());
    tx_budget=65537; assert(!valid_limits());
    tx_budget=0; assert(!valid_limits()); tx_budget=1;
    tx_lifetime_ms=315001; assert(!valid_limits());
    tx_lifetime_ms=99; assert(!valid_limits()); tx_lifetime_ms=100;
    tx_rate=201; assert(!valid_limits()); tx_rate=0; assert(!valid_limits());
    tx_rate=200; assert(valid_limits());
    force_ofdm12=true; assert(!valid_limits());
    direct_msdu=true; assert(valid_limits());
    allow_renew=true; assert(!valid_limits());
    enable_tx=true; assert(valid_limits());
    return 0;
}
""")

    def test_rx_limits_preserve_small_defaults(self):
        source = (ROOT / "rx-helper/kodrop_rx_probe.c").read_text()
        constants = "\n".join(re.findall(r"^#define MAX_(?:CAPTURE_SECONDS|INSPECTIONS).*$", source, re.M))
        exercise(constants + "\nstatic unsigned capture_seconds=5, max_inspections=256;\nstatic bool allow_renew, enable_capture;\n"
                 + function(source, "valid_capture_limits") + """
int main(void) {
    assert(valid_capture_limits());
    capture_seconds=315; max_inspections=262144; assert(valid_capture_limits());
    capture_seconds=316; assert(!valid_capture_limits());
    capture_seconds=0; assert(!valid_capture_limits()); capture_seconds=1;
    max_inspections=262145; assert(!valid_capture_limits());
    max_inspections=0; assert(!valid_capture_limits());
    max_inspections=256;allow_renew=true;assert(!valid_capture_limits());
    enable_capture=true;assert(valid_capture_limits());
    return 0;
}
""")

    def test_long_tx_expiry_backpressure_and_arm_jiffies_wrap(self):
        source = (ROOT / "tx-helper/kodrop_tx_probe.c").read_text()
        # ARM unsigned long is32bits. Host storage/types explicitly reproduce
        # that width so this also exercises the wrap boundary on64-bit hosts.
        admission = function(source, "admit_tx").replace("unsigned long", "uint32_t")
        exercise("""
#define HZ 100
#define TOKEN_BURST 8
#define time_after_eq(a,b) ((int32_t)((uint32_t)(a)-(uint32_t)(b))>=0)
#define msecs_to_jiffies(ms) (((ms)+9U)/10U)
#define min_t(type,a,b) ((type)(a)<(type)(b)?(type)(a):(type)(b))
static uint32_t jiffies,session_deadline,refill_tick;
static unsigned tx_lifetime_ms=315000,tx_rate=100,tokens=8,token_remainder,rate_refused;
static bool session_started;
static void reset(uint32_t start) {
    jiffies=start;session_deadline=0;refill_tick=0;tokens=8;
    token_remainder=0;rate_refused=0;session_started=false;
}
""" + admission + """
int main(void) {
    unsigned i; uint32_t start,deadline;
    reset(0);
    for(i=0;i<31500;i++) { jiffies=i; assert(admit_tx()==0); }
    jiffies=31500; assert(admit_tx()==-ETIME);
    reset(4000); for(i=0;i<8;i++) assert(admit_tx()==0);
    deadline=session_deadline; assert(admit_tx()==-EAGAIN);
    assert(rate_refused==1 && session_deadline==deadline);
    jiffies=deadline; assert(admit_tx()==-ETIME);
    start=UINT32_MAX-1000U; reset(start); assert(admit_tx()==0);
    jiffies=start+31499U; assert(admit_tx()==0);
    jiffies=start+31500U; assert(admit_tx()==-ETIME);
    jiffies++; assert(admit_tx()==-ETIME);
    return 0;
}
""")


if __name__ == "__main__":
    unittest.main()
