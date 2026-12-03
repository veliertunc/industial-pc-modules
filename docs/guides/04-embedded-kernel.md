# 4. Embedded kernel setup

The IPC units run a standard x86_64 Linux kernel. "Embedded" here means a **known, pinned
kernel** with the drivers the carrier needs built in, plus variant-specific command-line
options. You do not need a board support package: COM-HPC modules use UEFI and ACPI.

Files: `linux/kernel/ipc.config` (fragment), `linux/kernel/ipc-rt.config` (PREEMPT_RT
add-on), `linux/kernel/build-kernel.sh` (builds `.deb` packages).

## 4.1 Choose a kernel strategy

| Option | When | Effort |
|---|---|---|
| **A. Distro kernel** (Debian 12 backports / Ubuntu HWE) | IPC-7/11 with Intel modules, no hard real-time | none |
| **B. Pinned LTS kernel built from kernel.org with `ipc.config`** | IPC-13 AI (new AMD APU needs a recent amdgpu), fleet-wide reproducibility | medium |
| **C. B + `ipc-rt.config` (PREEMPT_RT)** | Units that close control loops over the plant network | medium + latency tuning |

Minimum versions:

* **≥ 6.12 LTS** for everything. PREEMPT_RT has been in mainline since 6.12.
* For the 128 GB AMD APU (IPC-13 AI), use the newest LTS your validation allows. amdgpu
  support for new APUs improves with every release, so check the module vendor's
  recommendation.
* `ipc.config` and `ipc-rt.config` were checked against **v6.12.120**: every line of
  `ipc.config` applies on top of `x86_64_defconfig`. With `ipc-rt.config`, the only line
  dropped is `CONFIG_DRM_I915` (see §4.5).

## 4.2 What the fragment enables (and why)

| Area | Options | Reason |
|---|---|---|
| Root disk | `BLK_DEV_NVME=y`, `EXT4_FS=y`, `VFAT_FS=y` | Boots without an initramfs dependency on modules |
| Management network | `IGC=y`, `PTP_1588_CLOCK=y` | 2× i226-IT; mgmt0 must come up even in a rescue boot |
| USB | `USB_XHCI_*=y`, `USB_ACM=m`, `HID_MULTITOUCH=m` | Front ports, supervisor CDC-ACM, PCAP touch |
| Graphics | `DRM_AMDGPU`, `HSA_AMD` (ROCm/KFD), `DRM_I915`, `DRM_XE`, `DRM_SIMPLEDRM` | APU inference; Intel panels; early console |
| Sensors / watchdog | `SENSORS_K10TEMP/CORETEMP`, `I2C_PIIX4/I801`, `EEPROM_AT24`, `ITCO_WDT`, `SP5100_TCO` | ipc-sysmond temperatures; systemd `RuntimeWatchdogSec` |
| Firewall | `NF_TABLES`, `NF_TABLES_INET`, `NFT_CT/LOG/LIMIT` | `linux/setup/nftables.conf` |
| Hardening | `MODULE_SIG`, `SECURITY_LOCKDOWN_LSM`, `RANDOMIZE_BASE`, `PANIC_TIMEOUT=10` | Unattended appliance: reboot on panic, signed modules |

## 4.3 Build (option B/C)

On a Debian or Ubuntu x86_64 build host (a container works too):

```bash
$ sudo apt install build-essential bc bison flex libssl-dev libelf-dev dwarves rsync cpio debhelper git
$ cd linux/kernel
$ ./build-kernel.sh 6.12.120                          # standard
$ ./build-kernel.sh 6.12.120 --rt                     # PREEMPT_RT
$ ./build-kernel.sh 6.12.120 --base /boot/config-$(uname -r)   # start from the distro config instead of defconfig
```

The script:

1. clones the stable tag;
2. starts from `x86_64_defconfig` (or `--base`);
3. merges the fragment(s) with `merge_config.sh`;
4. clears the distro signing-key references;
5. runs `olddefconfig`;
6. **prints every fragment line that did not survive**, because of a missing dependency or a
   renamed symbol;
7. builds `linux-image-*` and `linux-headers-*` `.deb`s into `linux/kernel/out/`.

Read the `fragment check:` line. Anything other than `0 line(s) not applied` (or the known
i915 line with `--rt`) means the kernel is missing something the carrier needs.

Starting from `--base` gives you a distro-like kernel with everything modular and is the
safer choice. Starting from defconfig gives you a lean kernel, but test all hardware
afterwards.

## 4.4 Install and pin

```bash
# apt install ./linux-image-6.12.120-ipc_6.12.120-1ipc_amd64.deb ./linux-headers-6.12.120-ipc_*.deb
# apt-mark hold linux-image-6.12.120-ipc
```

Remove or hold the distro meta-packages (`linux-image-amd64` on Debian or
`linux-generic-hwe-*` on Ubuntu), so that `apt-upgrade` jobs from the host app don't
install a second kernel behind your back. Make the IPC kernel the default:

```bash
# sed -i 's/^GRUB_DEFAULT=.*/GRUB_DEFAULT="Advanced options for Debian GNU\/Linux>Debian GNU\/Linux, with Linux 6.12.120-ipc"/' /etc/default/grub
# update-grub
```

Keep the previous kernel installed as the fallback entry. To roll out a kernel to the fleet,
ship the `.deb`s inside a signed update bundle ([guide 8](08-fleet-and-updates.md)) with
`--deb` and a post-install script that runs `update-grub`.

### Secure Boot

With Secure Boot on, the kernel image must be signed with a key the firmware trusts:

```bash
# apt install sbsigntool mokutil
$ openssl req -new -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=IPC kernel signing/" \
    -keyout MOK.key -out MOK.crt && openssl x509 -in MOK.crt -outform DER -out MOK.der
$ sbsign --key MOK.key --cert MOK.crt --output vmlinuz-signed /boot/vmlinuz-6.12.120-ipc
# mokutil --import MOK.der        # confirm in the MOK manager on the next boot (console required)
```

Modules are signed at build time by `MODULE_SIG` with an auto-generated key. Out-of-tree
modules must be signed with that key as well (it is in `certs/signing_key.pem` of the build
tree, so keep it with your release artifacts).

## 4.5 Kernel command line per variant

`provision.sh` appends `KERNEL_CMDLINE_EXTRA` from `linux/setup/variants/<variant>.env` to
`GRUB_CMDLINE_LINUX_DEFAULT`:

| Variant | Parameters | Why |
|---|---|---|
| IPC-7 / IPC-11 | none by default | |
| IPC-13 AI | `amd_iommu=off amdgpu.gttsize=112640 ttm.pages_limit=28835840 ttm.page_pool_size=28835840` | Lets the iGPU map ≈ 110 GiB of RAM as GTT so gpt-oss-120b fits on the GPU ([guide 7](07-local-llm.md)) |

Useful additions:

| Parameter | Use |
|---|---|
| `video=eDP-1:panel_orientation=left_side_up` | Panel mounted in portrait; fixes the console and Wayland rotation |
| `consoleblank=0` | Keep the panel console on (service terminals) |
| `isolcpus=nohz,domain,managed_irq,2-3 nohz_full=2-3 rcu_nocbs=2-3 irqaffinity=0-1` | RT kernel: reserve cores 2–3 for the control task |
| `igc.EEE=0` (or `ethtool --set-eee mgmt0 eee off`) | Deterministic latency on the plant port |

**i915 with PREEMPT_RT:** in 6.12, `DRM_I915` depends on `!PREEMPT_RT`. On an Intel module
with the RT kernel, either use the `xe` driver (newer Intel GPUs) or a newer LTS where the
restriction is lifted, or else run the panel from the EFI framebuffer (`simpledrm`, no
acceleration). Check with:

```bash
$ grep -E 'CONFIG_DRM_(I915|XE)=' /boot/config-$(uname -r)
```

## 4.6 Verify on the unit

```bash
$ uname -r                                     # 6.12.120-ipc
$ zcat /proc/config.gz | grep -E 'PREEMPT_RT|IGC=|BLK_DEV_NVME='
$ lsmod | grep -E 'amdgpu|i915|xe|igc|cdc_acm|at24|k10temp|coretemp'
$ cat /sys/class/watchdog/watchdog0/identity  # iTCO_wdt or SP5100 TCO
$ dmesg --level=err,warn | head -50
# RT only: worst-case latency under load (target < 100 µs on these modules)
# apt install rt-tests stress-ng
# stress-ng --cpu 0 --io 2 --vm 1 --timeout 10m &
# cyclictest --mlockall --smp --priority=80 --interval=200 --distance=0 --duration=10m -q
```

## 4.7 Image-based alternative (Yocto / mkosi)

For read-only, A/B-updated images instead of a mutable Debian install, the same fragment
works as a Yocto `linux-yocto` `.cfg` or with mkosi's `KernelCommandLine=`/`Packages=`. The
daemons are static Rust binaries and need only systemd, so they port unchanged. This repo
ships the Debian flow. An image-based flow is a reasonable next step for large fleets.

## Checklist

- [ ] Kernel strategy chosen and recorded per variant
- [ ] `fragment check: 0 line(s) not applied` (RT: only i915)
- [ ] Kernel `.deb`s installed, held, set as the GRUB default; fallback kept
- [ ] Secure Boot signing in place (if enabled)
- [ ] §4.6 verification passes; RT: cyclictest result recorded
