/*
 * Appearance > Glass Effect (docs/desktop.md, "Glass"): the row in GNOME's
 * Appearance panel (patches/0006-glass-effect-row.patch) and its page.
 *
 * The page only writes GSettings (io.github.xeeonos.desktop): XeeonOS Shell
 * reads them, draws the glass and tells the windows of apps designed for
 * GNOME whether their sidebar may be glass (~/.config/xeeonos/glass). The
 * list of those apps comes from ~/.config/xeeonos/glass/seen, where the
 * glass module of the apps writes the id of every app that showed a sidebar.
 * With High Contrast on (Accessibility) the Shell turns all glass off; the
 * page says so.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <gio/gdesktopappinfo.h>
#include <glib/gi18n-lib.h>

#include "cc-list-row.h"
#include "xeeonos.h"

#define GLASS_SCHEMA "io.github.xeeonos.desktop"
#define A11Y_SCHEMA "org.gnome.desktop.a11y.interface"
#define EXCLUDED_KEY "glass-excluded-apps"

typedef struct {
    GSettings *settings;
    GSettings *a11y;
    GFileMonitor *monitor;
    AdwPreferencesGroup *master;
    AdwPreferencesGroup *apps;
    GPtrArray *app_rows;
} GlassPage;

static void
glass_page_free (gpointer data)
{
    GlassPage *page = data;

    if (page->monitor != NULL) {
        g_signal_handlers_disconnect_by_data (page->monitor, page);
        g_file_monitor_cancel (page->monitor);
    }
    g_signal_handlers_disconnect_by_data (page->settings, page);
    g_signal_handlers_disconnect_by_data (page->a11y, page);
    g_clear_object (&page->monitor);
    g_clear_object (&page->settings);
    g_clear_object (&page->a11y);
    g_clear_pointer (&page->app_rows, g_ptr_array_unref);
    g_free (page);
}

static gboolean
glass_available (void)
{
    g_autoptr(GSettingsSchema) schema =
        g_settings_schema_source_lookup (g_settings_schema_source_get_default (), GLASS_SCHEMA, TRUE);

    return schema != NULL;
}

static char *
seen_dir (void)
{
    return g_build_filename (g_get_user_config_dir (), "xeeonos", "glass", "seen", NULL);
}

/* ---- the apps designed for GNOME ---- */

static void
app_toggled (AdwSwitchRow *row, GParamSpec *pspec, GlassPage *page)
{
    const char *id = g_object_get_data (G_OBJECT (row), "xe-app-id");
    g_auto(GStrv) excluded = g_settings_get_strv (page->settings, EXCLUDED_KEY);
    g_autoptr(GStrvBuilder) builder = g_strv_builder_new ();
    g_auto(GStrv) result = NULL;
    gboolean on = adw_switch_row_get_active (row);

    for (guint i = 0; excluded[i] != NULL; i++)
        if (g_strcmp0 (excluded[i], id) != 0)
            g_strv_builder_add (builder, excluded[i]);
    if (!on)
        g_strv_builder_add (builder, id);
    result = g_strv_builder_end (builder);
    g_settings_set_strv (page->settings, EXCLUDED_KEY, (const char *const *) result);
}

static void
apps_sync (GlassPage *page)
{
    g_auto(GStrv) excluded = g_settings_get_strv (page->settings, EXCLUDED_KEY);

    for (guint i = 0; i < page->app_rows->len; i++) {
        AdwSwitchRow *row = g_ptr_array_index (page->app_rows, i);
        const char *id = g_object_get_data (G_OBJECT (row), "xe-app-id");
        gboolean on = !g_strv_contains ((const char *const *) excluded, id);

        g_signal_handlers_block_by_func (row, app_toggled, page);
        adw_switch_row_set_active (row, on);
        g_signal_handlers_unblock_by_func (row, app_toggled, page);
    }
}

typedef struct {
    char *id;
    char *name;
    GIcon *icon;
    gboolean flatpak;
} SeenApp;

static void
seen_app_free (gpointer data)
{
    SeenApp *app = data;

    g_free (app->id);
    g_free (app->name);
    g_clear_object (&app->icon);
    g_free (app);
}

static int
seen_app_compare (gconstpointer a, gconstpointer b)
{
    const SeenApp *x = *(SeenApp *const *) a, *y = *(SeenApp *const *) b;

    return g_utf8_collate (x->name, y->name);
}

/* Every app id in seen/, with the name and icon of its launcher. */
static GPtrArray *
seen_apps (void)
{
    g_autofree char *path = seen_dir ();
    g_autoptr(GDir) dir = g_dir_open (path, 0, NULL);
    GPtrArray *apps = g_ptr_array_new_with_free_func (seen_app_free);
    const char *id;

    while (dir != NULL && (id = g_dir_read_name (dir)) != NULL) {
        g_autofree char *desktop = g_strconcat (id, ".desktop", NULL);
        g_autoptr(GDesktopAppInfo) info = g_desktop_app_info_new (desktop);
        SeenApp *app;

        if (!g_application_id_is_valid (id))
            continue;
        app = g_new0 (SeenApp, 1);
        app->id = g_strdup (id);
        if (info != NULL) {
            GIcon *icon = g_app_info_get_icon (G_APP_INFO (info));
            app->name = g_strdup (g_app_info_get_display_name (G_APP_INFO (info)));
            app->icon = icon ? g_object_ref (icon) : NULL;
            app->flatpak = g_desktop_app_info_has_key (info, "X-Flatpak");
        } else {
            /* Removed, or an app without a launcher: its id. */
            app->name = g_strdup (id);
        }
        if (app->icon == NULL)
            app->icon = g_themed_icon_new ("application-x-executable");
        g_ptr_array_add (apps, app);
    }
    g_ptr_array_sort (apps, seen_app_compare);
    return apps;
}

static void
apps_reload (GlassPage *page)
{
    g_autoptr(GPtrArray) apps = seen_apps ();

    xe_clear_group (page->apps);
    g_ptr_array_set_size (page->app_rows, 0);
    if (apps->len == 0) {
        GtkWidget *row = adw_action_row_new ();

        adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_C ("apps", "None yet"));
        gtk_widget_add_css_class (row, "dimmed");
        adw_preferences_group_add (page->apps, row);
        return;
    }
    for (guint i = 0; i < apps->len; i++) {
        SeenApp *app = g_ptr_array_index (apps, i);
        GtkWidget *row = adw_switch_row_new ();
        GtkWidget *image = gtk_image_new_from_gicon (app->icon);

        adw_preferences_row_set_use_markup (ADW_PREFERENCES_ROW (row), FALSE);
        adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), app->name);
        gtk_image_set_icon_size (GTK_IMAGE (image), GTK_ICON_SIZE_LARGE);
        gtk_widget_add_css_class (image, "lowres-icon");
        adw_action_row_add_prefix (ADW_ACTION_ROW (row), image);
        if (app->flatpak)
            adw_action_row_set_subtitle (ADW_ACTION_ROW (row), "Flatpak");
        g_object_set_data_full (G_OBJECT (row), "xe-app-id", g_strdup (app->id), g_free);
        g_ptr_array_add (page->app_rows, row);
        adw_preferences_group_add (page->apps, row);
    }
    apps_sync (page);
    for (guint i = 0; i < page->app_rows->len; i++)
        g_signal_connect (g_ptr_array_index (page->app_rows, i), "notify::active", G_CALLBACK (app_toggled), page);
}

static void
seen_changed (GFileMonitor *monitor, GFile *file, GFile *other, GFileMonitorEvent event, GlassPage *page)
{
    if (event == G_FILE_MONITOR_EVENT_CREATED || event == G_FILE_MONITOR_EVENT_DELETED ||
        event == G_FILE_MONITOR_EVENT_MOVED_IN || event == G_FILE_MONITOR_EVENT_MOVED_OUT)
        apps_reload (page);
}

/* ---- the page ---- */

static void
high_contrast_changed (GlassPage *page)
{
    adw_preferences_group_set_description (page->master,
                                           g_settings_get_boolean (page->a11y, "high-contrast")
                                               ? XE_("Off while High Contrast is on (Accessibility)")
                                               : NULL);
}

/* The list matters only while glass and glass on sidebars are on. */
static void
apps_sensitive (GlassPage *page)
{
    gtk_widget_set_sensitive (GTK_WIDGET (page->apps), g_settings_get_boolean (page->settings, "glass") &&
                                                           g_settings_get_boolean (page->settings, "glass-sidebars"));
}

static GtkWidget *
part_row (GlassPage *page, AdwPreferencesGroup *group, const char *key, const char *title, const char *subtitle)
{
    GtkWidget *row = adw_switch_row_new ();

    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), title);
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    if (subtitle != NULL)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (row), subtitle);
    g_settings_bind (page->settings, key, row, "active", G_SETTINGS_BIND_DEFAULT);
    adw_preferences_group_add (group, row);
    return row;
}

static AdwNavigationPage *
glass_page_new (void)
{
    AdwPreferencesPage *prefs;
    AdwNavigationPage *nav = xe_page_new (XE_("Glass Effect"), "xeeonos-glass", &prefs);
    GlassPage *page = g_new0 (GlassPage, 1);
    AdwPreferencesGroup *where;
    GtkWidget *master;
    g_autofree char *path = seen_dir ();
    g_autoptr(GFile) dir = NULL;

    g_object_set_data_full (G_OBJECT (nav), "xe-glass", page, glass_page_free);
    page->settings = g_settings_new (GLASS_SCHEMA);
    page->a11y = g_settings_new (A11Y_SCHEMA);
    page->app_rows = g_ptr_array_new ();

    page->master = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    master = part_row (page, page->master, "glass", XE_("_Glass Effect"),
                       XE_("Blurred background behind the parts chosen below"));
    adw_preferences_page_add (prefs, page->master);
    g_signal_connect_swapped (page->a11y, "changed::high-contrast", G_CALLBACK (high_contrast_changed), page);
    high_contrast_changed (page);

    where = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    /* TRANSLATORS: title of the group of the parts of the desktop that can be glass. */
    adw_preferences_group_set_title (where, XE_("Where"));
    part_row (page, where, "glass-top-bar", XE_("_Top Bar"), XE_("Over the background, when no window touches it"));
    part_row (page, where, "glass-dock", XE_("_Dock"), NULL);
    part_row (page, where, "glass-menus", XE_("_Menus"), XE_("Quick settings, calendar and the menus of the top bar"));
    part_row (page, where, "glass-overview", XE_("_Overview and App Grid"), NULL);
    part_row (page, where, "glass-sidebars", XE_("Window _Sidebars"), XE_("Only in apps designed for GNOME"));
    g_object_bind_property (master, "active", where, "sensitive", G_BINDING_SYNC_CREATE);
    adw_preferences_page_add (prefs, where);

    page->apps = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (page->apps, XE_("Apps Designed for GNOME"));
    adw_preferences_group_set_description (page->apps,
                                           XE_("Apps with a sidebar appear here the first time they show it. "
                                               "Turn an app off if its sidebar looks wrong."));
    adw_preferences_page_add (prefs, page->apps);
    g_signal_connect_swapped (page->settings, "changed::glass", G_CALLBACK (apps_sensitive), page);
    g_signal_connect_swapped (page->settings, "changed::glass-sidebars", G_CALLBACK (apps_sensitive), page);
    apps_sensitive (page);
    g_signal_connect_swapped (page->settings, "changed::" EXCLUDED_KEY, G_CALLBACK (apps_sync), page);
    apps_reload (page);

    g_mkdir_with_parents (path, 0755);
    dir = g_file_new_for_path (path);
    page->monitor = g_file_monitor_directory (dir, G_FILE_MONITOR_WATCH_MOVES, NULL, NULL);
    if (page->monitor != NULL)
        g_signal_connect (page->monitor, "changed", G_CALLBACK (seen_changed), page);
    return nav;
}

/* ---- the row in Appearance ---- */

static void
row_update (GtkWidget *row)
{
    GSettings *settings = g_object_get_data (G_OBJECT (row), "xe-settings");
    GSettings *a11y = g_object_get_data (G_OBJECT (row), "xe-a11y");
    const char *state;

    if (!g_settings_get_boolean (settings, "glass"))
        state = XE_C ("glass", "Off");
    else if (g_settings_get_boolean (a11y, "high-contrast"))
        /* TRANSLATORS: the glass effect is on, but High Contrast turns it off. */
        state = XE_("Off: High Contrast");
    else
        state = XE_C ("glass", "On");
    g_object_set (row, "secondary-label", state, NULL);
}

void
xeeonos_background_panel_extend (CcPanel *panel)
{
    AdwPreferencesPage *prefs = xe_find_prefs (GTK_WIDGET (panel));
    AdwPreferencesGroup *group;
    GtkWidget *row;
    GSettings *settings, *a11y;

    xe_init ();
    if (prefs == NULL) {
        g_warning ("XeeonOS: no preferences page in the Appearance panel");
        return;
    }
    if (!glass_available ()) {
        g_warning ("XeeonOS: schema %s missing, no Glass Effect row", GLASS_SCHEMA);
        return;
    }
    cc_panel_add_subpage (panel, "xeeonos-glass", glass_page_new ());

    row = xe_link_row (XE_("_Glass Effect"), XE_("Blur behind the top bar, dock, menus and sidebars"), NULL,
                       "xeeonos-glass");
    settings = g_settings_new (GLASS_SCHEMA);
    a11y = g_settings_new (A11Y_SCHEMA);
    g_object_set_data_full (G_OBJECT (row), "xe-settings", settings, g_object_unref);
    g_object_set_data_full (G_OBJECT (row), "xe-a11y", a11y, g_object_unref);
    g_signal_connect_object (settings, "changed::glass", G_CALLBACK (row_update), row, G_CONNECT_SWAPPED);
    g_signal_connect_object (a11y, "changed::high-contrast", G_CALLBACK (row_update), row, G_CONNECT_SWAPPED);
    row_update (row);

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_add (group, row);
    /* After Style and Accent Color, before Background. */
    adw_preferences_page_insert (prefs, group, 2);
}
