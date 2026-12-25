/*
 * What our patches add to GNOME's own panels (patches/):
 * - System: Updates and Extensions at the top; Snapshots, Disk Health,
 *   Startup & Recovery after GNOME's rows; About alone at the end;
 * - Privacy & Security: Disk Encryption and Firewall; the switch for the
 *   browser connectors (extension flatpak, docs/flatpak.md);
 * - Power: the Hibernation group;
 * - Multitasking: the workspace indicator switch (XeeonOS Shell);
 * - About: channel, build code, sealed system, Arch snapshot, packages;
 * - Secure Shell: `xctl ssh-server on|off`.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "cc-list-row.h"
#include "xeeonos.h"

/* ---- System ---- */

typedef struct {
    GtkWidget *updates_row;
    GtkWidget *extensions_row;
    GtkWidget *snapshots_row;
    GtkWidget *health_row;
} SystemRows;

static void
system_state (JsonObject *state, gpointer data)
{
    GtkWidget *panel = data;
    SystemRows *rows = g_object_get_data (G_OBJECT (panel), "xe-rows");
    g_autofree char *summary = NULL;
    JsonArray *snapshots, *health;

    if (rows == NULL) {
        g_object_unref (panel);
        return;
    }
    summary = xe_update_summary ();
    adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->updates_row), summary);
    snapshots = xe_arr (state, "snapshots");
    if (snapshots != NULL) {
        guint n = json_array_get_length (snapshots);
        g_autofree char *text = n == 0 ? g_strdup (XE_("None yet: one is taken before every update"))
                                       : g_strdup_printf (g_dngettext (XE_DOMAIN, "%u snapshot", "%u snapshots", n), n);
        adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->snapshots_row), text);
    }
    health = xe_arr (state, "health");
    if (state != NULL)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->health_row),
                                     health != NULL && json_array_get_length (health) > 0
                                         ? XE_("There is a problem: open for details")
                                         : XE_("In good shape"));
    g_object_unref (panel);
}

static void
system_refresh (GtkWidget *panel)
{
    xe_state (system_state, g_object_ref (panel));
}

void
xeeonos_system_panel_extend (CcPanel *panel, GtkWidget *about_row)
{
    AdwPreferencesPage *prefs = xe_find_prefs (GTK_WIDGET (panel));
    AdwPreferencesGroup *top, *care, *about;
    GtkWidget *about_group, *dot;
    SystemRows *rows;
    g_autofree char *summary = NULL;

    xe_init ();
    if (prefs == NULL) {
        g_warning ("XeeonOS: no preferences page in the System panel");
        return;
    }
    rows = g_new0 (SystemRows, 1);
    g_object_set_data_full (G_OBJECT (panel), "xe-rows", rows, g_free);

    cc_panel_add_subpage (panel, "xeeonos-updates", xe_updates_page_new ());
    cc_panel_add_subpage (panel, "xeeonos-extensions", xe_extensions_page_new ());
    cc_panel_add_subpage (panel, "xeeonos-snapshots", xe_snapshots_page_new ());
    cc_panel_add_subpage (panel, "xeeonos-health", xe_health_page_new ());
    cc_panel_add_subpage (panel, "xeeonos-recovery", xe_recovery_page_new ());

    /* Updates and Extensions, first. */
    top = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    summary = xe_update_summary ();
    rows->updates_row = xe_link_row (XE_("_Updates"), summary, "software-update-available-symbolic", "xeeonos-updates");
    dot = xeeonos_update_dot_new ();
    /* Before the arrow, as GNOME places indicators. */
    xe_row_add_suffix_first (ADW_ACTION_ROW (rows->updates_row), dot);
    adw_preferences_group_add (top, rows->updates_row);
    rows->extensions_row = xe_link_row (XE_("_Extensions"), XE_("Software added on top of the system"),
                                        "application-x-addon-symbolic", "xeeonos-extensions");
    adw_preferences_group_add (top, rows->extensions_row);
    adw_preferences_page_insert (prefs, top, 0);

    /* Taking care of the system, after GNOME's rows. */
    care = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    rows->snapshots_row = xe_link_row (XE_("S_napshots"), XE_("Copies of settings and files, before every update"),
                                       "document-open-recent-symbolic", "xeeonos-snapshots");
    adw_preferences_group_add (care, rows->snapshots_row);
    rows->health_row = xe_link_row (XE_("Disk _Health"), XE_("Checked every day"), "drive-harddisk-symbolic",
                                    "xeeonos-health");
    adw_preferences_group_add (care, rows->health_row);
    adw_preferences_group_add (care, xe_link_row (XE_("Startup &amp; _Recovery"),
                                                  XE_("Boot menu, previous version, Recovery"),
                                                  "system-reboot-symbolic", "xeeonos-recovery"));

    /* About, alone at the end. */
    about_group = about_row ? gtk_widget_get_ancestor (about_row, ADW_TYPE_PREFERENCES_GROUP) : NULL;
    if (about_group != NULL) {
        g_object_ref (about_row);
        adw_preferences_group_remove (ADW_PREFERENCES_GROUP (about_group), about_row);
    }
    adw_preferences_page_add (prefs, care);
    if (about_group != NULL) {
        about = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
        adw_preferences_group_add (about, about_row);
        g_object_unref (about_row);
        adw_preferences_page_add (prefs, about);
    }

    g_signal_connect (panel, "map", G_CALLBACK (system_refresh), NULL);
}

/* ---- Privacy & Security ---- */

static void
privacy_state (JsonObject *state, gpointer data)
{
    GtkWidget *panel = data;
    GtkWidget *enc_row = g_object_get_data (G_OBJECT (panel), "xe-encryption-row");
    GtkWidget *fw_row = g_object_get_data (G_OBJECT (panel), "xe-firewall-row");
    JsonObject *enc = xe_obj (state, "encryption");
    JsonObject *fw = xe_obj (state, "firewall");

    if (enc_row != NULL && enc != NULL) {
        const char *text;
        if (!xe_bool (enc, "encrypted", FALSE))
            text = XE_("Not encrypted");
        else if (xe_bool (enc, "password", FALSE) && xe_bool (enc, "tpm", FALSE))
            text = XE_("Password at startup · unlocked by this computer");
        else if (xe_bool (enc, "password", FALSE))
            text = XE_("Password at startup");
        else
            text = XE_("Encrypted, no password at startup");
        adw_action_row_set_subtitle (ADW_ACTION_ROW (enc_row), text);
    }
    if (fw_row != NULL && fw != NULL) {
        JsonArray *open = xe_arr (fw, "open");
        guint n = open ? json_array_get_length (open) : 0;
        g_autofree char *text = NULL;

        if (!xe_bool (fw, "active", FALSE))
            text = g_strdup (XE_("Off"));
        else if (n == 0)
            text = g_strdup (XE_("Closed to other computers"));
        else
            text = g_strdup_printf (g_dngettext (XE_DOMAIN, "Closed · %u port open", "Closed · %u ports open", n), n);
        adw_action_row_set_subtitle (ADW_ACTION_ROW (fw_row), text);
    }
    g_object_unref (panel);
}

static void
privacy_refresh (GtkWidget *panel)
{
    xe_state (privacy_state, g_object_ref (panel));
}

static AdwPreferencesGroup *
first_group (GtkWidget *w)
{
    for (GtkWidget *child = gtk_widget_get_first_child (w); child != NULL;
         child = gtk_widget_get_next_sibling (child)) {
        AdwPreferencesGroup *found;

        if (ADW_IS_PREFERENCES_GROUP (child) && gtk_widget_get_visible (child))
            return ADW_PREFERENCES_GROUP (child);
        found = first_group (child);
        if (found != NULL)
            return found;
    }
    return NULL;
}

/* Browsers: the browser connectors (extension flatpak, docs/flatpak.md).
 * The browsers listed in BROWSERS may talk to xdg-native-messaging-proxy
 * (a system override, given when the extension is set up). The switch is
 * for this user only, so it needs no password: off writes "none" for that
 * D-Bus name in the user's own override of each browser (it wins over the
 * system one), on takes the line away again. Hidden without the extension. */
#define BROWSERS "/usr/share/xeeonos/browser-connectors/browsers"
#define NMP_NAME "org.freedesktop.NativeMessagingProxy"
#define BUS_POLICY "Session Bus Policy"

static char **
connector_browsers (void)
{
    g_autofree char *text = NULL;

    if (!g_file_get_contents (BROWSERS, &text, NULL, NULL))
        return NULL;
    return g_strsplit_set (g_strstrip (text), "\n \t", -1);
}

static char *
user_override (const char *app)
{
    return g_build_filename (g_get_user_data_dir (), "flatpak", "overrides", app, NULL);
}

static gboolean
connectors_on (char **apps)
{
    for (char **app = apps; *app != NULL; app++) {
        g_autoptr(GKeyFile) kf = g_key_file_new ();
        g_autofree char *path = NULL;
        g_autofree char *value = NULL;

        if (**app == '\0')
            continue;
        path = user_override (*app);
        if (!g_key_file_load_from_file (kf, path, G_KEY_FILE_KEEP_COMMENTS, NULL))
            continue;
        value = g_key_file_get_string (kf, BUS_POLICY, NMP_NAME, NULL);
        if (g_strcmp0 (value, "none") == 0)
            return FALSE;
    }
    return TRUE;
}

static void
connectors_toggled (AdwSwitchRow *row, GParamSpec *pspec, gpointer data)
{
    g_auto(GStrv) apps = connector_browsers ();
    gboolean on = adw_switch_row_get_active (row);

    if (apps == NULL)
        return;
    for (char **app = apps; *app != NULL; app++) {
        g_autoptr(GKeyFile) kf = g_key_file_new ();
        g_autoptr(GError) error = NULL;
        g_autofree char *path = NULL;
        g_autofree char *dir = NULL;

        if (**app == '\0')
            continue;
        path = user_override (*app);
        g_key_file_load_from_file (kf, path, G_KEY_FILE_KEEP_COMMENTS, NULL);
        if (on)
            g_key_file_remove_key (kf, BUS_POLICY, NMP_NAME, NULL);
        else
            g_key_file_set_string (kf, BUS_POLICY, NMP_NAME, "none");
        dir = g_path_get_dirname (path);
        g_mkdir_with_parents (dir, 0755);
        if (!g_key_file_save_to_file (kf, path, &error))
            g_warning ("XeeonOS: could not write %s: %s", path, error->message);
    }
}

static void
add_browser_connectors (AdwPreferencesPage *prefs)
{
    g_auto(GStrv) apps = connector_browsers ();
    AdwPreferencesGroup *group;
    GtkWidget *row;

    if (apps == NULL)
        return;
    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (group, XE_("Browsers"));
    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("_Flatpak App Connections"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row),
                                 XE_("Compatible Flatpak browsers can talk to installed Flatpak apps, for example password managers."));
    adw_switch_row_set_active (ADW_SWITCH_ROW (row), connectors_on (apps));
    g_signal_connect (row, "notify::active", G_CALLBACK (connectors_toggled), NULL);
    adw_preferences_group_add (group, row);
    /* After GNOME's first group (System), before Devices. */
    adw_preferences_page_insert (prefs, group, 1);
}

void
xeeonos_privacy_panel_extend (CcPanel *panel)
{
    AdwPreferencesPage *prefs = xe_find_prefs (GTK_WIDGET (panel));
    AdwPreferencesGroup *group;
    GtkWidget *row;

    xe_init ();
    if (prefs == NULL) {
        g_warning ("XeeonOS: no preferences page in the Privacy & Security panel");
        return;
    }
    cc_panel_add_subpage (panel, "xeeonos-encryption", xe_encryption_page_new ());
    cc_panel_add_subpage (panel, "xeeonos-firewall", xe_firewall_page_new ());

    /* In GNOME's first group, System (Screen Lock, Location...): groups are
     * named by what they hold, not by who added it. */
    group = first_group (GTK_WIDGET (prefs));
    if (group == NULL) {
        group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
        adw_preferences_page_add (prefs, group);
    }
    row = xe_link_row (XE_("Disk _Encryption"), NULL, "xeeonos-encryption-symbolic", "xeeonos-encryption");
    g_object_set_data (G_OBJECT (panel), "xe-encryption-row", row);
    adw_preferences_group_add (group, row);
    row = xe_link_row (XE_("_Firewall"), NULL, "xeeonos-firewall-symbolic", "xeeonos-firewall");
    g_object_set_data (G_OBJECT (panel), "xe-firewall-row", row);
    adw_preferences_group_add (group, row);
    add_browser_connectors (prefs);

    g_signal_connect (panel, "map", G_CALLBACK (privacy_refresh), NULL);
}

/* ---- Power: hibernation ---- */

static const int hibernate_hours[] = { 1, 3, 6, 12, 24, 0 };

static void hibernate_state (JsonObject *state, gpointer data);

static void
hibernate_applied (gboolean ok, const char *out, const char *err, gpointer data)
{
    GtkWidget *row = data;

    gtk_widget_set_sensitive (row, TRUE);
    if (!ok && !xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (row, XE_("Could not change it"), why);
    }
    /* Show what is in place now (the reference goes to the callback). */
    xe_state (hibernate_state, row);
}

static void
hibernate_changed (AdwComboRow *row)
{
    guint i = adw_combo_row_get_selected (row);
    int current = GPOINTER_TO_INT (g_object_get_data (G_OBJECT (row), "xe-hours"));
    g_autofree char *hours = NULL;

    if (g_object_get_data (G_OBJECT (row), "xe-loading") != NULL || i >= G_N_ELEMENTS (hibernate_hours) ||
        hibernate_hours[i] == current)
        return;
    hours = g_strdup_printf ("%d", hibernate_hours[i]);
    {
        const char *args[] = { "power", "--set-hibernate-delay", hours, NULL };
        g_object_set_data (G_OBJECT (row), "xe-hours", GINT_TO_POINTER (hibernate_hours[i]));
        gtk_widget_set_sensitive (GTK_WIDGET (row), FALSE);
        xe_admin (args, NULL, hibernate_applied, g_object_ref (row));
    }
}

static void
hibernate_state (JsonObject *state, gpointer data)
{
    AdwComboRow *row = data;
    JsonObject *h = xe_obj (state, "hibernate");
    int hours = (int) xe_int (h, "hours", 3);
    guint best = 1;

    if (h != NULL) {
        for (guint i = 0; i < G_N_ELEMENTS (hibernate_hours); i++)
            if (hibernate_hours[i] == hours)
                best = i;
        g_object_set_data (G_OBJECT (row), "xe-loading", GINT_TO_POINTER (1));
        g_object_set_data (G_OBJECT (row), "xe-hours", GINT_TO_POINTER (hours));
        adw_combo_row_set_selected (row, best);
        g_object_set_data (G_OBJECT (row), "xe-loading", NULL);
        if (!xe_bool (h, "possible", TRUE) && hours > 0)
            adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("This computer cannot hibernate now (not enough room for it): it only suspends."));
        else
            adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("Saves everything to the disk and powers off: nothing is lost if the battery runs out."));
    }
    g_object_unref (row);
}

static void
hibernate_refresh (GtkWidget *row)
{
    xe_state (hibernate_state, g_object_ref (row));
}

static void
collect_prefs (GtkWidget *w, GPtrArray *found)
{
    for (GtkWidget *child = gtk_widget_get_first_child (w); child != NULL;
         child = gtk_widget_get_next_sibling (child)) {
        if (ADW_IS_PREFERENCES_PAGE (child))
            g_ptr_array_add (found, child);
        else
            collect_prefs (child, found);
    }
}

static void
hibernation_to_end (GtkWidget *page, AdwPreferencesGroup *group)
{
    g_object_ref (group);
    adw_preferences_page_remove (ADW_PREFERENCES_PAGE (page), group);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (page), group);
    g_object_unref (group);
}

void
xeeonos_power_panel_extend (CcPanel *panel)
{
    g_autoptr(GPtrArray) pages = g_ptr_array_new ();
    AdwPreferencesGroup *group;
    GtkStringList *choices;
    GtkWidget *row;

    xe_init ();
    collect_prefs (GTK_WIDGET (panel), pages);
    if (pages->len == 0) {
        g_warning ("XeeonOS: no preferences page in the Power panel");
        return;
    }
    choices = gtk_string_list_new (NULL);
    gtk_string_list_append (choices, XE_("After 1 hour"));
    gtk_string_list_append (choices, XE_("After 3 hours"));
    gtk_string_list_append (choices, XE_("After 6 hours"));
    gtk_string_list_append (choices, XE_("After 12 hours"));
    gtk_string_list_append (choices, XE_("After 24 hours"));
    gtk_string_list_append (choices, XE_("Never"));
    row = adw_combo_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("_Hibernate After Suspend"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_combo_row_set_model (ADW_COMBO_ROW (row), G_LIST_MODEL (choices));
    g_object_unref (choices);
    adw_combo_row_set_selected (ADW_COMBO_ROW (row), 1);
    g_object_set_data (G_OBJECT (row), "xe-hours", GINT_TO_POINTER (3));
    g_signal_connect (row, "notify::selected", G_CALLBACK (hibernate_changed), NULL);
    g_signal_connect (row, "map", G_CALLBACK (hibernate_refresh), NULL);

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (group, XE_("Hibernation"));
    adw_preferences_group_set_description (group, XE_("Changing it asks for the password of an administrator."));
    adw_preferences_group_add (group, row);
    /* The first page ("General"): it is the only one shown on computers
     * without a battery, where GNOME moves the "Power Saving" groups into
     * it; with a battery it holds the battery and the power mode. */
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (g_ptr_array_index (pages, 0)), group);
    /* GNOME moves its groups in after this (once it knows about the
     * battery): put Hibernation back at the end, after them, each time the
     * page shows. */
    g_signal_connect_object (g_ptr_array_index (pages, 0), "map", G_CALLBACK (hibernation_to_end), group, 0);
}

/* ---- About ---- */

static void
packages_filter_changed (GtkSearchEntry *entry, GtkListBox *list)
{
    gtk_list_box_invalidate_filter (list);
}

static gboolean
packages_filter (GtkListBoxRow *row, gpointer entry)
{
    const char *text = gtk_editable_get_text (GTK_EDITABLE (entry));
    const char *name = g_object_get_data (G_OBJECT (row), "xe-name");

    return text == NULL || *text == '\0' || (name != NULL && strstr (name, text) != NULL);
}

static void
packages_show (GtkWidget *button)
{
    g_autofree char *text = NULL;
    g_auto(GStrv) lines = NULL;
    AdwDialog *dialog;
    GtkWidget *view, *header, *entry, *scroll, *list, *box;

    if (!g_file_get_contents ("/usr/share/xeeonos/packages", &text, NULL, NULL))
        return;
    list = gtk_list_box_new ();
    gtk_list_box_set_selection_mode (GTK_LIST_BOX (list), GTK_SELECTION_NONE);
    gtk_widget_add_css_class (list, "boxed-list");
    lines = g_strsplit (text, "\n", -1);
    for (int i = 0; lines[i] != NULL; i++) {
        g_auto(GStrv) cols = g_strsplit (g_strstrip (lines[i]), " ", 2);
        GtkWidget *row;

        if (cols[0] == NULL || *cols[0] == '\0')
            continue;
        row = adw_action_row_new ();
        adw_preferences_row_set_use_markup (ADW_PREFERENCES_ROW (row), FALSE);
        adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), cols[0]);
        if (cols[1] != NULL)
            adw_action_row_set_subtitle (ADW_ACTION_ROW (row), cols[1]);
        g_object_set_data_full (G_OBJECT (row), "xe-name", g_strdup (cols[0]), g_free);
        gtk_list_box_append (GTK_LIST_BOX (list), row);
    }
    entry = gtk_search_entry_new ();
    gtk_widget_set_margin_bottom (entry, 12);
    gtk_list_box_set_filter_func (GTK_LIST_BOX (list), packages_filter, entry, NULL);
    g_signal_connect (entry, "search-changed", G_CALLBACK (packages_filter_changed), list);
    box = gtk_box_new (GTK_ORIENTATION_VERTICAL, 0);
    gtk_widget_set_margin_start (box, 12);
    gtk_widget_set_margin_end (box, 12);
    gtk_widget_set_margin_bottom (box, 12);
    gtk_box_append (GTK_BOX (box), entry);
    gtk_box_append (GTK_BOX (box), list);
    scroll = gtk_scrolled_window_new ();
    gtk_scrolled_window_set_policy (GTK_SCROLLED_WINDOW (scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_widget_set_vexpand (scroll, TRUE);
    gtk_scrolled_window_set_child (GTK_SCROLLED_WINDOW (scroll), box);
    header = adw_header_bar_new ();
    view = adw_toolbar_view_new ();
    adw_toolbar_view_add_top_bar (ADW_TOOLBAR_VIEW (view), header);
    adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), scroll);
    dialog = adw_dialog_new ();
    adw_dialog_set_title (dialog, XE_("Packages"));
    adw_dialog_set_content_width (dialog, 480);
    adw_dialog_set_content_height (dialog, 600);
    adw_dialog_set_child (dialog, view);
    adw_dialog_present (dialog, button);
}

typedef struct {
    GtkWidget *channel, *build, *sealed, *snapshot, *packages;
} AboutRows;

static void
about_sealed (gboolean ok, const char *out, const char *err, gpointer data)
{
    GtkWidget *row = data;
    GtkWidget *tag = g_object_get_data (G_OBJECT (row), "xe-tag");

    adw_action_row_set_subtitle (ADW_ACTION_ROW (row),
                                 ok ? XE_("Sealed and verified: read-only and checked at every start")
                                    : XE_("Not sealed (a development build, or the live system)"));
    gtk_widget_set_visible (tag, ok);
    g_object_unref (row);
}

static void
about_state (JsonObject *state, gpointer data)
{
    GtkWidget *page = data;
    AboutRows *rows = g_object_get_data (G_OBJECT (page), "xe-about");
    const char *channel = xe_str (state, "channel");
    const char *snapshot = xe_str (state, "snapshot");
    const char *build = xe_str (state, "build_code");
    gint64 packages = xe_int (state, "packages", 0);
    g_autofree char *count = g_strdup_printf ("%" G_GINT64_FORMAT, packages);

    if (rows != NULL && state != NULL) {
        adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->channel),
                                     g_strcmp0 (channel, "stable") == 0    ? XE_("Stable")
                                     : g_strcmp0 (channel, "testing") == 0 ? XE_("Testing")
                                     : channel != NULL                     ? channel
                                                                           : XE_("None (a development build)"));
        adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->build), build ? build : "—");
        adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->snapshot), snapshot ? snapshot : "—");
        adw_action_row_set_subtitle (ADW_ACTION_ROW (rows->packages), count);
    }
    g_object_unref (page);
}

static void
about_refresh (GtkWidget *page)
{
    AboutRows *rows = g_object_get_data (G_OBJECT (page), "xe-about");
    const char *argv[] = { XE_XCTL, "status", "--check", NULL };

    xe_state (about_state, g_object_ref (page));
    xe_run (argv, NULL, about_sealed, g_object_ref (rows->sealed));
}

static AdwPreferencesGroup *
group_titled (GtkWidget *w, const char *title)
{
    for (GtkWidget *child = gtk_widget_get_first_child (w); child != NULL;
         child = gtk_widget_get_next_sibling (child)) {
        AdwPreferencesGroup *found;

        if (ADW_IS_PREFERENCES_GROUP (child) &&
            g_strcmp0 (adw_preferences_group_get_title (ADW_PREFERENCES_GROUP (child)), title) == 0)
            return ADW_PREFERENCES_GROUP (child);
        found = group_titled (child, title);
        if (found != NULL)
            return found;
    }
    return NULL;
}

void
xeeonos_about_page_extend (AdwNavigationPage *page)
{
    AdwPreferencesPage *prefs = xe_find_prefs (GTK_WIDGET (page));
    AdwPreferencesGroup *group;
    AboutRows *rows;
    GtkWidget *tag, *arrow;

    xe_init ();
    if (prefs == NULL) {
        g_warning ("XeeonOS: no preferences page in About");
        return;
    }
    rows = g_new0 (AboutRows, 1);
    g_object_set_data_full (G_OBJECT (page), "xe-about", rows, g_free);
    /* In GNOME's Software Information, after the system's name and build:
     * the same kind of facts, so the same group. */
    group = group_titled (GTK_WIDGET (prefs), _("Software Information"));
    if (group == NULL) {
        group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
        adw_preferences_group_set_title (group, "XeeonOS");
        adw_preferences_page_add (prefs, group);
    }

    rows->channel = xe_row (XE_("Update Channel"), "…", NULL);
    gtk_widget_add_css_class (rows->channel, "property");
    adw_preferences_group_add (group, rows->channel);

    /* The build number, like macOS's (2T15: cycle 2, testing, build 15): it
     * decides which build is newer when changing channel. */
    rows->build = xe_row (XE_("Build Number"), "…", NULL);
    gtk_widget_add_css_class (rows->build, "property");
    adw_preferences_group_add (group, rows->build);

    rows->sealed = xe_row (XE_("System"), "…", NULL);
    gtk_widget_add_css_class (rows->sealed, "property");
    tag = gtk_label_new (XE_("Verified"));
    gtk_widget_set_valign (tag, GTK_ALIGN_CENTER);
    gtk_widget_add_css_class (tag, "success");
    gtk_widget_set_visible (tag, FALSE);
    adw_action_row_add_suffix (ADW_ACTION_ROW (rows->sealed), tag);
    g_object_set_data (G_OBJECT (rows->sealed), "xe-tag", tag);
    adw_preferences_group_add (group, rows->sealed);

    rows->snapshot = xe_row (XE_("Arch Linux Snapshot"), "…", NULL);
    gtk_widget_add_css_class (rows->snapshot, "property");
    adw_preferences_group_add (group, rows->snapshot);

    rows->packages = xe_row (XE_("Packages"), "…", NULL);
    gtk_widget_add_css_class (rows->packages, "property");
    gtk_list_box_row_set_activatable (GTK_LIST_BOX_ROW (rows->packages), TRUE);
    arrow = gtk_image_new_from_icon_name ("go-next-symbolic");
    adw_action_row_add_suffix (ADW_ACTION_ROW (rows->packages), arrow);
    g_signal_connect (rows->packages, "activated", G_CALLBACK (packages_show), NULL);
    adw_preferences_group_add (group, rows->packages);

    g_signal_connect (page, "map", G_CALLBACK (about_refresh), NULL);
}

/* ---- Secure Shell ---- */

static void
ssh_state (JsonObject *state, gpointer data)
{
    AdwSwitchRow *row = data;
    JsonObject *ssh = xe_obj (state, "ssh");

    if (ssh != NULL) {
        gboolean on = xe_bool (ssh, "running", FALSE) || xe_bool (ssh, "enabled", FALSE);
        if (adw_switch_row_get_active (row) != on) {
            /* Not a change asked by the person: do not act on it. */
            g_object_set_data (G_OBJECT (row), "set-from-dbus", GINT_TO_POINTER (1));
            adw_switch_row_set_active (row, on);
        }
    }
    gtk_widget_set_sensitive (GTK_WIDGET (row), TRUE);
    g_object_unref (row);
}

void
xeeonos_secure_shell_get (AdwSwitchRow *row)
{
    xe_init ();
    gtk_widget_set_sensitive (GTK_WIDGET (row), FALSE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row),
                                 XE_("Access this computer from the network with SSH. Turning it on also opens port 22 in the firewall."));
    xe_state (ssh_state, g_object_ref (row));
}

static void
ssh_applied (gboolean ok, const char *out, const char *err, gpointer data)
{
    AdwSwitchRow *row = data;

    if (!ok && !xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (row), XE_("Could not change the SSH server"), why);
    }
    xe_state (ssh_state, row);
}

void
xeeonos_secure_shell_set (AdwSwitchRow *row)
{
    const char *args[] = { "ssh-server", adw_switch_row_get_active (row) ? "on" : "off", NULL };

    gtk_widget_set_sensitive (GTK_WIDGET (row), FALSE);
    xe_admin (args, NULL, ssh_applied, g_object_ref (row));
}

/* ---- Multitasking ---- */

#define DESKTOP_SCHEMA "io.github.xeeonos.desktop"

/* GNOME's "Number of Workspaces" row: the only spin row of the panel, in
 * the Workspaces group (which has no name of its own to find it by). */
static GtkWidget *
find_spin_row (GtkWidget *widget)
{
    if (ADW_IS_SPIN_ROW (widget))
        return widget;
    for (GtkWidget *child = gtk_widget_get_first_child (widget); child;
         child = gtk_widget_get_next_sibling (child)) {
        GtkWidget *row = find_spin_row (child);
        if (row != NULL)
            return row;
    }
    return NULL;
}

/* Workspaces: the switch for the indicator that XeeonOS Shell shows (above
 * the dock) when the workspace changes; off by default. */
void
xeeonos_multitasking_panel_extend (CcPanel *panel)
{
    g_autoptr(GSettingsSchema) schema = NULL;
    GtkWidget *spin, *group, *row;
    GSettings *settings;

    xe_init ();
    schema = g_settings_schema_source_lookup (g_settings_schema_source_get_default (), DESKTOP_SCHEMA, TRUE);
    if (schema == NULL || !g_settings_schema_has_key (schema, "workspace-popup")) {
        g_warning ("XeeonOS: key %s workspace-popup missing, no workspace indicator row", DESKTOP_SCHEMA);
        return;
    }
    spin = find_spin_row (GTK_WIDGET (panel));
    group = spin != NULL ? gtk_widget_get_ancestor (spin, ADW_TYPE_PREFERENCES_GROUP) : NULL;
    if (group == NULL) {
        g_warning ("XeeonOS: no Workspaces group in the Multitasking panel");
        return;
    }
    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Show Workspace When _Switching"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row),
                                 XE_("Briefly shows which workspace you are on, above the dock"));
    settings = g_settings_new (DESKTOP_SCHEMA);
    g_settings_bind (settings, "workspace-popup", row, "active", G_SETTINGS_BIND_DEFAULT);
    g_object_set_data_full (G_OBJECT (row), "xe-settings", settings, g_object_unref);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);
}

/* ---- Sound ---- */

/* Sounds: the switch for the greeting that XeeonOS Shell plays after the
 * login; off by default. `alert` is GNOME's Alert Sound row, last in the
 * group. */
void
xeeonos_sound_panel_extend (GtkWidget *alert)
{
    g_autoptr(GSettingsSchema) schema = NULL;
    GtkWidget *group, *row;
    GSettings *settings;

    xe_init ();
    schema = g_settings_schema_source_lookup (g_settings_schema_source_get_default (), DESKTOP_SCHEMA, TRUE);
    if (schema == NULL || !g_settings_schema_has_key (schema, "login-sound")) {
        g_warning ("XeeonOS: key %s login-sound missing, no login sound row", DESKTOP_SCHEMA);
        return;
    }
    group = gtk_widget_get_ancestor (alert, ADW_TYPE_PREFERENCES_GROUP);
    if (group == NULL) {
        g_warning ("XeeonOS: no Sounds group in the Sound panel");
        return;
    }
    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Lo_gin Sound"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("Plays a short greeting after you log in"));
    settings = g_settings_new (DESKTOP_SCHEMA);
    g_settings_bind (settings, "login-sound", row, "active", G_SETTINGS_BIND_DEFAULT);
    g_object_set_data_full (G_OBJECT (row), "xe-settings", settings, g_object_unref);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);
}
