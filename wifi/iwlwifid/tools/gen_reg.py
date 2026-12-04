#!/usr/bin/env python3
"""Writes src/reg.rs: the constants of OpenBSD's if_iwxreg.h and if_iwxvar.h that the driver uses.

The values are not copied by hand: a C compiler evaluates each macro and enumerator of the
reference headers, so that expressions such as (IWX_CSR_MSIX_BASE + 0x800) or sizeof(...) come out
as the reference means them. Only the families listed in FAMILIES are written; add a pattern
there when a later stage needs more, and run this again:

    tools/gen_reg.py /path/to/reference/openbsd > src/reg.rs
"""
import os
import re
import subprocess
import sys
import tempfile

FAMILIES = [
    r"IWX_CSR_", r"IWX_HBUS_", r"IWX_RFH_", r"IWX_RXF_DMA_IDLE", r"IWX_UREG_", r"IWX_HPM_",
    r"IWX_PERSISTENCE_BIT", r"IWX_PREG_", r"IWX_WFPM_", r"IWX_SD_REG_VER", r"IWX_CNVI_AUX_MISC_CHIP$",
    r"IWX_MSIX_", r"IWX_CTXT_INFO_", r"IWX_ICT_", r"IWX_HOST_INT_", r"IWX_FH_RSCSR_", r"IWX_DQA_",
    r"IWX_FIRST_TB_SIZE", r"IWX_TFH_NUM_TBS", r"IWX_[A-Z_]+_GROUP$", r"IWX_UCODE_", r"IWX_TLV_UCODE_MAGIC",
    r"IWX_FW_PHY_CFG_", r"IWX_ANT_", r"IWX_ALIVE", r"IWX_INIT_", r"IWX_PNVM_", r"IWX_RX_MPDU_",
    r"IWX_RX_DESC_SIZE_V1", r"IWX_NVM_", r"IWX_SCAN_", r"IWX_UMAC_SCAN_", r"IWX_PHY_BAND_", r"IWX_LTR_",
    r"IWX_SOC_", r"IWX_MCC_", r"IWX_BT_COEX_", r"IWX_BT_CONFIG", r"IWX_DEVICE_POWER_FLAGS_", r"IWX_NUM_",
    r"IWX_MAX_", r"IWX_TFD_QUEUE_", r"IWX_RX_MQ_RING_COUNT", r"IWX_TX_RING_COUNT", r"IWX_RBUF_SIZE",
    r"IWX_CMD_", r"IWX_FLAG_", r"IWX_DEVICE_FAMILY_", r"IWX_ERROR_EVENT_TABLE_", r"IWX_CPU1_CPU2_",
    r"IWX_PAGING_SEPARATOR", r"IWX_FW_CMD_VER_UNKNOWN", r"IWX_DEF_CMD_PAYLOAD_SIZE", r"IWX_MQ_RX_TABLE_SIZE",
    r"IWX_PROBE_OPTION_MAX", r"IWX_MIN_DBM", r"IWX_MAX_DBM", r"IWX_REPLY_", r"IWX_TX_ANT_CONFIGURATION_CMD",
    r"IWX_POWER_TABLE_CMD", r"IWX_PHY_CONFIGURATION_CMD", r"IWX_TEMP_REPORTING_THRESHOLDS_CMD",
    r"IWX_MFUART_LOAD_NOTIFICATION", r"IWX_DEBUG_LOG_MSG", r"IWX_TX_CMD$", r"IWX_STATISTICS_",
    r"IWX_DTS_MEASUREMENT_", r"IWX_CT_KILL_NOTIFICATION", r"IWX_FSEQ_VER_MISMATCH_NOTIFICATION",
    r"IWX_RX_NO_DATA_NOTIF", r"IWX_THERMAL_DUAL_CHAIN_REQUEST", r"IWX_PROFILE_NOTIF", r"IWX_BAR_FRAME_RELEASE$",
    r"IWX_BA_NOTIF", r"IWX_MISSED_BEACONS_", r"IWX_MAC_PM_POWER_TABLE", r"IWX_TIME_", r"IWX_CHAN_CFG_FLAGS_",
    r"IWX_ADD_STA", r"IWX_REMOVE_STA", r"IWX_MAC_CONTEXT_CMD", r"IWX_PHY_CONTEXT_CMD", r"IWX_BINDING_CONTEXT_CMD",
    r"IWX_TXPATH_FLUSH", r"IWX_MGMT_MCAST_KEY", r"IWX_SCD_QUEUE_", r"IWX_RX_BAID_ALLOCATION_CONFIG_CMD",
    r"IWX_SEC_KEY_CMD", r"IWX_SESSION_PROTECTION_", r"IWX_MAC_CONFIG_CMD", r"IWX_LINK_CONFIG_CMD",
    r"IWX_STA_CONFIG_CMD", r"IWX_STA_REMOVE_CMD", r"IWX_TLC_MNG_", r"IWX_RLC_CONFIG_CMD", r"IWX_MCAST_FILTER_CMD",
    r"IWX_PSM_UAPSD_AP_MISBEHAVING_NOTIFICATION", r"IWX_CHANNEL_SWITCH_START_NOTIF", r"IWX_SYSTEM_STATISTICS_",
    r"IWX_CFG_MAC_TYPE_", r"IWX_TXDATA_FLAG_", r"IWX_SILICON_", r"IWX_UMAG_", r"IWX_AC_", r"IWX_FW_CTXT_",
    r"IWX_TX_FLAGS_", r"IWX_TX_STATUS_", r"IWX_TX_CMD_OFFLD_", r"IWX_RATE_", r"IWX_STA_", r"IWX_SEC_KEY_FLAG_",
    r"IWX_TLC_", r"IWX_MAC_", r"IWX_FW_MAC_TYPE_", r"IWX_TSF_ID_", r"IWX_LMAC_", r"IWX_PHY_", r"IWX_SESSION_PROT",
    r"IWX_POWER_FLAGS_", r"IWX_GEN2_EDCA_TX_FIFO_", r"IWX_TX_RING_", r"IWX_STATION_ID", r"IWX_FIRST_", r"IWX_LAST_",
    r"IWX_SF_", r"IWX_MGMT_TID", r"IWX_TE_", r"IWX_NODE_FLAG_", r"IWX_RIDX_", r"IWX_TX_FLUSH_",
]

STUBS = r"""
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <endian.h>
#define __packed __attribute__((packed))
#define __aligned(x) __attribute__((aligned(x)))
#define IEEE80211_NWID_LEN 32
#define ETHER_ADDR_LEN 6
#define IEEE80211_ADDR_LEN 6
#define PAGE_SIZE 4096
#define nitems(a) (sizeof(a)/sizeof((a)[0]))
#define IEEE80211_CCMP_HDRLEN 8
#define IEEE80211_NUM_TID 16
struct iwx_softc;
struct ieee80211_frame { uint8_t i_fc[2]; uint8_t i_dur[2]; uint8_t i_addr1[6]; uint8_t i_addr2[6];
    uint8_t i_addr3[6]; uint8_t i_seq[2]; } __packed;
static inline uint32_t le32_to_cpup(const uint32_t *p) { return le32toh(*p); }
static inline uint16_t le16_to_cpup(const uint16_t *p) { return le16toh(*p); }
"""


def names_of(path):
    out = []
    text = open(path).read()
    # A macro with a body that goes on over several lines is one definition.
    text = text.replace("\\\n", " ")
    in_enum = False
    for line in text.split("\n"):
        m = re.match(r"#define\s+(IWX_[A-Za-z0-9_]+)\s+(\S.*)$", line)
        if m:
            body = re.sub(r"/\*.*?\*/", "", m.group(2))
            if '"' not in body and "sc->" not in body and "(sc)" not in body:
                out.append(m.group(1))
            continue
        if re.match(r"enum\b.*\{", line):
            in_enum = True
            continue
        if in_enum:
            if line.startswith("}"):
                in_enum = False
                continue
            m = re.match(r"\s*(IWX_[A-Za-z0-9_]+)\s*(=|,|$|/\*)", line)
            if m:
                out.append(m.group(1))
    return out


def main():
    ref = sys.argv[1]
    wanted = re.compile("|".join("(?:%s)" % f for f in FAMILIES))
    names = []
    for header in ("if_iwxreg.h", "if_iwxvar.h"):
        for name in names_of(os.path.join(ref, header)):
            if wanted.match(name) and name not in names:
                names.append(name)

    # A few macros of the header name things it never defines; the compiler says which, they are
    # left out, and the rest is compiled again.
    broken = set()
    with tempfile.TemporaryDirectory() as tmp:
        src = os.path.join(tmp, "v.c")
        exe = os.path.join(tmp, "v")
        while True:
            lines = [STUBS, '#include "%s"\n' % os.path.join(ref, "if_iwxreg.h")]
            # if_iwxvar.h needs the kernel; its plain macros and its enums are taken textually.
            var = open(os.path.join(ref, "if_iwxvar.h")).read().replace("\\\n", " ")
            for line in var.split("\n"):
                m = re.match(r"#define\s+(IWX_[A-Za-z0-9_]+)\s+(\S.*)$", line)
                if m and m.group(1) in names and '"' not in m.group(2):
                    lines.append("#ifndef %s\n%s\n#endif\n" % (m.group(1), line))
            for block in re.findall(r"^enum\s+\w+\s*\{.*?^\};", var, re.S | re.M):
                lines.append(block + "\n")
            lines.append("int main(void) {\n")
            for name in names:
                if name not in broken:
                    lines.append('\tprintf("%s %%lld\\n", (long long)(%s));\n' % (name, name))
            lines.append("\treturn 0;\n}\n")
            text = "".join(lines)
            with open(src, "w") as f:
                f.write(text)
            result = subprocess.run(["gcc", "-w", "-o", exe, src], capture_output=True, text=True)
            if result.returncode == 0:
                break
            numbered = text.split("\n")
            found = set()
            for m in re.finditer(r"v\.c:(\d+):\d+: (?:error|note)", result.stderr):
                m2 = re.match(r'\tprintf\("(IWX_\w+) ', numbered[int(m.group(1)) - 1])
                if m2:
                    found.add(m2.group(1))
            if not found:
                sys.stderr.write(result.stderr)
                sys.exit(1)
            broken |= found
        values = subprocess.run([exe], check=True, capture_output=True, text=True).stdout
    for name in sorted(broken):
        sys.stderr.write("left out (does not compile in the reference header): %s\n" % name)

    print("//! Constants of the Intel firmware interface and of the card's registers.")
    print("//!")
    print("//! Generated by tools/gen_reg.py from OpenBSD's if_iwxreg.h and if_iwxvar.h: each value is what a C")
    print("//! compiler makes of the macro or enumerator of the same name. Do not edit by hand; add the family")
    print("//! to the tool and run it again.")
    print("#![allow(dead_code)]")
    print()
    for line in values.strip().split("\n"):
        name, value = line.split()
        value = int(value)
        if value < 0:
            print("pub const %s: i32 = %d;" % (name, value))
        elif value > 0xFFFF_FFFF:
            print("pub const %s: u64 = 0x%x;" % (name, value))
        else:
            print("pub const %s: u32 = 0x%x;" % (name, value))


main()
