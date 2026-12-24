/*
 * Dock: the settings of XeeonOS Dock (desktop/dock), a panel of its own
 * after Appearance. Size, position, when it hides (when a window covers
 * it, always or never), the dots of open apps and the trash; the rest of the
 * dock's behaviour is fixed (docs/desktop.md).
 *
 * It writes the dock's own GSettings (org.gnome.shell.extensions.xeeonos-
 * dock), which the dock follows at once. No password needed: they are the
 * user's own settings.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "shell/cc-application.h"
#include "shell/cc-shell-model.h"
#include "xeeonos.h"

#define DOCK_UUID "xeeonos-dock@xeeonos.github.io"
#define DOCK_SCHEMA "org.gnome.shell.extensions.xeeonos-dock"
#define MIN_SIZE 24
#define MAX_SIZE 64

/* When the dock hides, the choices of the Hide row in this order. */
enum {
    HIDE_COVERED, /* when a window covers it (intellihide), the default */
    HIDE_ALWAYS,  /* always, shown at the screen edge */
    HIDE_NEVER,   /* always visible */
};

#define CC_TYPE_DOCK_PANEL (cc_dock_panel_get_type ())
G_DECLARE_FINAL_TYPE (CcDockPanel, cc_dock_panel, CC, DOCK_PANEL, CcPanel)

struct _CcDockPanel {
    CcPanel parent_instance;

    GSettings *settings;
    GtkWidget *preview;
    GtkWidget *size;
    AdwToggleGroup *position;
    AdwComboRow *hiding;
    AdwSwitchRow *indicators;
    AdwSwitchRow *trash;
    gboolean loading;
};

CC_PANEL_REGISTER (CcDockPanel, cc_dock_panel)

/* ---- preview: the screen, the dock on it ---- */

static void
rounded (cairo_t *cr, double x, double y, double w, double h, double r)
{
    cairo_new_sub_path (cr);
    cairo_arc (cr, x + w - r, y + r, r, -G_PI / 2, 0);
    cairo_arc (cr, x + w - r, y + h - r, r, 0, G_PI / 2);
    cairo_arc (cr, x + r, y + h - r, r, G_PI / 2, G_PI);
    cairo_arc (cr, x + r, y + r, r, G_PI, 3 * G_PI / 2);
    cairo_close_path (cr);
}

static void
draw_preview (GtkDrawingArea *area, cairo_t *cr, int width, int height, gpointer data)
{
    CcDockPanel *self = data;
    g_autofree char *position = NULL;
    double sw, sh, sx, sy, icon, pad, len, thick, dx, dy;
    gboolean vertical, dots;
    int n = 6, size;
    GdkRGBA fg;

    if (self->settings == NULL)
        return;
    position = g_settings_get_string (self->settings, "dock-position");
    size = g_settings_get_int (self->settings, "dash-max-icon-size");
    dots = g_settings_get_boolean (self->settings, "running-indicators");
    gtk_widget_get_color (GTK_WIDGET (area), &fg);

    /* The screen, 16:10, centred. */
    sh = height - 8;
    sw = sh * 1.6;
    if (sw > width - 8) {
        sw = width - 8;
        sh = sw / 1.6;
    }
    sx = (width - sw) / 2;
    sy = (height - sh) / 2;
    rounded (cr, sx, sy, sw, sh, 10);
    cairo_set_source_rgba (cr, 0.36, 0.42, 0.52, 1);
    cairo_fill_preserve (cr);
    cairo_set_source_rgba (cr, fg.red, fg.green, fg.blue, 0.15);
    cairo_set_line_width (cr, 1);
    cairo_stroke (cr);

    /* The dock: icons scaled like on a 1080 px tall screen. */
    icon = sh * size / 1080.0 * 1.6;
    pad = icon * 0.25;
    vertical = g_strcmp0 (position, "LEFT") == 0 || g_strcmp0 (position, "RIGHT") == 0;
    len = n * icon + (n + 1) * pad;
    thick = icon + 2 * pad;
    if (vertical) {
        dx = g_strcmp0 (position, "LEFT") == 0 ? sx + 6 : sx + sw - 6 - thick;
        dy = sy + (sh - len) / 2;
        rounded (cr, dx, dy, thick, len, pad * 1.5);
    } else {
        dx = sx + (sw - len) / 2;
        dy = sy + sh - 6 - thick;
        rounded (cr, dx, dy, len, thick, pad * 1.5);
    }
    cairo_set_source_rgba (cr, 0.12, 0.12, 0.14, 0.75);
    cairo_fill (cr);
    for (int i = 0; i < n; i++) {
        double ix = vertical ? dx + pad : dx + pad + i * (icon + pad);
        double iy = vertical ? dy + pad + i * (icon + pad) : dy + pad;
        rounded (cr, ix, iy, icon, icon, icon * 0.22);
        cairo_set_source_rgba (cr, 0.92, 0.92, 0.94, 0.9);
        cairo_fill (cr);
        if (dots && i < 3) {
            double r = MAX (1.2, icon * 0.06);
            if (vertical)
                cairo_arc (cr, g_strcmp0 (position, "LEFT") == 0 ? dx + pad * 0.45 : dx + thick - pad * 0.45,
                           iy + icon / 2, r, 0, 2 * G_PI);
            else
                cairo_arc (cr, ix + icon / 2, dy + thick - pad * 0.45, r, 0, 2 * G_PI);
            cairo_set_source_rgba (cr, 1, 1, 1, 0.95);
            cairo_fill (cr);
        }
    }
}

/* ---- settings ---- */

static void
sync_from_settings (CcDockPanel *self)
{
    g_autofree char *position = g_settings_get_string (self->settings, "dock-position");

    self->loading = TRUE;
    gtk_range_set_value (GTK_RANGE (self->size), g_settings_get_int (self->settings, "dash-max-icon-size"));
    adw_toggle_group_set_active_name (self->position,
                                      g_strcmp0 (position, "LEFT") == 0    ? "LEFT"
                                      : g_strcmp0 (position, "RIGHT") == 0 ? "RIGHT"
                                                                           : "BOTTOM");
    adw_combo_row_set_selected (self->hiding,
                                g_settings_get_boolean (self->settings, "dock-fixed")      ? HIDE_NEVER
                                : g_settings_get_boolean (self->settings, "intellihide") ? HIDE_COVERED
                                : g_settings_get_boolean (self->settings, "autohide")    ? HIDE_ALWAYS
                                                                                         : HIDE_NEVER);
    adw_switch_row_set_active (self->indicators, g_settings_get_boolean (self->settings, "running-indicators"));
    adw_switch_row_set_active (self->trash, g_settings_get_boolean (self->settings, "show-trash"));
    self->loading = FALSE;
    gtk_widget_queue_draw (self->preview);
}

static void
size_changed (CcDockPanel *self)
{
    int size = (int) gtk_range_get_value (GTK_RANGE (self->size));

    /* Even sizes: icons look sharper. */
    size -= size % 2;
    if (!self->loading && g_settings_get_int (self->settings, "dash-max-icon-size") != size)
        g_settings_set_int (self->settings, "dash-max-icon-size", size);
    gtk_widget_queue_draw (self->preview);
}

static void
position_changed (CcDockPanel *self)
{
    const char *name = adw_toggle_group_get_active_name (self->position);

    if (!self->loading && name != NULL)
        g_settings_set_string (self->settings, "dock-position", name);
}

static void
hiding_changed (CcDockPanel *self)
{
    guint choice = adw_combo_row_get_selected (self->hiding);
    gboolean hides = choice == HIDE_COVERED || choice == HIDE_ALWAYS;

    if (self->loading || choice == GTK_INVALID_LIST_POSITION)
        return;
    /* Both hiding choices show the dock when the pointer pushes against the
     * screen edge where it is (autohide); the default one hides it only
     * while a window covers it (intellihide). */
    g_settings_set_boolean (self->settings, "dock-fixed", !hides);
    g_settings_set_boolean (self->settings, "autohide", hides);
    g_settings_set_boolean (self->settings, "intellihide", choice == HIDE_COVERED);
}

static void
indicators_changed (CcDockPanel *self)
{
    if (!self->loading)
        g_settings_set_boolean (self->settings, "running-indicators", adw_switch_row_get_active (self->indicators));
}

static void
trash_changed (CcDockPanel *self)
{
    if (!self->loading)
        g_settings_set_boolean (self->settings, "show-trash", adw_switch_row_get_active (self->trash));
}

/* ---- the panel ---- */

static void
cc_dock_panel_dispose (GObject *object)
{
    CcDockPanel *self = CC_DOCK_PANEL (object);

    g_clear_object (&self->settings);
    G_OBJECT_CLASS (cc_dock_panel_parent_class)->dispose (object);
}

static void
cc_dock_panel_class_init (CcDockPanelClass *klass)
{
    G_OBJECT_CLASS (klass)->dispose = cc_dock_panel_dispose;
}

/* ---- the Dock row exists only while the dock is on ----
 *
 * Turning XeeonOS Dock off (Extensions app, gnome-extensions, "turn off all
 * extensions") hides the Dock row at once, and turning it back on shows it
 * again, like GNOME hides Mobile Network without a modem. GNOME Shell runs
 * an extension when it is in enabled-extensions, not in disabled-extensions,
 * and disable-user-extensions is off. */

static gboolean
dock_enabled (GSettings *shell)
{
    g_auto(GStrv) enabled = g_settings_get_strv (shell, "enabled-extensions");
    g_auto(GStrv) disabled = g_settings_get_strv (shell, "disabled-extensions");

    return !g_settings_get_boolean (shell, "disable-user-extensions") &&
           g_strv_contains ((const char * const *) enabled, DOCK_UUID) &&
           !g_strv_contains ((const char * const *) disabled, DOCK_UUID);
}

static void
dock_visibility (GSettings *shell)
{
    CcApplication *application = CC_APPLICATION (g_application_get_default ());
    gboolean visible = dock_enabled (shell);

    cc_shell_model_set_panel_visibility (cc_application_get_model (application), "dock",
                                         visible ? CC_PANEL_VISIBLE : CC_PANEL_HIDDEN);
    g_debug ("Dock panel visible: %s", visible ? "yes" : "no");
}

void
cc_dock_panel_static_init_func (void)
{
    GSettingsSchemaSource *source = g_settings_schema_source_get_default ();
    g_autoptr(GSettingsSchema) schema = NULL;
    static GSettings *shell;

    schema = source ? g_settings_schema_source_lookup (source, DOCK_SCHEMA, TRUE) : NULL;
    if (schema == NULL) {
        CcApplication *application = CC_APPLICATION (g_application_get_default ());

        cc_shell_model_set_panel_visibility (cc_application_get_model (application), "dock",
                                             CC_PANEL_HIDDEN);
        return;
    }
    /* Lives as long as Settings. */
    shell = g_settings_new ("org.gnome.shell");
    g_signal_connect (shell, "changed::enabled-extensions", G_CALLBACK (dock_visibility), NULL);
    g_signal_connect (shell, "changed::disabled-extensions", G_CALLBACK (dock_visibility), NULL);
    g_signal_connect (shell, "changed::disable-user-extensions", G_CALLBACK (dock_visibility), NULL);
    dock_visibility (shell);
}

static AdwToggle *
toggle_new (const char *name, const char *label)
{
    AdwToggle *toggle = adw_toggle_new ();

    adw_toggle_set_name (toggle, name);
    adw_toggle_set_label (toggle, label);
    adw_toggle_set_use_underline (toggle, TRUE);
    return toggle;
}

static void
cc_dock_panel_init (CcDockPanel *self)
{
    GSettingsSchemaSource *source = g_settings_schema_source_get_default ();
    g_autoptr(GSettingsSchema) schema = NULL;
    GtkWidget *view, *prefs, *group, *row, *box, *labels, *label, *status;
    GtkWidget *toggles;

    xe_init ();
    view = adw_toolbar_view_new ();
    adw_toolbar_view_add_top_bar (ADW_TOOLBAR_VIEW (view), adw_header_bar_new ());
    adw_navigation_page_set_child (ADW_NAVIGATION_PAGE (self), view);

    schema = source ? g_settings_schema_source_lookup (source, DOCK_SCHEMA, TRUE) : NULL;
    if (schema == NULL) {
        status = adw_status_page_new ();
        adw_status_page_set_icon_name (ADW_STATUS_PAGE (status), "xeeonos-dock-symbolic");
        adw_status_page_set_title (ADW_STATUS_PAGE (status), XE_("XeeonOS Dock is not installed"));
        adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), status);
        return;
    }
    self->settings = g_settings_new (DOCK_SCHEMA);
    prefs = adw_preferences_page_new ();
    adw_toolbar_view_set_content (ADW_TOOLBAR_VIEW (view), prefs);

    /* Preview. */
    group = adw_preferences_group_new ();
    self->preview = gtk_drawing_area_new ();
    gtk_drawing_area_set_content_height (GTK_DRAWING_AREA (self->preview), 180);
    gtk_drawing_area_set_draw_func (GTK_DRAWING_AREA (self->preview), draw_preview, self, NULL);
    gtk_widget_set_margin_bottom (self->preview, 6);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), self->preview);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    /* Size. */
    group = adw_preferences_group_new ();
    row = adw_preferences_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Size"));
    box = gtk_box_new (GTK_ORIENTATION_VERTICAL, 6);
    gtk_widget_set_margin_top (box, 12);
    gtk_widget_set_margin_bottom (box, 12);
    gtk_widget_set_margin_start (box, 12);
    gtk_widget_set_margin_end (box, 12);
    label = gtk_label_new (XE_("Size"));
    gtk_label_set_xalign (GTK_LABEL (label), 0);
    gtk_box_append (GTK_BOX (box), label);
    self->size = gtk_scale_new_with_range (GTK_ORIENTATION_HORIZONTAL, MIN_SIZE, MAX_SIZE, 2);
    gtk_scale_set_draw_value (GTK_SCALE (self->size), FALSE);
    gtk_accessible_update_property (GTK_ACCESSIBLE (self->size), GTK_ACCESSIBLE_PROPERTY_LABEL, XE_("Size"), -1);
    gtk_box_append (GTK_BOX (box), self->size);
    labels = gtk_center_box_new ();
    label = gtk_label_new (XE_("Small"));
    gtk_widget_add_css_class (label, "caption");
    gtk_widget_add_css_class (label, "dimmed");
    gtk_center_box_set_start_widget (GTK_CENTER_BOX (labels), label);
    label = gtk_label_new (XE_("Large"));
    gtk_widget_add_css_class (label, "caption");
    gtk_widget_add_css_class (label, "dimmed");
    gtk_center_box_set_end_widget (GTK_CENTER_BOX (labels), label);
    gtk_box_append (GTK_BOX (box), labels);
    gtk_list_box_row_set_child (GTK_LIST_BOX_ROW (row), box);
    gtk_list_box_row_set_activatable (GTK_LIST_BOX_ROW (row), FALSE);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    /* Position, hiding, dots. */
    group = adw_preferences_group_new ();
    row = adw_action_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Position on Screen"));
    toggles = adw_toggle_group_new ();
    gtk_widget_set_valign (toggles, GTK_ALIGN_CENTER);
    self->position = ADW_TOGGLE_GROUP (toggles);
    adw_toggle_group_add (self->position, toggle_new ("LEFT", XE_("_Left")));
    adw_toggle_group_add (self->position, toggle_new ("BOTTOM", XE_("_Bottom")));
    adw_toggle_group_add (self->position, toggle_new ("RIGHT", XE_("_Right")));
    adw_action_row_add_suffix (ADW_ACTION_ROW (row), toggles);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);

    row = adw_combo_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("_Hide the Dock"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("When hidden, it comes back when the pointer reaches it at the screen edge."));
    {
        /* In the order of HIDE_COVERED, HIDE_ALWAYS, HIDE_NEVER. */
        const char *choices[] = {
            XE_("When a Window Covers It"),
            XE_("Always"),
            XE_("Never"),
            NULL,
        };
        g_autoptr(GtkStringList) list = gtk_string_list_new (choices);

        adw_combo_row_set_model (ADW_COMBO_ROW (row), G_LIST_MODEL (list));
    }
    self->hiding = ADW_COMBO_ROW (row);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);

    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Show _Indicators for Open Apps"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("A dot under the apps that are running."));
    self->indicators = ADW_SWITCH_ROW (row);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);

    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Show the _Trash"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    self->trash = ADW_SWITCH_ROW (row);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), row);
    adw_preferences_page_add (ADW_PREFERENCES_PAGE (prefs), ADW_PREFERENCES_GROUP (group));

    sync_from_settings (self);
    g_signal_connect_object (self->settings, "changed", G_CALLBACK (sync_from_settings), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->size, "value-changed", G_CALLBACK (size_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->position, "notify::active-name", G_CALLBACK (position_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->hiding, "notify::selected", G_CALLBACK (hiding_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->indicators, "notify::active", G_CALLBACK (indicators_changed), self, G_CONNECT_SWAPPED);
    g_signal_connect_object (self->trash, "notify::active", G_CALLBACK (trash_changed), self, G_CONNECT_SWAPPED);
}
