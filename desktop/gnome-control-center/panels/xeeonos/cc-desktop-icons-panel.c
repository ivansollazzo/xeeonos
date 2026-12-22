/*
 * Desktop: the settings of XeeonOS Desktop Icons (desktop/desktop-icons),
 * a panel of its own after Appearance. Whether the icons are shown, their
 * size, how they are arranged and which special icons are on the desktop;
 * the rest is fixed in the extension's schema (docs/desktop.md).
 *
 * It writes the extension's own GSettings (org.gnome.shell.extensions.
 * xeeonos-desktop-icons), which the icons follow at once. "Desktop Icons"
 * (show-icons) stops the icons program while the extension stays enabled.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "shell/cc-application.h"
#include "shell/cc-shell-model.h"
#include "xeeonos.h"

#define ICONS_UUID "desktop-icons@xeeonos.github.io"
#define ICONS_SCHEMA "org.gnome.shell.extensions.xeeonos-desktop-icons"

#define CC_TYPE_DESKTOP_ICONS_PANEL (cc_desktop_icons_panel_get_type ())
G_DECLARE_FINAL_TYPE (CcDesktopIconsPanel, cc_desktop_icons_panel, CC, DESKTOP_ICONS_PANEL, CcPanel)

struct _CcDesktopIconsPanel {
    CcPanel parent_instance;

    GSettings *settings;
    AdwSwitchRow *show;
    GtkWidget *icons_group;
    GtkWidget *show_group;
    AdwComboRow *size;
    AdwComboRow *layout;
    AdwComboRow *order;
    AdwSwitchRow *stacked;
    AdwSwitchRow *home;
    AdwSwitchRow *trash;
    AdwSwitchRow *volumes;
    gboolean loading;
};

CC_PANEL_REGISTER (CcDesktopIconsPanel, cc_desktop_icons_panel)

/* The choices, in the order of the lists; tiny and "Name Z-A" are left out. */
static const char *const sizes[] = { "small", "standard", "large" };
static const char *const orders[] = { "NAME", "MODIFIEDTIME", "KIND", "SIZE" };
enum { LAYOUT_GRID, LAYOUT_AUTO, LAYOUT_FREE };

static guint
index_of (const char *const *list, guint n, const char *value, guint fallback)
{
    for (guint i = 0; i < n; i++)
        if (g_strcmp0 (list[i], value) == 0)
            return i;
    return fallback;
}

/* ---- settings ---- */

static void
sync_from_settings (CcDesktopIconsPanel *self)
{
    g_autofree char *size = g_settings_get_string (self->settings, "icon-size");
    g_autofree char *order = g_settings_get_string (self->settings, "arrangeorder");
    gboolean on = g_settings_get_boolean (self->settings, "show-icons");
    guint layout;

    if (g_settings_get_boolean (self->settings, "keep-arranged"))
        layout = LAYOUT_AUTO;
    else if (g_settings_get_boolean (self->settings, "free-position-icons"))
        layout = LAYOUT_FREE;
    else
        layout = LAYOUT_GRID;

    self->loading = TRUE;
    adw_switch_row_set_active (self->show, on);
    /* "tiny" (not offered) shows as Small. */
    adw_combo_row_set_selected (self->size, index_of (sizes, G_N_ELEMENTS (sizes), size, 0));
    adw_combo_row_set_selected (self->layout, layout);
    adw_combo_row_set_selected (self->order, index_of (orders, G_N_ELEMENTS (orders), order, 0));
    gtk_widget_set_visible (GTK_WIDGET (self->order), layout == LAYOUT_AUTO);
    adw_switch_row_set_active (self->stacked, g_settings_get_boolean (self->settings, "keep-stacked"));
    adw_switch_row_set_active (self->home, g_settings_get_boolean (self->settings, "show-home"));
    adw_switch_row_set_active (self->trash, g_settings_get_boolean (self->settings, "show-trash"));
    adw_switch_row_set_active (self->volumes, g_settings_get_boolean (self->settings, "show-volumes"));
    gtk_widget_set_sensitive (self->icons_group, on);
    gtk_widget_set_sensitive (self->show_group, on);
    self->loading = FALSE;
}

static void
show_changed (CcDesktopIconsPanel *self)
{
    if (!self->loading)
        g_settings_set_boolean (self->settings, "show-icons", adw_switch_row_get_active (self->show));
}

static void
size_changed (CcDesktopIconsPanel *self)
{
    guint i = adw_combo_row_get_selected (self->size);

    if (!self->loading && i < G_N_ELEMENTS (sizes))
        g_settings_set_string (self->settings, "icon-size", sizes[i]);
}

static void
layout_changed (CcDesktopIconsPanel *self)
{
    guint layout = adw_combo_row_get_selected (self->layout);

    if (self->loading || layout > LAYOUT_FREE)
        return;
    /* Arranged automatically wins over free positions in the icons
     * program, so only one of the two is ever on. */
    g_settings_set_boolean (self->settings, "keep-arranged", layout == LAYOUT_AUTO);
    g_settings_set_boolean (self->settings, "free-position-icons", layout == LAYOUT_FREE);
}

static void
order_changed (CcDesktopIconsPanel *self)
{
    guint i = adw_combo_row_get_selected (self->order);

    if (!self->loading && i < G_N_ELEMENTS (orders))
        g_settings_set_string (self->settings, "arrangeorder", orders[i]);
}

static void
switch_changed (AdwSwitchRow *row, GParamSpec *pspec, CcDesktopIconsPanel *self)
{
    const char *key = g_object_get_data (G_OBJECT (row), "key");

    if (!self->loading && key != NULL)
        g_settings_set_boolean (self->settings, key, adw_switch_row_get_active (row));
}

/* ---- the panel ---- */

static void
cc_desktop_icons_panel_dispose (GObject *object)
{
    CcDesktopIconsPanel *self = CC_DESKTOP_ICONS_PANEL (object);

    g_clear_object (&self->settings);
    G_OBJECT_CLASS (cc_desktop_icons_panel_parent_class)->dispose (object);
}

static void
cc_desktop_icons_panel_class_init (CcDesktopIconsPanelClass *klass)
{
    G_OBJECT_CLASS (klass)->dispose = cc_desktop_icons_panel_dispose;
}

/* ---- the Desktop row exists only while the extension is on ----
 *
 * Like the Dock row (cc-dock-panel.c): turning XeeonOS Desktop Icons off
 * in the Extensions app or with gnome-extensions hides the row at once.
 * The switch on the page (show-icons) does not: it only hides the icons. */

static gboolean
icons_enabled (GSettings *shell)
{
    g_auto(GStrv) enabled = g_settings_get_strv (shell, "enabled-extensions");
    g_auto(GStrv) disabled = g_settings_get_strv (shell, "disabled-extensions");

    return !g_settings_get_boolean (shell, "disable-user-extensions") &&
           g_strv_contains ((const char * const *) enabled, ICONS_UUID) &&
           !g_strv_contains ((const char * const *) disabled, ICONS_UUID);
}

static void
icons_visibility (GSettings *shell)
{
    CcApplication *application = CC_APPLICATION (g_application_get_default ());
    gboolean visible = icons_enabled (shell);

    cc_shell_model_set_panel_visibility (cc_application_get_model (application), "desktop-icons",
                                         visible ? CC_PANEL_VISIBLE : CC_PANEL_HIDDEN);
    g_debug ("Desktop icons panel visible: %s", visible ? "yes" : "no");
}

void
cc_desktop_icons_panel_static_init_func (void)
{
    GSettingsSchemaSource *source = g_settings_schema_source_get_default ();
    g_autoptr(GSettingsSchema) schema = NULL;
    static GSettings *shell;

    schema = source ? g_settings_schema_source_lookup (source, ICONS_SCHEMA, TRUE) : NULL;
    if (schema == NULL) {
        CcApplication *application = CC_APPLICATION (g_application_get_default ());

        cc_shell_model_set_panel_visibility (cc_application_get_model (application), "desktop-icons",
                                             CC_PANEL_HIDDEN);
        return;
    }
    /* Lives as long as Settings. */
    shell = g_settings_new ("org.gnome.shell");
    g_signal_connect (shell, "changed::enabled-extensions", G_CALLBACK (icons_visibility), NULL);
    g_signal_connect (shell, "changed::disabled-extensions", G_CALLBACK (icons_visibility), NULL);
    g_signal_connect (shell, "changed::disable-user-extensions", G_CALLBACK (icons_visibility), NULL);
    icons_visibility (shell);
}

static AdwComboRow *
combo_new (const char *title, const char *subtitle, const char *const *labels)
{
    GtkWidget *row = adw_combo_row_new ();

    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), title);
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    if (subtitle != NULL)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (row), subtitle);
    adw_combo_row_set_model (ADW_COMBO_ROW (row), G_LIST_MODEL (gtk_string_list_new (labels)));
    return ADW_COMBO_ROW (row);
}

static AdwSwitchRow *
switch_new (CcDesktopIconsPanel *self, GtkWidget *group, const char *key, const char *title,
            const char *subtitle, const char *icon)
{
    GtkWidget *row = adw_switch_row_new ();

    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), title);
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    if (subtitle != NULL)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (row), subtitle);
    if (icon != NULL)
        adw_action_row_add_prefix (ADW_ACTION_ROW (row), gtk_image_new_from_icon_name (icon));
    g_object_set_data (G_OBJECT (row), "key", (gpointer) key);
    g_signal_connect_object (row, "notify::active", G_CALLBACK (switch_changed), self, 0);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);
    return ADW_SWITCH_ROW (row);
}

static void
cc_desktop_icons_panel_init (CcDesktopIconsPanel *self)
{
    GSettingsSchemaSource *source = g_settings_schema_source_get_default ();
    g_autoptr(GSettingsSchema) schema = NULL;
    GtkWidget *view, *prefs, *group, *status;
    const char *size_labels[] = { XE_("Small"), XE_("Default"), XE_("Large"), NULL };
    const char *layout_labels[] = { XE_("Aligned to Grid"), XE_("Arranged Automatically"), XE_("Free"), NULL };
    const char *order_labels[] = { XE_("Name"), XE_("Modification Date"), XE_("Type"), XE_("Size"), NULL };

    xe_init ();
    view = adw_toolbar_view_new ();
    adw_toolbar_view_add_top_bar (ADW_TOOLBAR_VIEW (view), adw_header_bar_new ());
    adw_navigation_page_set_child (ADW_NAVIGATION_PAGE (self), view);

    schema = source ? g_settings_schema_source_lookup (source, ICONS_SCHEMA, TRUE) : NULL;
    if (schema == NULL) {
        status = adw_status_page_new ();
        adw_status_page_set_icon_name (ADW_STATUS_PAGE (status), "user-desktop-symbolic");
        adw_status_page_set_title (ADW_STATUS_PAGE (status), XE_("XeeonOS Desktop Icons is not installed"));
        adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), status);
        return;
    }
    self->settings = g_settings_new (ICONS_SCHEMA);
    prefs = adw_preferences_page_new ();
    adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), prefs);

    /* The main switch. */
    group = adw_preferences_group_new ();
    self->show = ADW_SWITCH_ROW (adw_switch_row_new ());
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (self->show), XE_("_Desktop Icons"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (self->show), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (self->show), XE_("Show the files and folders of the Desktop folder"));
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), GTK_WIDGET (self->show));
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    /* Icons. */
    group = self->icons_group = adw_preferences_group_new ();
    adw_preferences_group_set_title (ADW_PREFERENCES_GROUP (group), XE_("Icons"));
    self->size = combo_new (XE_("_Size"), NULL, size_labels);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), GTK_WIDGET (self->size));
    self->layout = combo_new (XE_("_Layout"), XE_("How the icons are placed when you add or move one"), layout_labels);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), GTK_WIDGET (self->layout));
    self->order = combo_new (XE_("Sort _By"), NULL, order_labels);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), GTK_WIDGET (self->order));
    self->stacked = switch_new (self, group, "keep-stacked", XE_("_Group by Type"),
                                XE_("Files of the same type are gathered in a stack"), NULL);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    /* Special icons. */
    group = self->show_group = adw_preferences_group_new ();
    adw_preferences_group_set_title (ADW_PREFERENCES_GROUP (group), XE_("Show on the Desktop"));
    self->home = switch_new (self, group, "show-home", XE_("_Home Folder"), NULL, "user-home-symbolic");
    self->trash = switch_new (self, group, "show-trash", XE_("_Trash"), NULL, "user-trash-symbolic");
    self->volumes = switch_new (self, group, "show-volumes", XE_("Drives and _USB Sticks"),
                                XE_("They appear on the right side when you connect them"),
                                "drive-removable-media-symbolic");
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    sync_from_settings (self);
    g_signal_connect_object (self->settings, "changed", G_CALLBACK (sync_from_settings), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->show, "notify::active", G_CALLBACK (show_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->size, "notify::selected", G_CALLBACK (size_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->layout, "notify::selected", G_CALLBACK (layout_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->order, "notify::selected", G_CALLBACK (order_changed), self, G_CONNECT_SWAPPED);
}
