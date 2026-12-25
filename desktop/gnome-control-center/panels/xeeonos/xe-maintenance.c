/*
 * System > Snapshots, > Disk Health and > Startup & Recovery.
 *
 * Snapshots (docs/snapshots.md): copies of the data partition taken before
 * every update (`xctl snapshots create` takes one now); bringing one back
 * happens in Recovery.
 * Disk Health (docs/maintenance.md): what the daily check found (`xctl
 * health`).
 * Startup & Recovery: the boot menu (`xctl boot-menu --set-timeout`), the
 * previous version (`xctl rollback --yes`), Recovery
 * (xeeonos-restart-recovery.service), a report for a bug (`xctl report`).
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "xeeonos.h"

#define RECOVERY_SERVICE "xeeonos-restart-recovery.service"

/* ---- shared ---- */

static void
recovery_started (gboolean ok, const char *error, gpointer data)
{
    GtkWidget *any = data;

    if (!ok)
        xe_alert (any, XE_("Could not restart into Recovery"), error);
    g_object_unref (any);
}

static void
recovery_confirmed (GtkWidget *any)
{
    xe_unit_start (RECOVERY_SERVICE, recovery_started, g_object_ref (any));
}

static void
recovery_clicked (GtkWidget *any)
{
    xe_confirm (any, XE_("Restart into Recovery?"),
                XE_("Recovery can reinstall XeeonOS, go back to the previous version, bring back a snapshot or erase everything. The computer restarts now: save your work first."),
                XE_("_Restart"), TRUE, G_CALLBACK (recovery_confirmed), any);
}

static GtkWidget *
row_button (GtkWidget *row, const char *label)
{
    GtkWidget *button = gtk_button_new_with_mnemonic (label);

    gtk_widget_set_valign (button, GTK_ALIGN_CENTER);
    adw_action_row_add_suffix (ADW_ACTION_ROW (row), button);
    return button;
}

/* ---- Snapshots ---- */

typedef struct {
    AdwNavigationPage *page;
    AdwPreferencesGroup *list;
    GtkWidget *take;
} Snapshots;

static void snapshots_refresh (Snapshots *s);

/* "2026-12-21_101200-before-26.12.5" -> its time and reason. */
static GDateTime *
snapshot_time (const char *name, const char **reason)
{
    int y, mo, d, h, mi, se;

    *reason = "";
    if (sscanf (name, "%4d-%2d-%2d_%2d%2d%2d", &y, &mo, &d, &h, &mi, &se) != 6)
        return NULL;
    if (strlen (name) > 18 && name[17] == '-')
        *reason = name + 18;
    return g_date_time_new_local (y, mo, d, h, mi, se);
}

static void
snapshots_state (JsonObject *state, gpointer data)
{
    Snapshots *s = g_object_get_data (G_OBJECT (data), "xe-snapshots");
    JsonArray *list = xe_arr (state, "snapshots");
    guint n = list ? json_array_get_length (list) : 0;

    xe_clear_group (s->list);
    /* Newest first. */
    for (guint i = n; i > 0; i--) {
        const char *name = json_array_get_string_element (list, i - 1);
        const char *reason;
        g_autoptr(GDateTime) when = name ? snapshot_time (name, &reason) : NULL;
        g_autofree char *title = NULL;
        g_autofree char *subtitle = NULL;
        g_autofree char *date = NULL;

        if (name == NULL)
            continue;
        if (when == NULL) {
            adw_preferences_group_add (s->list, xe_row (name, NULL, "document-open-recent-symbolic"));
            continue;
        }
        date = xe_when (when);
        if (g_str_equal (reason, "before-restore")) {
            /* Taken by Recovery before bringing back another snapshot. */
            title = g_strdup (XE_("Before a restore"));
            subtitle = g_strdup_printf (XE_("%s · automatic"), date);
        } else if (g_str_has_prefix (reason, "before-")) {
            title = g_strdup_printf (XE_("Before %s"), reason + strlen ("before-"));
            /* Translators: "Today, 10:12 · automatic". */
            subtitle = g_strdup_printf (XE_("%s · automatic"), date);
        } else {
            title = g_strdup (XE_("Taken by hand"));
            subtitle = g_strdup (date);
        }
        adw_preferences_group_add (s->list, xe_row (title, subtitle, "document-open-recent-symbolic"));
    }
    if (n == 0)
        adw_preferences_group_add (s->list, xe_row (XE_("None yet"), XE_("One is taken before every update."), NULL));
    g_object_unref (s->page);
}

static void
snapshots_refresh (Snapshots *s)
{
    xe_state (snapshots_state, g_object_ref (s->page));
}

static void
taken (gboolean ok, const char *out, const char *err, gpointer data)
{
    Snapshots *s = g_object_get_data (G_OBJECT (data), "xe-snapshots");

    gtk_widget_set_sensitive (s->take, TRUE);
    if (ok)
        xe_toast (GTK_WIDGET (s->list), XE_("Snapshot taken"));
    else if (!xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (s->page), XE_("No snapshot was taken"), why);
    }
    snapshots_refresh (s);
    g_object_unref (s->page);
}

static void
take_clicked (Snapshots *s)
{
    const char *args[] = { "snapshots", "create", NULL };

    gtk_widget_set_sensitive (s->take, FALSE);
    xe_admin (args, NULL, taken, g_object_ref (s->page));
}

AdwNavigationPage *
xe_snapshots_page_new (void)
{
    Snapshots *s = g_new0 (Snapshots, 1);
    AdwPreferencesPage *prefs;
    AdwPreferencesGroup *group;
    GtkWidget *content, *row, *button;

    s->page = xe_page_new (XE_("Snapshots"), "xeeonos-snapshots", &prefs);
    g_object_set_data_full (G_OBJECT (s->page), "xe-snapshots", s, g_free);
    /* As GNOME\'s own pages: what the page is about, at its top. */
    adw_preferences_page_set_description (prefs, XE_("Copies of the settings and of the files of every user, taken by themselves before every update. They take room only for what changed since."));

    s->list = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (s->list, XE_("Snapshots"));
    adw_preferences_group_set_description (s->list, XE_("The newest three are kept."));
    content = adw_button_content_new ();
    adw_button_content_set_icon_name (ADW_BUTTON_CONTENT (content), "list-add-symbolic");
    adw_button_content_set_label (ADW_BUTTON_CONTENT (content), XE_("_Take Now"));
    adw_button_content_set_use_underline (ADW_BUTTON_CONTENT (content), TRUE);
    s->take = gtk_button_new ();
    gtk_button_set_child (GTK_BUTTON (s->take), content);
    gtk_widget_add_css_class (s->take, "flat");
    g_signal_connect_swapped (s->take, "clicked", G_CALLBACK (take_clicked), s);
    adw_preferences_group_set_header_suffix (s->list, s->take);
    adw_preferences_page_add (prefs, s->list);

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    row = xe_row (XE_("Bring Back a Snapshot"),
                  XE_("Restart into Recovery: the current state is saved first."), "dialog-information-symbolic");
    button = row_button (row, XE_("_Restart…"));
    g_signal_connect_swapped (button, "clicked", G_CALLBACK (recovery_clicked), button);
    adw_preferences_group_add (group, row);
    adw_preferences_page_add (prefs, group);

    g_signal_connect_swapped (s->page, "showing", G_CALLBACK (snapshots_refresh), s);
    return s->page;
}

/* ---- Disk Health ---- */

typedef struct {
    AdwNavigationPage *page;
    GtkWidget *icon;
    GtkWidget *title;
    AdwPreferencesGroup *problems;
    GtkWidget *check;
} Health;

static void health_refresh (Health *h);

static void
health_state (JsonObject *state, gpointer data)
{
    Health *h = g_object_get_data (G_OBJECT (data), "xe-health");
    JsonArray *list = xe_arr (state, "health");
    guint n = list ? json_array_get_length (list) : 0;

    xe_clear_group (h->problems);
    if (state == NULL) {
        g_object_unref (h->page);
        return;
    }
    gtk_image_set_from_icon_name (GTK_IMAGE (h->icon), n == 0 ? "xeeonos-up-to-date-symbolic" : "dialog-warning-symbolic");
    gtk_widget_remove_css_class (h->icon, n == 0 ? "warning" : "success");
    gtk_widget_add_css_class (h->icon, n == 0 ? "success" : "warning");
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (h->title), n == 0 ? XE_("The disk is in good shape") : XE_("The disk has a problem"));
    for (guint i = 0; i < n; i++)
        adw_preferences_group_add (h->problems, xe_row (json_array_get_string_element (list, i), NULL, NULL));
    adw_preferences_group_set_description (h->problems, n == 0 ? NULL
                                           : XE_("Copy your files somewhere else (another disk, the cloud), then create a report in Startup & Recovery."));
    gtk_widget_set_visible (GTK_WIDGET (h->problems), n > 0);
    g_object_unref (h->page);
}

static void
health_refresh (Health *h)
{
    xe_state (health_state, g_object_ref (h->page));
}

static void
checked_now (gboolean ok, const char *out, const char *err, gpointer data)
{
    Health *h = g_object_get_data (G_OBJECT (data), "xe-health");

    gtk_widget_set_sensitive (h->check, TRUE);
    if (!ok && !xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (h->page), XE_("Could not check the disk"), why);
    } else if (ok) {
        xe_toast (GTK_WIDGET (h->problems), XE_("Checked now"));
    }
    health_refresh (h);
    g_object_unref (h->page);
}

static void
check_clicked (Health *h)
{
    const char *args[] = { "health", NULL };

    gtk_widget_set_sensitive (h->check, FALSE);
    xe_admin (args, NULL, checked_now, g_object_ref (h->page));
}

AdwNavigationPage *
xe_health_page_new (void)
{
    Health *h = g_new0 (Health, 1);
    AdwPreferencesPage *prefs;
    AdwPreferencesGroup *group;
    GtkWidget *row;

    h->page = xe_page_new (XE_("Disk Health"), "xeeonos-health", &prefs);
    g_object_set_data_full (G_OBJECT (h->page), "xe-health", h, g_free);
    /* As GNOME\'s own pages: what the page is about, at its top. */
    adw_preferences_page_set_description (prefs, XE_("Checked every day: errors of the file system (Btrfs) and the disk's own report (SMART). A notice appears when something is wrong."));

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    row = adw_action_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), "…");
    h->icon = gtk_image_new_from_icon_name ("xeeonos-up-to-date-symbolic");
    gtk_widget_set_valign (h->icon, GTK_ALIGN_CENTER);
    adw_action_row_add_prefix (ADW_ACTION_ROW (row), h->icon);
    h->title = row;
    h->check = row_button (row, XE_("_Check Now"));
    g_signal_connect_swapped (h->check, "clicked", G_CALLBACK (check_clicked), h);
    adw_preferences_group_add (group, row);
    adw_preferences_page_add (prefs, group);

    h->problems = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (h->problems, XE_("Problems"));
    gtk_widget_set_visible (GTK_WIDGET (h->problems), FALSE);
    adw_preferences_page_add (prefs, h->problems);

    g_signal_connect_swapped (h->page, "showing", G_CALLBACK (health_refresh), h);
    return h->page;
}

/* ---- Startup & Recovery ---- */

static const int menu_seconds[] = { 0, 3, 5, 10, 30 };

typedef struct {
    AdwNavigationPage *page;
    AdwComboRow *menu;
    GtkWidget *previous;
    GtkWidget *back;
    GtkWidget *report;
    int seconds;
    gboolean loading;
} Recovery;

static void recovery_refresh (Recovery *r);

static void
menu_subtitle (Recovery *r)
{
    g_autofree char *text = NULL;

    if (r->seconds == 0)
        text = g_strdup (XE_("Hidden: hold a key at power on to see it."));
    else
        text = g_strdup_printf (g_dngettext (XE_DOMAIN, "Shown for %d second at power on.", "Shown for %d seconds at power on.", r->seconds), r->seconds);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (r->menu), text);
}

static void
recovery_state (JsonObject *state, gpointer data)
{
    Recovery *r = g_object_get_data (G_OBJECT (data), "xe-recovery");
    JsonObject *update = xe_obj (state, "update");
    const char *previous = xe_str (update, "previous");
    guint best = 0, i;

    if (state != NULL) {
        r->seconds = (int) xe_int (state, "boot_menu_seconds", 0);
        for (i = 0; i < G_N_ELEMENTS (menu_seconds); i++)
            if (menu_seconds[i] <= r->seconds)
                best = i;
        r->loading = TRUE;
        adw_combo_row_set_selected (r->menu, best);
        r->loading = FALSE;
        menu_subtitle (r);
    }
    if (previous != NULL) {
        /* The name people read, not the technical one (26.12-1T7); with a
         * build number, a comma after it, as xctl's version::subject. */
        g_autofree char *name = xe_version_labeled (previous);
        g_autofree char *plain = xe_version_display (previous);
        g_autofree char *subject = g_strcmp0 (name, plain) != 0 ? g_strconcat (name, ",", NULL) : g_strdup (name);
        g_autofree char *text = g_strdup_printf (XE_("XeeonOS %s starts at the next restart. Your files and settings are not touched."), subject);
        adw_action_row_set_subtitle (ADW_ACTION_ROW (r->previous), text);
    } else {
        adw_action_row_set_subtitle (ADW_ACTION_ROW (r->previous), XE_("The version before this one starts at the next restart. Your files and settings are not touched."));
    }
    g_object_unref (r->page);
}

static void
recovery_refresh (Recovery *r)
{
    xe_state (recovery_state, g_object_ref (r->page));
}

static void
menu_applied (gboolean ok, const char *out, const char *err, gpointer data)
{
    Recovery *r = g_object_get_data (G_OBJECT (data), "xe-recovery");

    gtk_widget_set_sensitive (GTK_WIDGET (r->menu), TRUE);
    if (ok)
        xe_toast (GTK_WIDGET (r->menu), XE_("Saved"));
    else if (!xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (r->page), XE_("Could not change the boot menu"), why);
    }
    recovery_refresh (r);
    g_object_unref (r->page);
}

static void
menu_changed (Recovery *r)
{
    guint i = adw_combo_row_get_selected (r->menu);
    g_autofree char *seconds = NULL;

    if (r->loading || i >= G_N_ELEMENTS (menu_seconds) || menu_seconds[i] == r->seconds)
        return;
    seconds = g_strdup_printf ("%d", menu_seconds[i]);
    {
        const char *args[] = { "boot-menu", "--set-timeout", seconds, NULL };
        gtk_widget_set_sensitive (GTK_WIDGET (r->menu), FALSE);
        xe_admin (args, NULL, menu_applied, g_object_ref (r->page));
    }
}

static void
rolled_back (gboolean ok, const char *out, const char *err, gpointer data)
{
    Recovery *r = g_object_get_data (G_OBJECT (data), "xe-recovery");

    gtk_widget_set_sensitive (r->back, TRUE);
    if (ok) {
        AdwDialog *dialog = adw_alert_dialog_new (XE_("Restart Now?"),
                                                  XE_("The previous version starts at the next restart."));
        adw_alert_dialog_add_responses (ADW_ALERT_DIALOG (dialog), "later", XE_("_Later"), "restart", XE_("_Restart Now"), NULL);
        adw_alert_dialog_set_response_appearance (ADW_ALERT_DIALOG (dialog), "restart", ADW_RESPONSE_SUGGESTED);
        g_signal_connect (dialog, "response::restart", G_CALLBACK (xe_reboot), NULL);
        adw_dialog_present (dialog, GTK_WIDGET (r->page));
    } else if (!xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (r->page), XE_("Could not go back"), why);
    }
    g_object_unref (r->page);
}

static void
back_confirmed (Recovery *r)
{
    const char *args[] = { "rollback", "--yes", NULL };

    gtk_widget_set_sensitive (r->back, FALSE);
    xe_admin (args, NULL, rolled_back, g_object_ref (r->page));
}

static void
back_clicked (Recovery *r)
{
    xe_confirm (GTK_WIDGET (r->page), XE_("Go Back to the Previous Version?"),
                XE_("This version is turned off until the next update, which installs it again. Your files and settings are not touched."),
                XE_("_Go Back"), TRUE, G_CALLBACK (back_confirmed), r);
}

static void
open_folder (GtkWidget *button, const char *path)
{
    g_autoptr(GFile) file = g_file_new_for_path (path);
    g_autoptr(GtkFileLauncher) launcher = gtk_file_launcher_new (file);

    gtk_file_launcher_open_containing_folder (launcher, GTK_WINDOW (gtk_widget_get_root (button)), NULL, NULL, NULL);
}

static void
reported (gboolean ok, const char *out, const char *err, gpointer data)
{
    Recovery *r = g_object_get_data (G_OBJECT (data), "xe-recovery");

    gtk_widget_set_sensitive (r->report, TRUE);
    if (ok) {
        /* "Report written to /var/tmp/xeeonos-report-....tar.zst" */
        const char *at = strstr (out, "Report written to ");
        g_autofree char *path = NULL;
        g_autofree char *body = NULL;
        AdwDialog *dialog;

        if (at != NULL) {
            const char *end;
            at += strlen ("Report written to ");
            end = strchr (at, '\n');
            path = end ? g_strndup (at, end - at) : g_strdup (at);
        }
        body = g_strdup_printf (XE_("Attach it to the report of the problem. It holds versions, disks and logs, no passwords, keys or personal files.\n\n%s"), path ? path : "");
        dialog = adw_alert_dialog_new (XE_("Report Created"), body);
        adw_alert_dialog_add_response (ADW_ALERT_DIALOG (dialog), "close", XE_("_Close"));
        if (path != NULL) {
            GtkWidget *show = gtk_button_new_with_mnemonic (XE_("_Show in Files"));
            gtk_widget_set_halign (show, GTK_ALIGN_CENTER);
            gtk_widget_add_css_class (show, "pill");
            g_signal_connect_data (show, "clicked", G_CALLBACK (open_folder), g_strdup (path),
                                   (GClosureNotify) (void (*) (void)) g_free, 0);
            adw_alert_dialog_set_extra_child (ADW_ALERT_DIALOG (dialog), show);
        }
        adw_dialog_present (dialog, GTK_WIDGET (r->page));
    } else if (!xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (r->page), XE_("No report was created"), why);
    }
    g_object_unref (r->page);
}

static void
report_clicked (Recovery *r)
{
    const char *args[] = { "report", NULL };

    gtk_widget_set_sensitive (r->report, FALSE);
    xe_admin (args, NULL, reported, g_object_ref (r->page));
}

AdwNavigationPage *
xe_recovery_page_new (void)
{
    Recovery *r = g_new0 (Recovery, 1);
    AdwPreferencesPage *prefs;
    AdwPreferencesGroup *group;
    GtkStringList *choices;
    GtkWidget *row, *button;

    r->page = xe_page_new (XE_("Startup & Recovery"), "xeeonos-recovery", &prefs);
    g_object_set_data_full (G_OBJECT (r->page), "xe-recovery", r, g_free);

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (group, XE_("Startup"));
    adw_preferences_group_set_description (group, XE_("Changing it asks for the password of an administrator."));
    choices = gtk_string_list_new (NULL);
    gtk_string_list_append (choices, XE_("Hidden"));
    gtk_string_list_append (choices, XE_("3 seconds"));
    gtk_string_list_append (choices, XE_("5 seconds"));
    gtk_string_list_append (choices, XE_("10 seconds"));
    gtk_string_list_append (choices, XE_("30 seconds"));
    row = adw_combo_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("_Boot Menu"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_combo_row_set_model (ADW_COMBO_ROW (row), G_LIST_MODEL (choices));
    g_object_unref (choices);
    r->menu = ADW_COMBO_ROW (row);
    g_signal_connect_swapped (row, "notify::selected", G_CALLBACK (menu_changed), r);
    adw_preferences_group_add (group, row);
    adw_preferences_page_add (prefs, group);

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (group, XE_("Recovery"));
    r->previous = xe_row (XE_("Go Back to the Previous Version"), NULL, "edit-undo-symbolic");
    r->back = row_button (r->previous, XE_("_Go Back…"));
    g_signal_connect_swapped (r->back, "clicked", G_CALLBACK (back_clicked), r);
    adw_preferences_group_add (group, r->previous);
    row = xe_row (XE_("Restart into Recovery"),
                  XE_("Reinstall, bring back a snapshot, open a shell, erase everything."), "system-reboot-symbolic");
    button = row_button (row, XE_("_Restart…"));
    g_signal_connect_swapped (button, "clicked", G_CALLBACK (recovery_clicked), button);
    adw_preferences_group_add (group, row);
    adw_preferences_page_add (prefs, group);

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (group, XE_("Report a Problem"));
    row = xe_row (XE_("Create a Report"),
                  XE_("Versions, disks and logs in one file, to attach to the report of a problem."), "text-x-generic-symbolic");
    r->report = row_button (row, XE_("C_reate…"));
    g_signal_connect_swapped (r->report, "clicked", G_CALLBACK (report_clicked), r);
    adw_preferences_group_add (group, row);
    adw_preferences_page_add (prefs, group);

    g_signal_connect_swapped (r->page, "showing", G_CALLBACK (recovery_refresh), r);
    return r->page;
}
