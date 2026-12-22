#!/usr/bin/env bash
# Boot a XeeonOS image in QEMU (UEFI) and check that it works.
#
#   *.iso  live ISO: pass when systemd reaches multi-user.target, or, with
#          --run, run a command after boot and power off.
#   *.raw  installed-system disk: the disk is grown to DISK_SIZE (the first
#          boot then creates slot B and the data partition), a command runs
#          after boot (default: `xctl status --check`) and the VM powers off.
#          The image file is modified, so it can be booted again to test the
#          next step (e.g. after an update).
#
# Usage: tools/boot-test.sh [options] <image.iso|image.raw> [serial.log]
# Options:
#   --run <command>         command to run once booted (via systemd.run=);
#                           disk images default to `xctl status --check`
#   --expect <regex>        pattern that must appear on the console; may be
#                           given several times (all must appear)
#   --credential <name>=<file>
#                           pass <file> to the VM as system credential <name>
#                           (/run/credentials/@system/<name>)
#   --http <dir>            serve <dir> at http://10.0.2.2:8080/ in the VM
#   --disk <file>           attach <file> as an extra, blank virtio disk
#                           (/dev/vda in the live system), created with
#                           DISK_SIZE if missing: the target of an install
#   --usb-keyboard          the keyboard is a USB one (on its own xHCI
#                           controller) and there is no PS/2 keyboard
#                           (i8042=off): keys typed with --keys must go
#                           through the USB drivers, as on most computers
#   --usb-disk <file>       attach <file> as a USB stick (removable mass
#                           storage on an xHCI controller), created with
#                           1 GiB if missing
#   --setup <file>          run the first-boot setup unattended, with the
#                           answers in <file> (credential xeeonos.setup);
#                           by default the setup is skipped
#   --first-boot            do not skip the interactive first-boot setup
#                           (the graphical setup's pages in CI)
#   --cmdline <args>        extra kernel command line arguments
#   --efivars <file>        keep the UEFI variables in <file> (created if
#                           missing), so that the next test boot sees them
#                           (one-shot boot menu choice, factory reset request)
#   --allow-reboot          let the VM restart (to test the fallback after
#                           failed boots); by default a restart ends the test
#   --secure-boot           firmware with Secure Boot (OVMF_CODE_4M.secboot);
#                           new UEFI variables start in Setup Mode, without
#                           keys, so systemd-boot enrolls the XeeonOS keys
#                           (and restarts: use --allow-reboot)
#   --tpm <dir>             a TPM 2.0 chip (swtpm), whose state is kept in
#                           <dir> (created if missing) for the next boots
#   --plymouth              keep the boot screen (Plymouth); by default it is
#                           off (plymouth.enable=0), because it takes over the
#                           console that the tests read
#   --screenshot <regex> <file>
#                           when <regex> appears on the console, save what the
#                           screen shows into <file> (PPM), e.g. the boot
#                           screen; may be given several times
#   --keys <regex> <keys>   a step: when <regex> appears, press <keys> on the
#                           keyboard: QEMU key names separated by spaces
#                           ("t e s t ret", "shift-a", "caps_lock")
#   --wait <regex> <seconds>
#                           a step: when <regex> appears, wait <seconds>
#   --shot <regex> <file>   a step: like --screenshot
#                           (the steps, each given as many times as needed,
#                           are done one after the other in the order given)
# Env: TIMEOUT (seconds, default 300), MEMORY (MiB, default 6144),
#      DISK_SIZE (default 24G), OVMF_CODE / OVMF_VARS (Ubuntu defaults).
set -euo pipefail

run=""
disk=""
usb_disk=""
usb_keyboard=no
setup=""
first_boot=no
extra_cmdline=""
expect=()
credentials=()
http_dir=""
efivars=""
secure_boot=no
tpm_dir=""
plymouth=no
shots=()
steps=()
no_reboot=(-no-reboot)
while (( $# )); do
    case $1 in
        --run) run=$2; shift 2 ;;
        --expect) expect+=("$2"); shift 2 ;;
        --credential) credentials+=("$2"); shift 2 ;;
        --http) http_dir=$2; shift 2 ;;
        --disk) disk=$2; shift 2 ;;
        --usb-disk) usb_disk=$2; shift 2 ;;
        --usb-keyboard) usb_keyboard=yes; shift ;;
        --setup) setup=$2; shift 2 ;;
        --first-boot) first_boot=yes; shift ;;
        --cmdline) extra_cmdline=$2; shift 2 ;;
        --efivars) efivars=$2; shift 2 ;;
        --allow-reboot) no_reboot=(); shift ;;
        --secure-boot) secure_boot=yes; shift ;;
        --tpm) tpm_dir=$2; shift 2 ;;
        --plymouth) plymouth=yes; shift ;;
        --screenshot) shots+=("$2" "$3"); shift 3 ;;
        --shot) steps+=(shot "$2" "$3"); shift 3 ;;
        --keys) steps+=(keys "$2" "$3"); shift 3 ;;
        --wait) steps+=(wait "$2" "$3"); shift 3 ;;
        -*) echo "unknown option: $1" >&2; exit 2 ;;
        *) break ;;
    esac
done

image=${1:?usage: boot-test.sh [options] <image.iso|image.raw> [serial.log]}
log=${2:-serial.log}
timeout=${TIMEOUT:-300}
memory=${MEMORY:-6144}
ovmf_code=${OVMF_CODE:-/usr/share/OVMF/OVMF_CODE_4M.fd}
ovmf_vars=${OVMF_VARS:-/usr/share/OVMF/OVMF_VARS_4M.fd}
machine=()
if [[ $secure_boot == yes ]]; then
    # The Secure Boot firmware needs SMM and protected variable storage.
    ovmf_code=${OVMF_CODE:-/usr/share/OVMF/OVMF_CODE_4M.secboot.fd}
    machine=(-global driver=cfi.pflash01,property=secure,value=on)
fi

work=$(mktemp -d)
if [[ -n $efivars ]]; then
    [[ -e $efivars ]] || cp "$ovmf_vars" "$efivars"
    vars=$efivars
else
    vars=$work/vars.fd
    cp "$ovmf_vars" "$vars"
fi
: > "$log"

accel=tcg
[[ -w /dev/kvm ]] && accel=kvm

# Extra kernel command line for this test only, passed to systemd-stub
# through SMBIOS (the UKI itself stays untouched): serial console, no
# interactive first boot, run the command and power off.
# systemd.run= replaces the normal boot target, so the step that marks a new
# version as good (systemd-bless-boot, normally pulled in by basic.target) is
# run explicitly first, when boot counting is active.
run_media() {
    local bless cmdline c name file
    bless="test -e /sys/firmware/efi/efivars/LoaderBootCountPath-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f"
    bless+=" || exit 0; systemctl start systemd-bless-boot.service"
    cmdline="console=ttyS0,115200"
    [[ $plymouth == yes ]] || cmdline+=" plymouth.enable=0"
    if [[ -n $setup ]]; then
        # The CI never downloads the default applications from Flathub
        # (several GB): "no" unless the test answers itself.
        grep -q '^apps=' "$setup" || echo apps=no >> "$setup"
        credentials+=("xeeonos.setup=$setup")
    elif [[ $first_boot != yes ]]; then
        cmdline+=" systemd.firstboot=no"
    fi
    [[ -z $extra_cmdline ]] || cmdline+=" $extra_cmdline"
    cmdline+=" systemd.run=\"/bin/sh -c '$bless'\""
    cmdline+=" systemd.run=\"$run\""
    cmdline+=" systemd.run_success_action=poweroff systemd.run_failure_action=poweroff"
    # (QEMU option values escape "," as ",,".)
    media+=(-smbios "type=11,value=io.systemd.stub.kernel-cmdline-extra=${cmdline//,/,,}")
    for c in "${credentials[@]}"; do
        name=${c%%=*} file=${c#*=}
        media+=(-smbios "type=11,value=io.systemd.credential.binary:$name=$(base64 -w0 "$file")")
    done
}

case $image in
    *.iso)
        media=(-cdrom "$image")
        if [[ -n $run ]]; then
            run_media
        else
            (( ${#expect[@]} )) || expect=("Reached target.*Multi-User System")
            # A normal boot, with the extra kernel command line only; without
            # the boot screen (unless --plymouth), and with systemd's messages
            # on the serial console (the ISO starts quietly).
            live_cmdline="systemd.show_status=yes"
            [[ $plymouth == yes ]] || live_cmdline+=" plymouth.enable=0"
            [[ -z $extra_cmdline ]] || live_cmdline+=" $extra_cmdline"
            media+=(-smbios "type=11,value=io.systemd.stub.kernel-cmdline-extra=${live_cmdline//,/,,}")
        fi
        ;;
    *.raw)
        # Growing to the same size again is a no-op, so repeated boots are fine.
        truncate --size="${DISK_SIZE:-24G}" "$image"
        media=(-drive "if=virtio,format=raw,file=$image")
        [[ -n $run ]] || run="/usr/bin/xctl status --check"
        (( ${#expect[@]} )) || expect=("check: sealed system OK")
        run_media
        ;;
    *)
        echo "Unknown image type: $image" >&2
        exit 2
        ;;
esac

(( ${#expect[@]} )) || { echo "--run on a live ISO needs --expect" >&2; exit 2; }

if [[ -n $disk ]]; then
    [[ -e $disk ]] || truncate --size="${DISK_SIZE:-24G}" "$disk"
    # detect-zeroes: blocks of zeros written by the installer stay sparse.
    media+=(-drive "if=virtio,format=raw,discard=unmap,detect-zeroes=unmap,file=$disk")
fi

if [[ -n $usb_disk ]]; then
    [[ -e $usb_disk ]] || truncate --size=1G "$usb_disk"
    media+=(-device qemu-xhci,id=xhci
            -drive "if=none,id=usbstick,format=raw,file=$usb_disk"
            -device usb-storage,bus=xhci.0,drive=usbstick,removable=on)
fi

i8042=""
if [[ $usb_keyboard == yes ]]; then
    i8042=",i8042=off"
    # A fixed PCI slot: in the next free one, it would move the disk
    # (if=virtio drives are placed after the -device ones), and the boot
    # entries saved in the UEFI variables would not find it any more.
    media+=(-device qemu-xhci,id=kbdxhci,addr=0x10 -device usb-kbd,bus=kbdxhci.0)
fi

pids=()
# Whatever stops the test, the helpers stop and the work folder goes.
trap 'kill "${pids[@]}" 2>/dev/null || true; rm -rf "$work"' EXIT
if [[ -n $tpm_dir ]]; then
    mkdir -p "$tpm_dir"
    swtpm socket --tpm2 --tpmstate dir="$tpm_dir" \
        --ctrl type=unixio,path="$work/swtpm.sock" --terminate &
    pids+=($!)
    for (( i = 0; i < 50; i++ )); do
        [[ -S $work/swtpm.sock ]] && break
        sleep 0.1
    done
    media+=(-chardev "socket,id=chrtpm,path=$work/swtpm.sock"
            -tpmdev emulator,id=tpm0,chardev=chrtpm -device tpm-tis,tpmdev=tpm0)
fi
# After a failure: what the web server of --http saw, and whether it still
# runs (in a 26.12 testing build the machine found nobody answering).
http_log() {
    [[ -n $http_dir ]] || return 0
    if curl -s -o /dev/null http://127.0.0.1:8080/; then
        echo "The web server for --http still answers. Its log:"
    else
        echo "The web server for --http does NOT answer any more. Its log:"
    fi
    tail -n 40 "$work/http.log"
}
if [[ -n $http_dir ]]; then
    # (With parts of files, for delta updates.)
    # The server comes with this script (tools/ci/http-server.py).
    server="$(dirname "$0")/ci/http-server.py"
    if [[ ! -f $server ]]; then
        echo "FAIL: --http needs $server next to boot-test.sh" >&2
        exit 1
    fi
    python3 "$server" "$http_dir" 8080 >"$work/http.log" 2>&1 &
    pids+=($!)
    # It answers before the machine starts, or the test stops here with its
    # own error instead of a "could not connect" inside the machine.
    for (( i = 0; i < 50; i++ )); do
        curl -s -o /dev/null http://127.0.0.1:8080/ && break
        sleep 0.1
    done
    if ! curl -s -o /dev/null http://127.0.0.1:8080/; then
        echo "FAIL: the web server for --http did not start:" >&2
        cat "$work/http.log" >&2
        exit 1
    fi
fi

echo "Booting $image (accel=$accel, ${memory} MiB, timeout ${timeout}s)"
# QEMU's user-mode network makes the host reachable as 10.0.2.2.
smm=""
[[ $secure_boot == no ]] || smm=",smm=on"
qemu-system-x86_64 \
    -machine q35,accel="$accel$smm$i8042" "${machine[@]}" -cpu max -smp 2 -m "$memory" \
    -drive if=pflash,format=raw,readonly=on,file="$ovmf_code" \
    -drive if=pflash,format=raw,file="$vars" \
    -nic user,model=virtio-net-pci \
    "${media[@]}" \
    -display none -serial file:"$log" "${no_reboot[@]}" \
    -monitor unix:"$work/monitor.sock",server,nowait &
qemu=$!
pids+=("$qemu")

# Mirror the serial console into this script's output as it arrives, so a
# stuck boot can be diagnosed from the CI log alone.
tail -n +1 -f "$log" &
pids+=($!)

all_found() {
    local p
    for p in "${expect[@]}"; do
        grep -qE -- "$p" "$log" || return 1
    done
}

# Commands to QEMU's monitor (one per argument): the screen, the keyboard.
monitor() {
    python3 - "$work/monitor.sock" "$@" <<'PY'
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
for command in sys.argv[2:]:
    s.sendall(f"{command}\n".encode())
    time.sleep(0.2)
time.sleep(2)
s.close()
PY
}

# The steps (--shot, --keys, --wait) whose turn it is and whose pattern has
# appeared, in order.
step=0
do_steps() {
    local kind pattern arg k keys
    while (( step < ${#steps[@]} )); do
        kind=${steps[step]} pattern=${steps[step+1]} arg=${steps[step+2]} keys=()
        grep -qE -- "$pattern" "$log" || return 0
        case $kind in
            shot) monitor "screendump $arg" && echo "Screenshot saved: $arg" ;;
            keys)
                for k in $arg; do keys+=("sendkey $k"); done
                monitor "${keys[@]}" && echo "Keys pressed: $arg" ;;
            wait) echo "Waiting ${arg}s"; sleep "$arg" ;;
        esac
        step=$((step + 3))
    done
}

for (( waited = 0; waited < timeout; waited += 5 )); do
    for (( i = 0; i < ${#shots[@]}; i += 2 )); do
        if [[ ! -e ${shots[i+1]} ]] && grep -qE -- "${shots[i]}" "$log"; then
            monitor "screendump ${shots[i+1]}" && echo "Screenshot saved: ${shots[i+1]}"
        fi
    done
    do_steps
    if all_found; then
        echo "PASS: all expected output seen after ~${waited}s"
        # Let the VM finish powering off (or hibernating), so the disk is
        # consistent for the next boot.
        for (( i = 0; i < 180; i++ )); do
            kill -0 "$qemu" 2>/dev/null || break
            sleep 1
        done
        exit 0
    fi
    if ! kill -0 "$qemu" 2>/dev/null; then
        all_found && { echo "PASS: all expected output seen"; exit 0; }
        echo "FAIL: QEMU exited before the expected output appeared:"
        for p in "${expect[@]}"; do
            grep -qE -- "$p" "$log" || echo "  missing: $p"
        done
        http_log
        exit 1
    fi
    sleep 5
done

echo "FAIL: timed out after ${timeout}s"
http_log
exit 1
