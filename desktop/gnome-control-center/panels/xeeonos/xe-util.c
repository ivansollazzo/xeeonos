/*
 * Shared pieces of the XeeonOS pages: running xctl, the JSON state, page
 * scaffolding, systemd units.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <locale.h>
#include <glib/gi18n-lib.h>

#include "cc-list-row.h"
#include "xeeonos.h"

#define ICONS_DIR "/usr/share/xeeonos-settings/icons"

void
xe_init (void)
{
    static gboolean done;
    GdkDisplay *display;

    if (done)
        return;
    done = TRUE;
    bindtextdomain (XE_DOMAIN, "/usr/share/locale");
    bind_textdomain_codeset (XE_DOMAIN, "UTF-8");
    /* Our own symbolic icons (the check mark in a circle, the firewall,
     * the dock), outside hicolor. */
    display = gdk_display_get_default ();
    if (display != NULL)
        gtk_icon_theme_add_search_path (gtk_icon_theme_get_for_display (display), ICONS_DIR);
}

/* ---- running programs ---- */

typedef struct {
    XeRunDone done;
    gpointer data;
} RunData;

static void
run_finished (GObject *source, GAsyncResult *res, gpointer user_data)
{
    GSubprocess *proc = G_SUBPROCESS (source);
    RunData *rd = user_data;
    g_autofree char *out = NULL;
    g_autofree char *err = NULL;
    g_autoptr(GError) error = NULL;
    gboolean ok;

    ok = g_subprocess_communicate_utf8_finish (proc, res, &out, &err, &error);
    if (ok)
        ok = g_subprocess_get_successful (proc);
    else
        err = g_strdup (error->message);
    if (!ok && !g_subprocess_get_if_exited (proc) && err == NULL)
        err = g_strdup ("");
    /* pkexec: 126 = the person closed the password dialog, 127 = not
     * authorized. */
    if (!ok && g_subprocess_get_if_exited (proc)) {
        int status = g_subprocess_get_exit_status (proc);
        if (status == 126 || status == 127) {
            g_free (err);
            err = g_strdup ("xe-cancelled");
        }
    }
    if (rd->done)
        rd->done (ok, out ? out : "", err ? err : "", rd->data);
    g_free (rd);
}

void
xe_run (const char *const *argv, const char *input, XeRunDone done, gpointer data)
{
    g_autoptr(GSubprocess) proc = NULL;
    g_autoptr(GError) error = NULL;
    GSubprocessFlags flags = G_SUBPROCESS_FLAGS_STDOUT_PIPE | G_SUBPROCESS_FLAGS_STDERR_PIPE;
    RunData *rd;

    if (input != NULL)
        flags |= G_SUBPROCESS_FLAGS_STDIN_PIPE;
    proc = g_subprocess_newv (argv, flags, &error);
    if (proc == NULL) {
        if (done)
            done (FALSE, "", error->message, data);
        return;
    }
    rd = g_new0 (RunData, 1);
    rd->done = done;
    rd->data = data;
    g_subprocess_communicate_utf8_async (proc, input, NULL, run_finished, rd);
}

void
xe_admin (const char *const *args, const char *input, XeRunDone done, gpointer data)
{
    g_autoptr(GPtrArray) argv = g_ptr_array_new ();

    g_ptr_array_add (argv, (gpointer) "pkexec");
    g_ptr_array_add (argv, (gpointer) XE_XCTL);
    for (; *args != NULL; args++)
        g_ptr_array_add (argv, (gpointer) *args);
    g_ptr_array_add (argv, NULL);
    xe_run ((const char *const *) argv->pdata, input, done, data);
}

gboolean
xe_cancelled (const char *err)
{
    return g_strcmp0 (err, "xe-cancelled") == 0;
}

char *
xe_error_text (const char *err, const char *fallback)
{
    g_auto(GStrv) lines = NULL;
    const char *last = NULL;

    if (err == NULL || *err == '\0' || xe_cancelled (err))
        return g_strdup (fallback);
    lines = g_strsplit (err, "\n", -1);
    for (int i = 0; lines[i] != NULL; i++) {
        g_strstrip (lines[i]);
        if (*lines[i] != '\0')
            last = lines[i];
    }
    if (last == NULL)
        return g_strdup (fallback);
    if (g_str_has_prefix (last, "xctl: "))
        last += strlen ("xctl: ");
    if (g_str_has_prefix (last, "error: "))
        last += strlen ("error: ");
    return g_strdup (last);
}

/* ---- the state ---- */

typedef struct {
    XeStateDone done;
    gpointer data;
} StateData;

static void
state_read (gboolean ok, const char *out, const char *err, gpointer user_data)
{
    StateData *sd = user_data;
    g_autoptr(JsonParser) parser = json_parser_new ();
    JsonObject *state = NULL;

    if (!ok)
        g_warning ("xctl status --json: %s", err);
    else if (json_parser_load_from_data (parser, out, -1, NULL) &&
             JSON_NODE_HOLDS_OBJECT (json_parser_get_root (parser)))
        state = json_node_get_object (json_parser_get_root (parser));
    sd->done (state, sd->data);
    g_free (sd);
}

void
xe_state (XeStateDone done, gpointer data)
{
    const char *argv[] = { XE_XCTL, "status", "--json", NULL };
    StateData *sd = g_new0 (StateData, 1);

    sd->done = done;
    sd->data = data;
    xe_run (argv, NULL, state_read, sd);
}

const char *
xe_str (JsonObject *o, const char *member)
{
    JsonNode *n;

    if (o == NULL || !json_object_has_member (o, member))
        return NULL;
    n = json_object_get_member (o, member);
    if (!JSON_NODE_HOLDS_VALUE (n) || json_node_get_value_type (n) != G_TYPE_STRING)
        return NULL;
    return json_node_get_string (n);
}

gboolean
xe_bool (JsonObject *o, const char *member, gboolean fallback)
{
    JsonNode *n;

    if (o == NULL || !json_object_has_member (o, member))
        return fallback;
    n = json_object_get_member (o, member);
    if (!JSON_NODE_HOLDS_VALUE (n) || json_node_get_value_type (n) != G_TYPE_BOOLEAN)
        return fallback;
    return json_node_get_boolean (n);
}

gint64
xe_int (JsonObject *o, const char *member, gint64 fallback)
{
    JsonNode *n;

    if (o == NULL || !json_object_has_member (o, member))
        return fallback;
    n = json_object_get_member (o, member);
    if (!JSON_NODE_HOLDS_VALUE (n) || json_node_get_value_type (n) != G_TYPE_INT64)
        return fallback;
    return json_node_get_int (n);
}

JsonObject *
xe_obj (JsonObject *o, const char *member)
{
    JsonNode *n;

    if (o == NULL || !json_object_has_member (o, member))
        return NULL;
    n = json_object_get_member (o, member);
    return JSON_NODE_HOLDS_OBJECT (n) ? json_node_get_object (n) : NULL;
}

JsonArray *
xe_arr (JsonObject *o, const char *member)
{
    JsonNode *n;

    if (o == NULL || !json_object_has_member (o, member))
        return NULL;
    n = json_object_get_member (o, member);
    return JSON_NODE_HOLDS_ARRAY (n) ? json_node_get_array (n) : NULL;
}

/* ---- pages ---- */

AdwNavigationPage *
xe_page_new (const char *title, const char *tag, AdwPreferencesPage **prefs)
{
    AdwNavigationPage *page;
    GtkWidget *view, *toasts, *prefs_page;

    xe_init ();
    prefs_page = adw_preferences_page_new ();
    toasts = adw_toast_overlay_new ();
    adw_toast_overlay_set_child (ADW_TOAST_OVERLAY (toasts), prefs_page);
    view = adw_toolbar_view_new ();
    adw_toolbar_view_add_top_bar (ADW_TOOLBAR_VIEW (view), adw_header_bar_new ());
    adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), toasts);
    page = adw_navigation_page_new_with_tag (view, title, tag);
    if (prefs != NULL)
        *prefs = ADW_PREFERENCES_PAGE (prefs_page);
    return page;
}

void
xe_toast (GtkWidget *any, const char *text)
{
    GtkWidget *overlay = gtk_widget_get_ancestor (any, ADW_TYPE_TOAST_OVERLAY);

    if (overlay == NULL) {
        g_message ("%s", text);
        return;
    }
    adw_toast_overlay_add_toast (ADW_TOAST_OVERLAY (overlay), adw_toast_new (text));
}

void
xe_alert (GtkWidget *any, const char *heading, const char *body)
{
    AdwDialog *dialog = adw_alert_dialog_new (heading, body);

    adw_alert_dialog_add_response (ADW_ALERT_DIALOG (dialog), "close", XE_("_Close"));
    adw_dialog_present (dialog, any);
}

GtkWidget *
xe_link_row (const char *title, const char *subtitle, const char *icon, const char *tag)
{
    return g_object_new (CC_TYPE_LIST_ROW,
                         "title", title,
                         "subtitle", subtitle,
                         "icon-name", icon,
                         "use-underline", TRUE,
                         "show-arrow", TRUE,
                         "action-name", "navigation.push",
                         "action-target", g_variant_new_string (tag),
                         NULL);
}

GtkWidget *
xe_row (const char *title, const char *subtitle, const char *icon)
{
    GtkWidget *row = adw_action_row_new ();

    /* Names of packages, ports, snapshots: plain text. */
    adw_preferences_row_set_use_markup (ADW_PREFERENCES_ROW (row), FALSE);
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), title);
    if (subtitle != NULL)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (row), subtitle);
    if (icon != NULL) {
        GtkWidget *image = gtk_image_new_from_icon_name (icon);
        gtk_widget_set_valign (image, GTK_ALIGN_CENTER);
        adw_action_row_add_prefix (ADW_ACTION_ROW (row), image);
    }
    return row;
}

AdwPreferencesGroup *
xe_header (const char *icon, const char *title, const char *text)
{
    GtkWidget *group, *box, *image, *column, *label;

    group = adw_preferences_group_new ();
    box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 18);
    image = gtk_image_new_from_icon_name (icon);
    gtk_image_set_pixel_size (GTK_IMAGE (image), 32);
    gtk_widget_set_valign (image, GTK_ALIGN_START);
    gtk_widget_add_css_class (image, "dimmed");
    gtk_box_append (GTK_BOX (box), image);
    column = gtk_box_new (GTK_ORIENTATION_VERTICAL, 4);
    label = gtk_label_new (title);
    gtk_label_set_xalign (GTK_LABEL (label), 0);
    gtk_widget_add_css_class (label, "title-3");
    gtk_box_append (GTK_BOX (column), label);
    label = gtk_label_new (text);
    gtk_label_set_xalign (GTK_LABEL (label), 0);
    gtk_label_set_wrap (GTK_LABEL (label), TRUE);
    gtk_widget_add_css_class (label, "dimmed");
    gtk_box_append (GTK_BOX (column), label);
    gtk_box_append (GTK_BOX (box), column);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), box);
    return ADW_PREFERENCES_GROUP (group);
}

static AdwPreferencesPage *
find_prefs (GtkWidget *w)
{
    for (GtkWidget *child = gtk_widget_get_first_child (w); child != NULL;
         child = gtk_widget_get_next_sibling (child)) {
        AdwPreferencesPage *found;

        if (ADW_IS_PREFERENCES_PAGE (child))
            return ADW_PREFERENCES_PAGE (child);
        found = find_prefs (child);
        if (found != NULL)
            return found;
    }
    return NULL;
}

AdwPreferencesPage *
xe_find_prefs (GtkWidget *root)
{
    if (ADW_IS_PREFERENCES_PAGE (root))
        return ADW_PREFERENCES_PAGE (root);
    return find_prefs (root);
}

void
xe_clear_group (AdwPreferencesGroup *group)
{
    GtkWidget *row;

    while ((row = adw_preferences_group_get_row (group, 0)) != NULL)
        adw_preferences_group_remove (group, row);
}

typedef struct {
    GCallback yes;
    gpointer data;
} ConfirmData;

static void
confirm_response (AdwAlertDialog *dialog, const char *response, gpointer user_data)
{
    ConfirmData *cd = user_data;

    if (g_strcmp0 (response, "yes") == 0)
        ((void (*) (gpointer)) cd->yes) (cd->data);
}

void
xe_confirm (GtkWidget *any, const char *heading, const char *body, const char *action,
            gboolean destructive, GCallback yes, gpointer data)
{
    AdwDialog *dialog = adw_alert_dialog_new (heading, body);
    ConfirmData *cd = g_new0 (ConfirmData, 1);

    cd->yes = yes;
    cd->data = data;
    adw_alert_dialog_add_responses (ADW_ALERT_DIALOG (dialog), "cancel", XE_("_Cancel"), "yes", action, NULL);
    adw_alert_dialog_set_response_appearance (ADW_ALERT_DIALOG (dialog), "yes",
                                              destructive ? ADW_RESPONSE_DESTRUCTIVE : ADW_RESPONSE_SUGGESTED);
    adw_alert_dialog_set_default_response (ADW_ALERT_DIALOG (dialog), "cancel");
    adw_alert_dialog_set_close_response (ADW_ALERT_DIALOG (dialog), "cancel");
    g_signal_connect_data (dialog, "response", G_CALLBACK (confirm_response), cd, (GClosureNotify) (void (*) (void)) g_free, 0);
    adw_dialog_present (dialog, any);
}

char *
xe_when (GDateTime *time)
{
    g_autoptr(GDateTime) now = g_date_time_new_now_local ();
    g_autofree char *clock = g_date_time_format (time, "%H:%M");
    int days;

    days = g_date_time_get_day_of_year (now) - g_date_time_get_day_of_year (time) +
           365 * (g_date_time_get_year (now) - g_date_time_get_year (time));
    if (days == 0)
        /* Translators: a time today, e.g. "Today, 10:12". */
        return g_strdup_printf (XE_("Today, %s"), clock);
    if (days == 1)
        return g_strdup_printf (XE_("Yesterday, %s"), clock);
    {
        /* Translators: a date with a time, e.g. "18 December, 21:40"
         * (strftime format). */
        return g_date_time_format (time, XE_("%e %B, %H:%M"));
    }
}

/* ---- systemd ---- */

static char *
unit_property (const char *verb, const char *unit)
{
    g_autofree char *out = NULL;
    const char *argv[] = { "systemctl", verb, unit, NULL };

    if (!g_spawn_sync (NULL, (char **) argv, NULL, G_SPAWN_SEARCH_PATH | G_SPAWN_STDERR_TO_DEV_NULL,
                       NULL, NULL, &out, NULL, NULL, NULL))
        return g_strdup ("");
    return g_strdup (g_strstrip (out));
}

gboolean
xe_unit_running (const char *unit)
{
    g_autofree char *state = unit_property ("is-active", unit);

    return g_str_equal (state, "active") || g_str_equal (state, "activating") ||
           g_str_equal (state, "reloading");
}

gboolean
xe_unit_failed (const char *unit)
{
    g_autofree char *state = unit_property ("is-failed", unit);

    return g_str_equal (state, "failed");
}

typedef struct {
    XeUnitDone done;
    gpointer data;
} UnitData;

static void
unit_called (GObject *source, GAsyncResult *res, gpointer user_data)
{
    UnitData *ud = user_data;
    g_autoptr(GVariant) ret = NULL;
    g_autoptr(GError) error = NULL;

    ret = g_dbus_connection_call_finish (G_DBUS_CONNECTION (source), res, &error);
    if (ud->done) {
        if (ret != NULL)
            ud->done (TRUE, NULL, ud->data);
        else if (g_error_matches (error, G_DBUS_ERROR, G_DBUS_ERROR_ACCESS_DENIED) ||
                 strstr (error->message, "nteractive authentication required") != NULL ||
                 strstr (error->message, "not authorized") != NULL)
            ud->done (FALSE, XE_("The password of an administrator is needed."), ud->data);
        else
            ud->done (FALSE, error->message, ud->data);
    }
    g_free (ud);
}

static void
unit_call (const char *method, const char *unit, XeUnitDone done, gpointer data)
{
    g_autoptr(GError) error = NULL;
    g_autoptr(GDBusConnection) bus = g_bus_get_sync (G_BUS_TYPE_SYSTEM, NULL, &error);
    UnitData *ud;

    if (bus == NULL) {
        if (done)
            done (FALSE, error->message, data);
        return;
    }
    ud = g_new0 (UnitData, 1);
    ud->done = done;
    ud->data = data;
    g_dbus_connection_call (bus, "org.freedesktop.systemd1", "/org/freedesktop/systemd1",
                            "org.freedesktop.systemd1.Manager", method,
                            g_variant_new ("(ss)", unit, "replace"), NULL,
                            G_DBUS_CALL_FLAGS_ALLOW_INTERACTIVE_AUTHORIZATION, -1, NULL,
                            unit_called, ud);
}

void
xe_unit_start (const char *unit, XeUnitDone done, gpointer data)
{
    unit_call ("StartUnit", unit, done, data);
}

void
xe_unit_stop (const char *unit, XeUnitDone done, gpointer data)
{
    unit_call ("StopUnit", unit, done, data);
}

void
xe_reboot (void)
{
    const char *argv[] = { "systemctl", "reboot", NULL };

    g_spawn_async (NULL, (char **) argv, NULL, G_SPAWN_SEARCH_PATH, NULL, NULL, NULL, NULL);
}
