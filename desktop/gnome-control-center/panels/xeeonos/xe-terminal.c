/*
 * Apps > Default Apps > Terminal (docs/desktop.md, "Default terminal"): the
 * row that patches/0013-default-terminal.patch adds under Photos.
 *
 * The whole desktop opens "a terminal" through xdg-terminal-exec (the
 * proposed Default Terminal Specification): GLib for apps with
 * Terminal=true, "Open in Terminal" in Files (desktop/files-terminal) and
 * on the desktop (desktop/desktop-icons). It reads the preferred terminals
 * from xdg-terminals.list files; XeeonOS ships Ptyxis first
 * (/usr/share/xdg-terminal-exec/gnome-xdg-terminals.list). The row lists
 * the installed terminals (Categories=TerminalEmulator), shows the one that
 * xdg-terminal-exec picks today and writes the choice first in
 * ~/.config/xdg-terminals.list.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <gio/gdesktopappinfo.h>
#include <glib/gi18n-lib.h>

#include "xeeonos.h"

#define LIST_HEADER "# Default terminal, chosen in Settings > Apps > Default Apps"

static gboolean
is_terminal (GAppInfo *info)
{
    const char *categories;
    g_auto(GStrv) parts = NULL;

    if (!G_IS_DESKTOP_APP_INFO (info) || !g_app_info_should_show (info))
        return FALSE;
    categories = g_desktop_app_info_get_categories (G_DESKTOP_APP_INFO (info));
    if (categories == NULL)
        return FALSE;
    parts = g_strsplit (categories, ";", -1);
    return g_strv_contains ((const char *const *) parts, "TerminalEmulator");
}

static int
compare_names (gconstpointer a, gconstpointer b, gpointer data)
{
    return g_utf8_collate (g_app_info_get_display_name (G_APP_INFO ((gpointer) a)),
                           g_app_info_get_display_name (G_APP_INFO ((gpointer) b)));
}

/* The desktop id that xdg-terminal-exec opens today (NULL: none). */
static char *
current_terminal (void)
{
    const char *argv[] = { "xdg-terminal-exec", "--print-id", NULL };
    g_autofree char *out = NULL;
    int status = 0;
    char *colon;

    if (!g_spawn_sync (NULL, (char **) argv, NULL, G_SPAWN_SEARCH_PATH | G_SPAWN_STDERR_TO_DEV_NULL,
                       NULL, NULL, &out, NULL, &status, NULL) ||
        !g_spawn_check_wait_status (status, NULL) || out == NULL)
        return NULL;
    g_strstrip (out);
    /* "<id>:<action>" when the entry opens through one of its actions. */
    colon = strchr (out, ':');
    if (colon != NULL)
        *colon = '\0';
    return *out != '\0' ? g_steal_pointer (&out) : NULL;
}

/* Writes `id` first in ~/.config/xdg-terminals.list; keeps the person's
 * other lines (other terminals, exclusions, ExecArg settings), except the
 * old choice and any exclusion of the new one. */
static void
write_choice (const char *id)
{
    g_autofree char *path = g_build_filename (g_get_user_config_dir (), "xdg-terminals.list", NULL);
    g_autofree char *old = NULL;
    g_autofree char *excluded = g_strconcat ("-", id, NULL);
    g_autoptr(GString) text = g_string_new (LIST_HEADER "\n");
    g_autoptr(GError) error = NULL;

    g_string_append_printf (text, "%s\n", id);
    if (g_file_get_contents (path, &old, NULL, NULL)) {
        g_auto(GStrv) lines = g_strsplit (old, "\n", -1);
        guint i = 0;

        /* Our header and the previous choice under it. */
        if (lines[0] != NULL && g_str_equal (g_strstrip (lines[0]), LIST_HEADER))
            i = lines[1] != NULL ? 2 : 1;
        for (; lines[i] != NULL; i++) {
            const char *line = g_strstrip (lines[i]);
            if (*line == '\0' || g_str_equal (line, id) || g_str_equal (line, excluded))
                continue;
            g_string_append_printf (text, "%s\n", line);
        }
    }
    g_mkdir_with_parents (g_get_user_config_dir (), 0700);
    if (!g_file_set_contents (path, text->str, text->len, &error))
        g_warning ("Default terminal: cannot write %s: %s", path, error->message);
}

static void
on_selected (AdwComboRow *row, GParamSpec *pspec, gpointer data)
{
    GAppInfo *info = adw_combo_row_get_selected_item (row);

    if (info != NULL)
        write_choice (g_app_info_get_id (info));
}

static char *
display_name (GAppInfo *info)
{
    return g_strdup (g_app_info_get_display_name (info));
}

/* The list shows icon, name and a check on the chosen one, as the other
 * rows of the page (cc-default-apps-row.c). */
static void
update_check (GtkListItem *item, AdwComboRow *row)
{
    GtkWidget *box = gtk_list_item_get_child (item);

    if (box != NULL)
        gtk_widget_set_opacity (gtk_widget_get_last_child (box),
                                gtk_list_item_get_position (item) == adw_combo_row_get_selected (row) ? 1.0 : 0.0);
}

static void
on_row_selected_for_item (AdwComboRow *row, GParamSpec *pspec, GtkListItem *item)
{
    update_check (item, row);
}

static void
setup_label (GtkSignalListItemFactory *factory, GtkListItem *item, gpointer data)
{
    GtkWidget *label = gtk_label_new (NULL);

    gtk_label_set_xalign (GTK_LABEL (label), 0.0);
    gtk_label_set_ellipsize (GTK_LABEL (label), PANGO_ELLIPSIZE_END);
    gtk_widget_set_valign (label, GTK_ALIGN_CENTER);
    gtk_list_item_set_child (item, label);
}

static void
bind_label (GtkSignalListItemFactory *factory, GtkListItem *item, gpointer data)
{
    GAppInfo *info = gtk_list_item_get_item (item);

    gtk_label_set_label (GTK_LABEL (gtk_list_item_get_child (item)), g_app_info_get_display_name (info));
}

static void
setup_entry (GtkSignalListItemFactory *factory, GtkListItem *item, gpointer data)
{
    GtkWidget *box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 8);
    GtkWidget *icon = gtk_image_new ();
    GtkWidget *label = gtk_label_new (NULL);
    GtkWidget *check = gtk_image_new_from_icon_name ("object-select-symbolic");

    gtk_image_set_icon_size (GTK_IMAGE (icon), GTK_ICON_SIZE_LARGE);
    gtk_widget_set_valign (icon, GTK_ALIGN_CENTER);
    gtk_widget_add_css_class (icon, "icon-dropshadow");
    gtk_label_set_xalign (GTK_LABEL (label), 0.0);
    gtk_label_set_ellipsize (GTK_LABEL (label), PANGO_ELLIPSIZE_END);
    gtk_widget_set_valign (label, GTK_ALIGN_CENTER);
    gtk_widget_set_hexpand (label, TRUE);
    gtk_box_append (GTK_BOX (box), icon);
    gtk_box_append (GTK_BOX (box), label);
    gtk_box_append (GTK_BOX (box), check);
    gtk_list_item_set_child (item, box);
}

static void
bind_entry (GtkSignalListItemFactory *factory, GtkListItem *item, gpointer data)
{
    AdwComboRow *row = data;
    GAppInfo *info = gtk_list_item_get_item (item);
    GtkWidget *icon = gtk_widget_get_first_child (gtk_list_item_get_child (item));
    GtkWidget *label = gtk_widget_get_next_sibling (icon);
    GIcon *gicon = g_app_info_get_icon (info);

    gtk_label_set_label (GTK_LABEL (label), g_app_info_get_display_name (info));
    if (gicon != NULL)
        gtk_image_set_from_gicon (GTK_IMAGE (icon), gicon);
    else
        gtk_image_clear (GTK_IMAGE (icon));
    update_check (item, row);
    g_signal_connect (row, "notify::selected", G_CALLBACK (on_row_selected_for_item), item);
}

static void
unbind_entry (GtkSignalListItemFactory *factory, GtkListItem *item, gpointer data)
{
    g_signal_handlers_disconnect_by_func (data, on_row_selected_for_item, item);
}

void
xeeonos_default_terminal_add (GtkWidget *photos_row)
{
    GtkWidget *group = gtk_widget_get_ancestor (photos_row, ADW_TYPE_PREFERENCES_GROUP);
    g_autoptr(GListStore) model = g_list_store_new (G_TYPE_APP_INFO);
    g_autolist(GAppInfo) apps = g_app_info_get_all ();
    g_autofree char *current = NULL;
    g_autoptr(GtkListItemFactory) factory = gtk_signal_list_item_factory_new ();
    g_autoptr(GtkListItemFactory) list_factory = gtk_signal_list_item_factory_new ();
    g_autoptr(GtkExpression) name = NULL;
    g_autofree char *program = g_find_program_in_path ("xdg-terminal-exec");
    AdwComboRow *row;
    guint selected = GTK_INVALID_LIST_POSITION;

    /* Without xdg-terminal-exec the choice would change nothing. */
    if (group == NULL || program == NULL)
        return;

    for (GList *l = apps; l != NULL; l = l->next)
        if (is_terminal (l->data))
            g_list_store_insert_sorted (model, l->data, compare_names, NULL);
    if (g_list_model_get_n_items (G_LIST_MODEL (model)) == 0)
        return;

    current = current_terminal ();
    for (guint i = 0; current != NULL && i < g_list_model_get_n_items (G_LIST_MODEL (model)); i++) {
        g_autoptr(GAppInfo) info = g_list_model_get_item (G_LIST_MODEL (model), i);
        if (g_strcmp0 (g_app_info_get_id (info), current) == 0)
            selected = i;
    }

    row = ADW_COMBO_ROW (adw_combo_row_new ());
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_ ("_Terminal"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    gtk_widget_set_name (GTK_WIDGET (row), "xeeonos-terminal-row");

    g_signal_connect (factory, "setup", G_CALLBACK (setup_label), NULL);
    g_signal_connect (factory, "bind", G_CALLBACK (bind_label), NULL);
    g_signal_connect (list_factory, "setup", G_CALLBACK (setup_entry), NULL);
    g_signal_connect (list_factory, "bind", G_CALLBACK (bind_entry), row);
    g_signal_connect (list_factory, "unbind", G_CALLBACK (unbind_entry), row);
    adw_combo_row_set_factory (row, factory);
    adw_combo_row_set_list_factory (row, list_factory);
    name = gtk_cclosure_expression_new (G_TYPE_STRING, NULL, 0, NULL, G_CALLBACK (display_name), NULL, NULL);
    adw_combo_row_set_expression (row, name);
    adw_combo_row_set_model (row, G_LIST_MODEL (model));
    /* A terminal that is not installed any more (or none chosen yet and
     * no Ptyxis): show the first one, write nothing until a choice. */
    adw_combo_row_set_selected (row, selected != GTK_INVALID_LIST_POSITION ? selected : 0);
    g_signal_connect (row, "notify::selected", G_CALLBACK (on_selected), NULL);

    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), GTK_WIDGET (row));
}
