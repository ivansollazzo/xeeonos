/*
 * XeeonOS pages of GNOME Settings (desktop/gnome-control-center/README.md).
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 *
 * The pages never change the system themselves: xctl does. They read its
 * state with `xctl status --json` (and `xctl extensions list --json`), as
 * the user; changes run `pkexec /usr/bin/xctl ...` (polkit asks for the
 * password of an administrator, io.github.xeeonos.xctl.policy), or start
 * the update services through systemd (50-xeeonos-update.rules), which
 * keep running when Settings is closed.
 */

#pragma once

#include <adwaita.h>
#include <json-glib/json-glib.h>

#include "cc-panel.h"

G_BEGIN_DECLS

/* Our own translation domain (desktop/gnome-control-center/po). */
#define XE_DOMAIN "xeeonos-settings"
#define XE_(s) g_dgettext (XE_DOMAIN, s)
#define XE_N_(s) (s)
/* A text that reads differently by what it is about: XE_C ("glass", "Off"). */
#define XE_C(ctx, s) g_dpgettext2 (XE_DOMAIN, ctx, s)

#define XE_XCTL "/usr/bin/xctl"

/* ---- xe-util.c ---- */

void          xe_init                (void);

/* Run a program; the callback gets whether it succeeded and its output. */
typedef void (*XeRunDone) (gboolean ok, const char *out, const char *err, gpointer data);
void          xe_run                 (const char *const *argv,
                                      const char        *input,
                                      XeRunDone          done,
                                      gpointer           data);
/* `pkexec /usr/bin/xctl <args>`: polkit asks for an administrator. */
void          xe_admin               (const char *const *args,
                                      const char        *input,
                                      XeRunDone          done,
                                      gpointer           data);
/* `xctl status --json` (NULL when it failed). */
typedef void (*XeStateDone) (JsonObject *state, gpointer data);
void          xe_state               (XeStateDone done, gpointer data);

/* The message of an xctl error, for people (without "xctl: "). */
char         *xe_error_text          (const char *err, const char *fallback);
/* Did the person close the password dialog (pkexec: 126/127)? */
gboolean      xe_cancelled           (const char *err);

/* Helpers of the JSON state. */
const char   *xe_str                 (JsonObject *o, const char *member);
gboolean      xe_bool                (JsonObject *o, const char *member, gboolean fallback);
gint64        xe_int                 (JsonObject *o, const char *member, gint64 fallback);
JsonObject   *xe_obj                 (JsonObject *o, const char *member);
JsonArray    *xe_arr                 (JsonObject *o, const char *member);

/* A page of ours: header bar, toasts, a preferences page. */
AdwNavigationPage    *xe_page_new    (const char *title, const char *tag, AdwPreferencesPage **prefs);
void                  xe_toast       (GtkWidget *any, const char *text);
void                  xe_alert       (GtkWidget *any, const char *heading, const char *body);
/* A row that opens a subpage (navigation.push <tag>). */
GtkWidget            *xe_link_row    (const char *title, const char *subtitle, const char *icon, const char *tag);
/* A row with an icon box in front, like GNOME's. */
GtkWidget            *xe_row         (const char *title, const char *subtitle, const char *icon);
AdwPreferencesPage   *xe_find_prefs  (GtkWidget *root);
/* A suffix in front of the others (before the arrow), as GNOME places
 * indicators. */
void                  xe_row_add_suffix_first (AdwActionRow *row, GtkWidget *widget);
void                  xe_clear_group (AdwPreferencesGroup *group);
/* Ask before something that cannot be undone; then calls `yes`. */
void                  xe_confirm     (GtkWidget *any, const char *heading, const char *body,
                                      const char *action, gboolean destructive,
                                      GCallback yes, gpointer data);
/* A date of a snapshot name or a file, for people ("Today, 10:12"). */
char                 *xe_when        (GDateTime *time);

/* systemd units (the update services). */
gboolean      xe_unit_running        (const char *unit);
gboolean      xe_unit_failed         (const char *unit);
typedef void (*XeUnitDone) (gboolean ok, const char *error, gpointer data);
void          xe_unit_start          (const char *unit, XeUnitDone done, gpointer data);
void          xe_unit_stop           (const char *unit, XeUnitDone done, gpointer data);
void          xe_reboot              (void);

/* ---- the update state (xe-updates.c) ---- */

/* Something waits for the person: a new version or new builds to install,
 * an update running or one waiting for a restart. */
gboolean      xe_update_wants_attention (void);
/* The dot next to System in the sidebar and next to Updates. */
GtkWidget    *xeeonos_update_dot_new    (void);
/* "XeeonOS is up to date" / "XeeonOS 27.1.1 is ready" for the row. */
char         *xe_update_summary         (void);
char         *xe_version_display        (const char *version);
char         *xe_version_labeled        (const char *version);
/* What the main button of the Updates page does now, for a new version of
 * XeeonOS: nothing, Install or Restart Now (the Overview shows it too). */
typedef enum { XE_UPDATE_NONE, XE_UPDATE_INSTALL, XE_UPDATE_RESTART } XeUpdateAction;
XeUpdateAction xe_update_action         (void);
/* Starts installing the new version, as Install on the Updates page. */
void          xe_update_install         (XeUnitDone done, gpointer data);

/* ---- pages ---- */

AdwNavigationPage *xe_updates_page_new    (void);
AdwNavigationPage *xe_extensions_page_new (void);
AdwNavigationPage *xe_encryption_page_new (void);
AdwNavigationPage *xe_firewall_page_new   (void);
AdwNavigationPage *xe_snapshots_page_new  (void);
AdwNavigationPage *xe_health_page_new     (void);
AdwNavigationPage *xe_recovery_page_new   (void);

/* ---- hooks into GNOME's panels (patches/) ---- */

void xeeonos_system_panel_extend  (CcPanel *panel, GtkWidget *about_row);
void xeeonos_privacy_panel_extend (CcPanel *panel);
void xeeonos_power_panel_extend   (CcPanel *panel);
/* Appearance: the Glass Effect row and page (xe-glass.c). */
void xeeonos_background_panel_extend (CcPanel *panel);
void xeeonos_multitasking_panel_extend (CcPanel *panel);
void xeeonos_sound_panel_extend (GtkWidget *alert);
void xeeonos_about_page_extend    (AdwNavigationPage *page);
/* Secure Shell: `xctl ssh-server on|off` (server and port 22 together). */
void xeeonos_secure_shell_set     (AdwSwitchRow *row);
void xeeonos_secure_shell_get     (AdwSwitchRow *row);
/* Apps > Default Apps: the Terminal row under Photos (xe-terminal.c). */
void xeeonos_default_terminal_add (GtkWidget *photos_row);

/* The Overview panel (cc-overview-panel.c), the first page. */
GType cc_overview_panel_get_type (void);

/* The Dock panel (cc-dock-panel.c). */
GType cc_dock_panel_get_type (void);
/* Shows the Dock row only while XeeonOS Dock is on. */
void  cc_dock_panel_static_init_func (void);

G_END_DECLS
