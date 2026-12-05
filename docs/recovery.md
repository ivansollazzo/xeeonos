# Recovery

Every version in the boot menu has a second entry, **Recovery**. It starts
the same version, but instead of the normal system it shows the Recovery
menu on the screen: the graphical **XeeonOS Assistant**
([assistant.md](assistant.md)) with a desktop module (GNOME), otherwise, or
without graphics, black and white dialog windows. Both offer the same:

1. **Reinstall XeeonOS**: downloads the newest version of your channel and
   installs it next to the running one. Users, files and settings stay.
   The system files of a version that starts are sealed and verified
   (dm-verity), so they cannot be damaged: reinstalling means moving to the
   newest version.
2. **Go back to the previous version**: the same as `xctl rollback`.
3. **Network settings**: the same window as in the first-boot setup
   (`xctl network`): choose a Wi-Fi network, or set a wired or Wi-Fi
   connection to automatic (DHCP) or to a manual address; "Advanced" opens
   `nmtui`. Saved networks already work in Recovery.
4. **Disk password**: turn the disk password on or off
   ([encryption.md](encryption.md)).
   With a TPM and Secure Boot on, also whether the security chip unlocks
   the disk by itself.
5. **Shell** (graphical: **Terminal**): asks for the name and password of an
   administrator (a user of the `wheel` group), then opens a shell as that
   user; `sudo -i` gives root rights. The graphical one opens Console
   with `su` for the administrator chosen; without an administrator it is
   not offered.
6. **Erase everything**: type `ERASE` to confirm. At the restart the data
   partition (users, settings, files: `/etc`, `/var`, `/home`) is erased and
   created again, empty and encrypted without a password; the computer starts as just after installation, with
   the first-boot setup ([setup.md](setup.md)). The system (`/usr`) is not
   touched.
7. **Install XeeonOS on another disk**: the installer, as from the
   installation medium ([install.md](install.md)); the system to install is
   downloaded from the channel.
8. **Restart**.

The graphical Recovery also restores a data snapshot (settings and files as
before an update; [snapshots.md](snapshots.md)) and shows the progress of
reinstalling. `xctl recovery --info` tells it what to offer (JSON).

## Starting Recovery

- From the running system: `sudo xctl recovery` asks whether to restart into
  Recovery. Only the next boot starts Recovery; the one after is normal again.
- From the Updates app: menu ☰ → **Restart into Recovery…**.
- From the boot menu: it is hidden; hold **Space** while the computer starts
  (or set a timeout with `sudo xctl boot-menu --set-timeout <seconds>`), then
  choose **Recovery** ([boot-menu.md](boot-menu.md)).

The menu never runs on the normal system: repairing a system while it runs is
not safe. If no version starts at all, use the installation medium
([install.md](install.md)).

## How it works

- The kernel image (UKI) of each version carries a second profile,
  `recovery` (`mkosi.conf.d/system/recovery.profile`), with the same kernel
  and `/usr` and two more kernel arguments: `xeeonos.recovery` (so that xctl
  knows) and `systemd.unit=xeeonos-recovery.target`.
- `xeeonos-recovery.target` starts the basic system, NetworkManager and
  `xeeonos-recovery.service`, which runs `/usr/lib/xeeonos/assistant
  recovery` on the first console (the graphical Recovery, or `xctl
  recovery`).
- `sudo xctl recovery` on the running system sets the Recovery entry of the
  running version as the boot menu's one-shot choice (`bootctl set-oneshot`)
  and restarts.
- "Erase everything" runs `systemd-factory-reset request`: an EFI variable
  that asks for a factory reset at the next boot. `systemd-repart` then erases
  the partitions marked `FactoryReset=yes` in `/usr/lib/repart.d`: only the
  data partition.
- Each action can also be run without the menu, in Recovery only:
  `xctl recovery <reinstall|rollback|network|encryption|shell|install|erase|reboot> [--yes]`.

## Tests

CI (`tools/ci/recovery.sh`) starts from a fresh disk and creates a user with
the first-boot setup; then `xctl recovery --yes` restarts into Recovery, `xctl recovery erase --yes` asks for the
reset, and after the next restart the user is gone and the system is still
sealed.
