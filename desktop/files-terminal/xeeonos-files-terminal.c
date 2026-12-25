/*
 * "Open in Terminal" in the right-click menu of Files (Nautilus), on a
 * folder and on the empty background of a folder (docs/desktop.md,
 * "Default terminal"). It opens the default terminal, the one chosen in
 * Settings > Apps > Default Apps, through xdg-terminal-exec.
 *
 * Hidden when the default terminal already has an item of its own in Files:
 * GNOME Console (Files' built-in "Open in Console") and GNOME Terminal with
 * its Files extension. Hidden on places that are not folders on disk
 * (Trash, Recent, Starred, network places without a local path).
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <string.h>

#include <gio/gio.h>
#include <glib/gi18n.h>
#include <nautilus-extension.h>

/* The texts are translated with the XeeonOS pages of Settings
 * (desktop/gnome-control-center/po). */
#define XE_DOMAIN "xeeonos-settings"
#define XE_(s) g_dgettext (XE_DOMAIN, s)

#ifndef EXTENSION_DIR
#define EXTENSION_DIR "/usr/lib/nautilus/extensions-4"
#endif

/* Terminals that bring their own item into Files. */
static const struct {
    const char *id;
    const char *needs; /* the item exists only with this file (NULL: always) */
} own_item[] = {
    { "org.gnome.Console.desktop", NULL },
    { "org.gnome.Terminal.desktop", EXTENSION_DIR "/libterminal-nautilus.so" },
};

#define XE_TYPE_FILES_TERMINAL (xe_files_terminal_get_type ())
G_DECLARE_FINAL_TYPE (XeFilesTerminal, xe_files_terminal, XE, FILES_TERMINAL, GObject)

struct _XeFilesTerminal {
    GObject parent_instance;
};

static void menu_provider_iface_init (NautilusMenuProviderInterface *iface);

G_DEFINE_DYNAMIC_TYPE_EXTENDED (XeFilesTerminal, xe_files_terminal, G_TYPE_OBJECT, G_TYPE_FLAG_FINAL,
                                G_IMPLEMENT_INTERFACE_DYNAMIC (NAUTILUS_TYPE_MENU_PROVIDER, menu_provider_iface_init))

/* Should our item show? Asked each time a menu opens, so a choice made in
 * Settings counts at once. */
static gboolean
wanted (void)
{
    const char *argv[] = { "xdg-terminal-exec", "--print-id", NULL };
    g_autofree char *out = NULL;
    int status = 0;
    char *colon;

    if (!g_spawn_sync (NULL, (char **) argv, NULL, G_SPAWN_SEARCH_PATH | G_SPAWN_STDERR_TO_DEV_NULL,
                       NULL, NULL, &out, NULL, &status, NULL) ||
        !g_spawn_check_wait_status (status, NULL) || out == NULL)
        return FALSE; /* no xdg-terminal-exec, or no terminal installed */
    g_strstrip (out);
    colon = strchr (out, ':');
    if (colon != NULL)
        *colon = '\0';
    if (*out == '\0')
        return FALSE;
    for (gsize i = 0; i < G_N_ELEMENTS (own_item); i++)
        if (g_str_equal (out, own_item[i].id) &&
            (own_item[i].needs == NULL || g_file_test (own_item[i].needs, G_FILE_TEST_EXISTS)))
            return FALSE;
    return TRUE;
}

static void
open_terminal (NautilusMenuItem *item, gpointer data)
{
    const char *dir = g_object_get_data (G_OBJECT (item), "xeeonos-dir");
    g_autofree char *arg = g_strconcat ("--dir=", dir, NULL);
    const char *argv[] = { "xdg-terminal-exec", arg, NULL };
    g_autoptr(GError) error = NULL;

    if (!g_spawn_async (dir, (char **) argv, NULL, G_SPAWN_SEARCH_PATH, NULL, NULL, NULL, &error))
        g_warning ("Open in Terminal: %s", error->message);
}

/* The item for a folder (NULL when it is not a folder on disk). */
static GList *
item_for (NautilusFileInfo *folder, const char *name)
{
    g_autoptr(GFile) location = NULL;
    g_autofree char *path = NULL;
    NautilusMenuItem *item;

    if (folder == NULL || !nautilus_file_info_is_directory (folder))
        return NULL;
    location = nautilus_file_info_get_location (folder);
    path = location != NULL ? g_file_get_path (location) : NULL;
    if (path == NULL || !wanted ())
        return NULL;

    item = nautilus_menu_item_new (name, XE_ ("Open in Terminal"), NULL, "utilities-terminal-symbolic");
    g_object_set_data_full (G_OBJECT (item), "xeeonos-dir", g_steal_pointer (&path), g_free);
    g_signal_connect (item, "activate", G_CALLBACK (open_terminal), NULL);
    return g_list_append (NULL, item);
}

static GList *
get_file_items (NautilusMenuProvider *provider, GList *files)
{
    /* One folder selected. */
    if (files == NULL || files->next != NULL)
        return NULL;
    return item_for (NAUTILUS_FILE_INFO (files->data), "XeeonOS::open-terminal");
}

static GList *
get_background_items (NautilusMenuProvider *provider, NautilusFileInfo *current_folder)
{
    return item_for (current_folder, "XeeonOS::open-terminal-here");
}

static void
menu_provider_iface_init (NautilusMenuProviderInterface *iface)
{
    iface->get_file_items = get_file_items;
    iface->get_background_items = get_background_items;
}

static void
xe_files_terminal_init (XeFilesTerminal *self)
{
}

static void
xe_files_terminal_class_init (XeFilesTerminalClass *klass)
{
}

static void
xe_files_terminal_class_finalize (XeFilesTerminalClass *klass)
{
}

static GType types[1];

G_MODULE_EXPORT void
nautilus_module_initialize (GTypeModule *module)
{
    xe_files_terminal_register_type (module);
    types[0] = XE_TYPE_FILES_TERMINAL;
}

G_MODULE_EXPORT void
nautilus_module_shutdown (void)
{
}

G_MODULE_EXPORT void
nautilus_module_list_types (const GType **list, int *n)
{
    *list = types;
    *n = G_N_ELEMENTS (types);
}
