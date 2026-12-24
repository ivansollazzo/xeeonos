/*
 * Overview: the first page of Settings (sidebar row "Overview", at the
 * top). Settings opened from its icon always starts here; a direct link
 * (`gnome-control-center wifi`, a notification) opens its own page.
 *
 * At the top the computer: its icon, its name and, on one line, its model
 * and the system, read where About reads them (hostnamed, os-release).
 * Below, the state of the system, one row per thing, each opening its
 * page: Updates (with the same button as the Updates page when a version
 * waits), Extensions, Security, Disk Health, Snapshots and Battery (only
 * on computers with one). Every row says what that page says, in the same
 * words: nothing here that the pages do not show.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "shell/cc-window.h"
#include "cc-hostname.h"
#include "cc-list-row.h"
#include "xeeonos.h"

/* panels/system/about/cc-about-page.c: the model as About shows it. */
extern char *get_hardware_model_string (void);

/* GNOME's own texts, in GNOME's translations (the same words as its pages);
 * not ours to translate, so not _() or ngettext() that po/update.sh reads. */
#define GNOME_(s) g_dgettext (GETTEXT_PACKAGE, s)
#define GNOME_N_(s, p, n) g_dngettext (GETTEXT_PACKAGE, s, p, n)

#define CC_TYPE_OVERVIEW_PANEL (cc_overview_panel_get_type ())
G_DECLARE_FINAL_TYPE (CcOverviewPanel, cc_overview_panel, CC, OVERVIEW_PANEL, CcPanel)

struct _CcOverviewPanel {
    CcPanel parent_instance;

    GtkImage *icon;
    GtkLabel *name;
    GtkLabel *details;

    GtkWidget *updates;
    GtkWidget *update_button;
    XeUpdateAction update_action;
    GtkWidget *extensions;
    GtkWidget *security;
    GtkWidget *health;
    GtkWidget *snapshots;
    GtkWidget *battery;

    GDBusProxy *upower;
    guint tick;
};

CC_PANEL_REGISTER (CcOverviewPanel, cc_overview_panel)

/* ---- going to a page ---- */

static void
open_page (CcOverviewPanel *self, const char *panel, const char *subpage)
{
    g_autoptr(GError) error = NULL;
    GVariant *parameters = NULL;

    if (subpage != NULL) {
        GVariantBuilder builder;

        g_variant_builder_init (&builder, G_VARIANT_TYPE ("av"));
        g_variant_builder_add (&builder, "v", g_variant_new_string (subpage));
        parameters = g_variant_builder_end (&builder);
    }
    /* It slides in over the Overview, and back returns here. */
    if (!cc_window_open_from_overview (cc_panel_get_toplevel (CC_PANEL (self)), panel, parameters, &error))
        g_warning ("XeeonOS: could not open %s: %s", panel, error->message);
}

static GtkWidget *
link_row (CcOverviewPanel *self, const char *title, const char *icon, const char *panel, const char *subpage)
{
    GtkWidget *row = g_object_new (CC_TYPE_LIST_ROW,
                                   "title", title,
                                   "subtitle", "…",
                                   "icon-name", icon,
                                   "use-underline", TRUE,
                                   "show-arrow", TRUE,
                                   "activatable", TRUE,
                                   NULL);

    g_object_set_data (G_OBJECT (row), "xe-panel", (gpointer) panel);
    g_object_set_data (G_OBJECT (row), "xe-subpage", (gpointer) subpage);
    return row;
}

static void
row_activated (CcOverviewPanel *self, AdwActionRow *row)
{
    open_page (self, g_object_get_data (G_OBJECT (row), "xe-panel"),
               g_object_get_data (G_OBJECT (row), "xe-subpage"));
}

/* ---- the computer ---- */

/* hostnamed's icon (e.g. "computer-laptop"), else one by the chassis. */
static const char *
computer_icon (char **owned)
{
    GtkIconTheme *theme = gtk_icon_theme_get_for_display (gdk_display_get_default ());
    g_autofree char *icon = cc_hostname_get_property (cc_hostname_get_default (), "IconName");
    g_autofree char *chassis = cc_hostname_get_chassis_type (cc_hostname_get_default ());
    const char *by_chassis = "computer-symbolic";

    if (icon != NULL && *icon != '\0') {
        *owned = g_strconcat (icon, "-symbolic", NULL);
        if (gtk_icon_theme_has_icon (theme, *owned))
            return *owned;
        g_clear_pointer (owned, g_free);
    }
    if (g_strcmp0 (chassis, "laptop") == 0 || g_strcmp0 (chassis, "convertible") == 0)
        by_chassis = "computer-laptop-symbolic";
    else if (g_strcmp0 (chassis, "tablet") == 0)
        by_chassis = "tablet-symbolic";
    else if (g_strcmp0 (chassis, "handset") == 0)
        by_chassis = "phone-symbolic";
    return gtk_icon_theme_has_icon (theme, by_chassis) ? by_chassis : "computer-symbolic";
}

static void
load_computer (CcOverviewPanel *self)
{
    g_autofree char *icon = NULL;
    g_autofree char *name = cc_hostname_get_display_hostname (cc_hostname_get_default ());
    g_autofree char *model = get_hardware_model_string ();
    g_autofree char *os = g_get_os_info (G_OS_INFO_KEY_PRETTY_NAME);
    g_autofree char *version = g_get_os_info ("IMAGE_VERSION");
    g_autofree char *system = NULL;
    g_autofree char *line = NULL;

    gtk_image_set_from_icon_name (self->icon, computer_icon (&icon));
    gtk_label_set_label (self->name, name != NULL && *name != '\0' ? name : "");
    if (os == NULL)
        os = g_get_os_info (G_OS_INFO_KEY_NAME);
    if (version != NULL && *version != '\0') {
        /* The name people read: "XeeonOS 27.1 (testing build)", "XeeonOS 27.1.1". */
        g_autofree char *readable = xe_version_display (version);
        system = g_strdup_printf ("XeeonOS %s", readable);
    } else
        system = g_strdup (os ? os : "XeeonOS");
    if (model != NULL && *model != '\0')
        /* Translators: "Lenovo ThinkPad T14 · XeeonOS 26.12.6". */
        line = g_strdup_printf (XE_("%s · %s"), model, system);
    else
        line = g_steal_pointer (&system);
    gtk_label_set_label (self->details, line);
}

/* ---- Updates ---- */

static void
load_updates (CcOverviewPanel *self)
{
    g_autofree char *summary = xe_update_summary ();

    adw_action_row_set_subtitle (ADW_ACTION_ROW (self->updates), summary);
    self->update_action = xe_update_action ();
    gtk_widget_set_visible (self->update_button, self->update_action != XE_UPDATE_NONE);
    /* The words of the Updates page's button. */
    if (self->update_action == XE_UPDATE_INSTALL)
        gtk_button_set_label (GTK_BUTTON (self->update_button), XE_("_Install"));
    else if (self->update_action == XE_UPDATE_RESTART)
        gtk_button_set_label (GTK_BUTTON (self->update_button), XE_("_Restart Now"));
}

static void
install_started (gboolean ok, const char *error, gpointer data)
{
    CcOverviewPanel *self = data;

    /* The Updates page follows the update, or says why it did not start. */
    open_page (self, "system", "xeeonos-updates");
    g_object_unref (self);
}

static void
update_button_clicked (CcOverviewPanel *self)
{
    if (self->update_action == XE_UPDATE_RESTART)
        xe_reboot ();
    else if (self->update_action == XE_UPDATE_INSTALL)
        xe_update_install (install_started, g_object_ref (self));
}

static gboolean
tick (gpointer data)
{
    load_updates (CC_OVERVIEW_PANEL (data));
    return G_SOURCE_CONTINUE;
}

/* ---- xctl status: Security, Disk Health, Snapshots ---- */

static void
state_read (JsonObject *state, gpointer data)
{
    CcOverviewPanel *self = data;
    JsonObject *encryption, *firewall;
    JsonArray *health, *snapshots;
    g_autoptr(GPtrArray) off = g_ptr_array_new ();

    if (state == NULL) {
        g_object_unref (self);
        return;
    }

    /* Security: what Disk Encryption, Firewall and GNOME's Device Security
     * say (the same EFI variable for Secure Boot). Encryption is on with a
     * password: without one the disk opens by itself. */
    encryption = xe_obj (state, "encryption");
    firewall = xe_obj (state, "firewall");
    if (!xe_bool (encryption, "password", FALSE))
        g_ptr_array_add (off, (gpointer) XE_("encryption"));
    if (!xe_bool (firewall, "active", FALSE))
        g_ptr_array_add (off, (gpointer) XE_("firewall"));
    if (g_strcmp0 (xe_str (state, "secure_boot"), "on") != 0)
        g_ptr_array_add (off, (gpointer) "Secure Boot");
    if (off->len == 0) {
        adw_action_row_set_subtitle (ADW_ACTION_ROW (self->security),
                                     XE_("Encryption, firewall and Secure Boot on"));
    } else {
        g_autofree char *list = NULL;
        g_autofree char *text = NULL;

        g_ptr_array_add (off, NULL);
        list = g_strjoinv (", ", (char **) off->pdata);
        /* Translators: "Off: encryption, Secure Boot". */
        text = g_strdup_printf (XE_("Off: %s"), list);
        adw_action_row_set_subtitle (ADW_ACTION_ROW (self->security), text);
    }

    /* Disk Health: the words of the row in System. */
    health = xe_arr (state, "health");
    adw_action_row_set_subtitle (ADW_ACTION_ROW (self->health),
                                 health != NULL && json_array_get_length (health) > 0
                                     ? XE_("There is a problem: open for details")
                                     : XE_("In good shape"));

    /* Snapshots: the newest ("2026-12-22_180000-before-26.12.7"). */
    snapshots = xe_arr (state, "snapshots");
    if (snapshots == NULL || json_array_get_length (snapshots) == 0) {
        adw_action_row_set_subtitle (ADW_ACTION_ROW (self->snapshots),
                                     XE_("None yet: one is taken before every update"));
    } else {
        const char *name = json_array_get_string_element (snapshots, json_array_get_length (snapshots) - 1);
        int y, mo, d, h, mi, s;

        if (name != NULL && sscanf (name, "%4d-%2d-%2d_%2d%2d%2d", &y, &mo, &d, &h, &mi, &s) == 6) {
            g_autoptr(GDateTime) when = g_date_time_new_local (y, mo, d, h, mi, s);
            g_autofree char *date = when ? xe_when (when) : NULL;
            g_autofree char *text = date ? g_strdup_printf (XE_("Latest: %s"), date) : NULL;

            adw_action_row_set_subtitle (ADW_ACTION_ROW (self->snapshots), text ? text : name);
        } else {
            adw_action_row_set_subtitle (ADW_ACTION_ROW (self->snapshots), name ? name : "");
        }
    }
    g_object_unref (self);
}

/* ---- Extensions: how many are on ---- */

static void
extensions_read (gboolean ok, const char *out, const char *err, gpointer data)
{
    CcOverviewPanel *self = data;
    g_autoptr(JsonParser) parser = json_parser_new ();
    JsonArray *installed = NULL;
    guint on = 0;

    if (ok && json_parser_load_from_data (parser, out, -1, NULL) && JSON_NODE_HOLDS_OBJECT (json_parser_get_root (parser)))
        installed = xe_arr (json_node_get_object (json_parser_get_root (parser)), "installed");
    if (installed != NULL) {
        g_autofree char *text = NULL;

        for (guint i = 0; i < json_array_get_length (installed); i++)
            if (xe_bool (json_array_get_object_element (installed, i), "on", FALSE))
                on++;
        text = g_strdup_printf (g_dngettext (XE_DOMAIN, "%u on", "%u on", on), on);
        adw_action_row_set_subtitle (ADW_ACTION_ROW (self->extensions), text);
    } else {
        adw_action_row_set_subtitle (ADW_ACTION_ROW (self->extensions), XE_("Software added on top of the system"));
    }
    g_object_unref (self);
}

/* ---- Battery: UPower's display device, in the words of Power ---- */

enum { UP_CHARGING = 1, UP_DISCHARGING, UP_EMPTY, UP_FULL, UP_PENDING_CHARGE, UP_PENDING_DISCHARGE };

/* As panels/power/cc-battery-row.c, with GNOME's own translations. */
static char *
time_text (gint64 seconds)
{
    int minutes = (int) ((seconds / 60.0) + 0.5);
    int hours;

    if (minutes == 0)
        return g_strdup (GNOME_("Unknown time"));
    if (minutes < 60)
        return g_strdup_printf (GNOME_N_ ("%i minute", "%i minutes", minutes), minutes);
    hours = minutes / 60;
    minutes = minutes % 60;
    if (minutes == 0)
        return g_strdup_printf (GNOME_N_ ("%i hour", "%i hours", hours), hours);
    return g_strdup_printf (GNOME_("%i %s %i %s"), hours, GNOME_N_ ("hour", "hours", hours), minutes,
                            GNOME_N_ ("minute", "minutes", minutes));
}

static char *
battery_details (double percentage, guint state, gint64 seconds)
{
    g_autofree char *time = seconds > 0 ? time_text (seconds) : NULL;

    switch (state) {
    case UP_CHARGING:
        return time ? g_strdup_printf (GNOME_("%s until fully charged"), time) : g_strdup (GNOME_("Charging"));
    case UP_DISCHARGING:
    case UP_PENDING_DISCHARGE:
        if (time == NULL)
            return g_strdup (GNOME_("Discharging"));
        return g_strdup_printf (percentage < 20 ? GNOME_("Caution: %s remaining") : GNOME_("%s remaining"), time);
    case UP_FULL:
        return g_strdup (GNOME_("Fully charged"));
    case UP_PENDING_CHARGE:
        return g_strdup (GNOME_("Not charging"));
    case UP_EMPTY:
        return g_strdup (GNOME_("Empty"));
    default:
        return NULL;
    }
}

static void
load_battery (CcOverviewPanel *self)
{
    g_autoptr(GVariant) present = NULL;
    g_autoptr(GVariant) type = NULL;
    g_autoptr(GVariant) percentage = NULL;
    g_autoptr(GVariant) state = NULL;
    g_autoptr(GVariant) empty = NULL;
    g_autoptr(GVariant) full = NULL;
    g_autofree char *level = NULL;
    g_autofree char *details = NULL;
    g_autofree char *text = NULL;
    guint s;

    if (self->upower != NULL) {
        present = g_dbus_proxy_get_cached_property (self->upower, "IsPresent");
        type = g_dbus_proxy_get_cached_property (self->upower, "Type");
    }
    /* Type 2: a battery (not a UPS, not a mouse). */
    if (present == NULL || !g_variant_get_boolean (present) || type == NULL || g_variant_get_uint32 (type) != 2) {
        gtk_widget_set_visible (self->battery, FALSE);
        return;
    }
    percentage = g_dbus_proxy_get_cached_property (self->upower, "Percentage");
    state = g_dbus_proxy_get_cached_property (self->upower, "State");
    empty = g_dbus_proxy_get_cached_property (self->upower, "TimeToEmpty");
    full = g_dbus_proxy_get_cached_property (self->upower, "TimeToFull");
    s = state ? g_variant_get_uint32 (state) : 0;
    /* Translators of GNOME: the battery charge level (e.g. 50%). */
    level = g_strdup_printf (GNOME_("%d %%"), percentage ? (int) g_variant_get_double (percentage) : 0);
    details = battery_details (percentage ? g_variant_get_double (percentage) : 0, s,
                               s == UP_CHARGING ? (full ? g_variant_get_int64 (full) : 0)
                                                : (empty ? g_variant_get_int64 (empty) : 0));
    text = details ? g_strdup_printf (XE_("%s · %s"), level, details) : g_strdup (level);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (self->battery), text);
    gtk_widget_set_visible (self->battery, TRUE);
}

static void
upower_ready (GObject *source, GAsyncResult *result, gpointer data)
{
    g_autoptr(CcOverviewPanel) self = data;
    GDBusProxy *proxy = g_dbus_proxy_new_for_bus_finish (result, NULL);

    if (proxy == NULL)
        return;
    self->upower = proxy;
    g_signal_connect_object (proxy, "g-properties-changed", G_CALLBACK (load_battery), self, G_CONNECT_SWAPPED);
    load_battery (self);
}

/* ---- reading everything ---- */

static void
load (CcOverviewPanel *self)
{
    const char *argv[] = { XE_XCTL, "extensions", "list", "--json", "--offline", NULL };

    load_computer (self);
    load_updates (self);
    load_battery (self);
    xe_state (state_read, g_object_ref (self));
    xe_run (argv, NULL, extensions_read, g_object_ref (self));
}

static void
cc_overview_panel_dispose (GObject *object)
{
    CcOverviewPanel *self = CC_OVERVIEW_PANEL (object);

    g_clear_handle_id (&self->tick, g_source_remove);
    g_clear_object (&self->upower);
    G_OBJECT_CLASS (cc_overview_panel_parent_class)->dispose (object);
}

static void
cc_overview_panel_class_init (CcOverviewPanelClass *klass)
{
    G_OBJECT_CLASS (klass)->dispose = cc_overview_panel_dispose;
}

static void
cc_overview_panel_init (CcOverviewPanel *self)
{
    GtkWidget *view, *prefs, *group, *box, *dot;

    xe_init ();
    view = adw_toolbar_view_new ();
    adw_toolbar_view_add_top_bar (ADW_TOOLBAR_VIEW (view), adw_header_bar_new ());
    adw_navigation_page_set_child (ADW_NAVIGATION_PAGE (self), view);
    prefs = adw_preferences_page_new ();
    adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), prefs);

    /* The computer, with the names About shows. */
    group = adw_preferences_group_new ();
    box = gtk_box_new (GTK_ORIENTATION_VERTICAL, 6);
    self->icon = GTK_IMAGE (gtk_image_new ());
    gtk_image_set_pixel_size (self->icon, 64);
    gtk_widget_set_margin_bottom (GTK_WIDGET (self->icon), 6);
    gtk_box_append (GTK_BOX (box), GTK_WIDGET (self->icon));
    self->name = GTK_LABEL (gtk_label_new (NULL));
    gtk_label_set_wrap (self->name, TRUE);
    gtk_label_set_justify (self->name, GTK_JUSTIFY_CENTER);
    gtk_widget_add_css_class (GTK_WIDGET (self->name), "title-1");
    gtk_box_append (GTK_BOX (box), GTK_WIDGET (self->name));
    self->details = GTK_LABEL (gtk_label_new (NULL));
    gtk_label_set_wrap (self->details, TRUE);
    gtk_label_set_justify (self->details, GTK_JUSTIFY_CENTER);
    gtk_widget_add_css_class (GTK_WIDGET (self->details), "dimmed");
    gtk_box_append (GTK_BOX (box), GTK_WIDGET (self->details));
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), box);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    /* The state of the system. */
    group = adw_preferences_group_new ();
    adw_preferences_group_set_title (ADW_PREFERENCES_GROUP (group), XE_("System Status"));

    self->updates = link_row (self, XE_("_Updates"), "software-update-available-symbolic", "system", "xeeonos-updates");
    self->update_button = gtk_button_new_with_mnemonic (XE_("_Install"));
    gtk_widget_add_css_class (self->update_button, "suggested-action");
    gtk_widget_set_valign (self->update_button, GTK_ALIGN_CENTER);
    g_signal_connect_object (self->update_button, "clicked", G_CALLBACK (update_button_clicked), self, G_CONNECT_SWAPPED);
    /* The button, then the dot, then the arrow, as in System. */
    dot = xeeonos_update_dot_new ();
    xe_row_add_suffix_first (ADW_ACTION_ROW (self->updates), dot);
    xe_row_add_suffix_first (ADW_ACTION_ROW (self->updates), self->update_button);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->updates);

    self->extensions = link_row (self, XE_("_Extensions"), "application-x-addon-symbolic", "system", "xeeonos-extensions");
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->extensions);
    self->security = link_row (self, XE_("_Security"), "security-high-symbolic", "privacy", NULL);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->security);
    self->health = link_row (self, XE_("Disk _Health"), "drive-harddisk-symbolic", "system", "xeeonos-health");
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->health);
    self->snapshots = link_row (self, XE_("S_napshots"), "document-open-recent-symbolic", "system", "xeeonos-snapshots");
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->snapshots);
    self->battery = link_row (self, GNOME_("Battery"), "battery-symbolic", "power", NULL);
    gtk_widget_set_visible (self->battery, FALSE);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->battery);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    g_signal_connect_object (self->updates, "activated", G_CALLBACK (row_activated), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->extensions, "activated", G_CALLBACK (row_activated), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->security, "activated", G_CALLBACK (row_activated), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->health, "activated", G_CALLBACK (row_activated), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->snapshots, "activated", G_CALLBACK (row_activated), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->battery, "activated", G_CALLBACK (row_activated), self, G_CONNECT_SWAPPED);

    g_dbus_proxy_new_for_bus (G_BUS_TYPE_SYSTEM, G_DBUS_PROXY_FLAGS_NONE, NULL, "org.freedesktop.UPower",
                              "/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device",
                              NULL, upower_ready, g_object_ref (self));
    /* Read again each time the page is shown, and the update row every few
     * seconds while it is, as the dot does. */
    g_signal_connect_object (self, "map", G_CALLBACK (load), self, G_CONNECT_SWAPPED);
    self->tick = g_timeout_add_seconds (5, tick, self);
    load (self);
}
