/* XeeonOS glass: the window sidebars of GNOME applications made of glass
 * (docs/desktop.md, "Glass").
 *
 * A GIO module, loaded by every GLib program that finds it in
 * GIO_EXTRA_MODULES: native applications (environment.d) and Flatpak ones
 * (global override, from /var/lib/xeeonos/gio-modules). In a libadwaita
 * application it marks each window that shows a sidebar next to its
 * content (AdwNavigationSplitView or AdwOverlaySplitView, not collapsed)
 * with the style class `xeeonos-glass` (an overlay split view only while
 * its sidebar is shown: a hidden one, as the properties of Image Viewer,
 * is no sidebar); xeeonos.css then makes the
 * window's background clear, the content opaque and the sidebar a veil
 * over what XeeonOS Shell draws behind the window (the wallpaper,
 * blurred). Everywhere else it does nothing.
 *
 * Experiment (Native=true in glass.conf, key glass-sidebars-native): the
 * window gets the class `xeeonos-glass-native` too, and xeeonos.css asks
 * GTK for a backdrop blur on the sidebar (CSS backdrop-filter). GTK 4.24
 * passes it on to GNOME Shell (Wayland protocol ext-background-effect-v1),
 * which blurs live whatever is behind the window: other windows too, not
 * only the wallpaper. An older GTK (a Flatpak runtime before GNOME 51)
 * would show the sidebar clear but not blurred, so there the window keeps
 * XeeonOS Shell's glass.
 *
 * It links only GLib: GTK and libadwaita, when the program has them, are
 * found by name (dlsym), so the module never loads them into a program
 * that has none (GNOME Shell itself, any GLib service), and the same file
 * works in every Flatpak runtime (only stable API is used).
 *
 * ~/.config/xeeonos/glass/glass.conf (written by XeeonOS Shell from the
 * settings of Settings > Appearance > Glass, read only here):
 *   [Glass]
 *   Sidebars=true            false: no window is marked
 *   Excluded=org.foo.App;    applications left as they are
 * ~/.config/xeeonos/glass/seen/<application id> (written here): the
 * applications that showed a sidebar, listed by Settings and given the
 * blurred wallpaper behind their windows by XeeonOS Shell.
 * ~/.config/xeeonos/glass/sidebar/<application id> (written here): where
 * the sidebar ends, so that XeeonOS Shell draws the wallpaper only under
 * it and not under the opaque content: one line "start|end <edge>
 * <window width>" in logical pixels, from the window's left edge (start:
 * the right edge of a sidebar on the left; end: the left edge of a sidebar
 * on the right). The window's width says how to stretch it to another
 * width: a sidebar never grows more than its window. "none" while no
 * window of the application shows a sidebar: no glass behind them.
 * "native" while GNOME's own blur is used (experiment): nothing behind.
 *
 * SPDX-License-Identifier: GPL-3.0-or-later */

#include <dlfcn.h>
#include <gio/gio.h>
#include <string.h>

#define CLASS "xeeonos-glass"
#define NATIVE_CLASS "xeeonos-glass-native"

static struct {
    GType (*widget_type) (void);
    GType (*window_type) (void);
    gboolean (*is_initialized) (void);
    gpointer (*get_root) (gpointer widget);
    gboolean (*get_mapped) (gpointer widget);
    gpointer (*first_child) (gpointer widget);
    gpointer (*next_sibling) (gpointer widget);
    void (*add_class) (gpointer widget, const char *name);
    void (*remove_class) (gpointer widget, const char *name);
    gboolean (*has_class) (gpointer widget, const char *name);
    GListModel *(*toplevels) (void);
    gboolean (*compute_bounds) (gpointer widget, gpointer target, gpointer out_bounds);
    int (*get_width) (gpointer widget);
    gpointer (*get_surface) (gpointer native);
    guint (*minor_version) (void);
    /* libadwaita, found once the program has loaded it */
    GType (*navigation_type) (void);
    GType (*overlay_type) (void);
    gpointer (*style_manager) (void);
} fn;

static gboolean sidebars_on;     /* from glass.conf */
static gboolean native_on;       /* from glass.conf (experiment) */
static gboolean excluded;        /* this application is in Excluded= */
static gboolean high_contrast;   /* libadwaita's, the system's setting */
static gboolean watching_style;
static char *app_id;
static char *dir;                /* ~/.config/xeeonos/glass */
static GFileMonitor *monitor;
static GHashTable *pending;      /* windows to check again, at idle */
static guint pending_id;

static gpointer
sym (const char *name)
{
    return dlsym (RTLD_DEFAULT, name);
}

static gboolean
find_gtk (void)
{
    fn.widget_type = sym ("gtk_widget_get_type");
    fn.window_type = sym ("gtk_window_get_type");
    fn.is_initialized = sym ("gtk_is_initialized");
    fn.get_root = sym ("gtk_widget_get_root");
    fn.get_mapped = sym ("gtk_widget_get_mapped");
    fn.first_child = sym ("gtk_widget_get_first_child");
    fn.next_sibling = sym ("gtk_widget_get_next_sibling");
    fn.add_class = sym ("gtk_widget_add_css_class");
    fn.remove_class = sym ("gtk_widget_remove_css_class");
    fn.has_class = sym ("gtk_widget_has_css_class");
    fn.toplevels = sym ("gtk_window_get_toplevels");
    /* For the sidebar's place only: without them, the glass is drawn
     * under the whole window, as before. */
    fn.compute_bounds = sym ("gtk_widget_compute_bounds");
    fn.get_width = sym ("gtk_widget_get_width");
    fn.get_surface = sym ("gtk_native_get_surface");
    fn.minor_version = sym ("gtk_get_minor_version");
    /* All of GTK 4, or nothing (GTK 3 has no gtk_widget_add_css_class). */
    return fn.widget_type && fn.window_type && fn.is_initialized && fn.get_root &&
           fn.get_mapped && fn.first_child && fn.next_sibling && fn.add_class &&
           fn.remove_class && fn.has_class && fn.toplevels;
}

static gboolean
find_adw (void)
{
    if (fn.navigation_type)
        return TRUE;
    fn.navigation_type = sym ("adw_navigation_split_view_get_type");
    fn.overlay_type = sym ("adw_overlay_split_view_get_type");
    fn.style_manager = sym ("adw_style_manager_get_default");
    if (!fn.navigation_type || !fn.overlay_type || !fn.style_manager) {
        fn.navigation_type = NULL;
        return FALSE;
    }
    return TRUE;
}

static gboolean
is_split_view (gpointer object)
{
    return find_adw () &&
           (G_TYPE_CHECK_INSTANCE_TYPE (object, fn.navigation_type ()) ||
            G_TYPE_CHECK_INSTANCE_TYPE (object, fn.overlay_type ()));
}

/* The application's id, as XeeonOS Shell sees its windows: the Flatpak
 * id, or the GApplication id. */
static const char *
application_id (void)
{
    if (!app_id) {
        const char *id = g_getenv ("FLATPAK_ID");
        GApplication *app = g_application_get_default ();
        if (!id && app)
            id = g_application_get_application_id (app);
        if (id && *id && g_application_id_is_valid (id))
            app_id = g_strdup (id);
    }
    return app_id;
}

static void
read_conf (void)
{
    g_autoptr (GKeyFile) file = g_key_file_new ();
    g_autofree char *path = g_build_filename (dir, "glass.conf", NULL);
    sidebars_on = FALSE;
    native_on = FALSE;
    excluded = FALSE;
    if (!g_key_file_load_from_file (file, path, G_KEY_FILE_NONE, NULL))
        return;
    sidebars_on = g_key_file_get_boolean (file, "Glass", "Sidebars", NULL);
    native_on = g_key_file_get_boolean (file, "Glass", "Native", NULL);
    g_auto (GStrv) list = g_key_file_get_string_list (file, "Glass", "Excluded", NULL, NULL);
    const char *id = application_id ();
    excluded = id && list && g_strv_contains ((const char *const *) list, id);
}

/* The application is in seen/ (XeeonOS Shell draws behind its windows). */
static gboolean
is_seen (void)
{
    const char *id = application_id ();
    if (!id)
        return FALSE;
    g_autofree char *path = g_build_filename (dir, "seen", id, NULL);
    return g_file_test (path, G_FILE_TEST_EXISTS);
}

/* Once per application: tell Settings and XeeonOS Shell that it has a
 * sidebar. */
static void
note_seen (void)
{
    static gboolean done;
    const char *id = application_id ();
    if (done || !id)
        return;
    done = TRUE;
    g_autofree char *seen = g_build_filename (dir, "seen", NULL);
    g_autofree char *path = g_build_filename (seen, id, NULL);
    if (g_file_test (path, G_FILE_TEST_EXISTS))
        return;
    if (g_mkdir_with_parents (seen, 0700) == 0)
        g_file_set_contents (path, "", 0, NULL);
}

/* The split view showing a sidebar next to the content somewhere in the
 * window, or NULL. */
static gpointer
find_sidebar (gpointer widget)
{
    if (!fn.get_mapped (widget))
        return NULL;
    if (is_split_view (widget)) {
        gboolean collapsed = TRUE, shown = TRUE;
        g_object_get (widget, "collapsed", &collapsed, NULL);
        /* An overlay split view can hide its sidebar without collapsing
         * (Image Viewer opens with its properties hidden). */
        if (G_TYPE_CHECK_INSTANCE_TYPE (widget, fn.overlay_type ()))
            g_object_get (widget, "show-sidebar", &shown, NULL);
        if (!collapsed && shown)
            return widget;
    }
    for (gpointer child = fn.first_child (widget); child; child = fn.next_sibling (child)) {
        gpointer view = find_sidebar (child);
        if (view)
            return view;
    }
    return NULL;
}

/* graphene_rect_t, as gtk_widget_compute_bounds fills it. */
typedef struct {
    float x, y, width, height;
} Rect;

static char *last_sidebar; /* the line last written */

/* ~/.config/xeeonos/glass/sidebar/<application id>, only when it changes. */
static void
write_sidebar (const char *line)
{
    const char *id = application_id ();
    if (!id || g_strcmp0 (line, last_sidebar) == 0)
        return;
    g_free (last_sidebar);
    last_sidebar = g_strdup (line);
    g_autofree char *sidebars = g_build_filename (dir, "sidebar", NULL);
    g_autofree char *path = g_build_filename (sidebars, id, NULL);
    if (g_mkdir_with_parents (sidebars, 0700) == 0)
        g_file_set_contents (path, line, -1, NULL);
}

/* Where the sidebar of `view` ends in `window` (see the top of the file). */
static void
note_sidebar (gpointer window, gpointer view)
{
    const char *id = application_id ();
    if (!id || !fn.compute_bounds || !fn.get_width)
        return;
    gpointer sidebar = NULL;
    g_object_get (view, "sidebar", &sidebar, NULL);
    if (!sidebar)
        return;
    int end = 0; /* GTK_PACK_START */
    if (g_object_class_find_property (G_OBJECT_GET_CLASS (view), "sidebar-position"))
        g_object_get (view, "sidebar-position", &end, NULL);
    Rect r;
    gboolean ok = fn.compute_bounds (sidebar, window, &r);
    g_object_unref (sidebar);
    int width = fn.get_width (window);
    if (!ok || r.width <= 0 || width <= 0)
        return;
    g_autofree char *line = end ? g_strdup_printf ("end %d %d\n", (int) r.x, width)
                                : g_strdup_printf ("start %d %d\n", (int) (r.x + r.width + 0.999f), width);
    write_sidebar (line);
}

/* GNOME's own blur behind the window can be used here: GTK 4.24 or newer
 * (backdrop-filter handed to the compositor). */
static gboolean
native_possible (void)
{
    return fn.minor_version && fn.minor_version () >= 24;
}

static void queue_window (gpointer window);

/* The window got a new size: the sidebar may have one too (a share of the
 * window's width). Runs after GTK laid the window out. */
static void
on_layout (gpointer surface, int width, int height, gpointer window)
{
    queue_window (window);
}

static void
follow_size (gpointer window)
{
    if (!fn.get_surface || g_object_get_data (window, CLASS "-layout"))
        return;
    gpointer surface = fn.get_surface (window);
    if (!surface)
        return;
    g_object_set_data (window, CLASS "-layout", GINT_TO_POINTER (1));
    g_signal_connect_object (surface, "layout", G_CALLBACK (on_layout), window,
                             G_CONNECT_AFTER);
}

static void
check_window (gpointer window)
{
    gpointer view = find_sidebar (window);
    gboolean sidebar = view != NULL;
    if (sidebar)
        note_seen ();
    gboolean glass = sidebar && sidebars_on && !excluded && !high_contrast;
    gboolean native = glass && native_on && native_possible ();
    if (native)
        write_sidebar ("native\n"); /* XeeonOS Shell draws nothing behind */
    else if (glass) {
        follow_size (window);
        note_sidebar (window, view);
    }
    if (glass && !fn.has_class (window, CLASS))
        fn.add_class (window, CLASS);
    else if (!glass && fn.has_class (window, CLASS))
        fn.remove_class (window, CLASS);
    if (native && !fn.has_class (window, NATIVE_CLASS))
        fn.add_class (window, NATIVE_CLASS);
    else if (!native && fn.has_class (window, NATIVE_CLASS))
        fn.remove_class (window, NATIVE_CLASS);
}

static gboolean
check_pending (gpointer data)
{
    GHashTableIter iter;
    gpointer window;
    pending_id = 0;
    g_hash_table_iter_init (&iter, pending);
    while (g_hash_table_iter_next (&iter, &window, NULL))
        check_window (window);
    g_hash_table_remove_all (pending);
    /* No window shows a sidebar any more (or never did, as Image Viewer
     * with its properties hidden): XeeonOS Shell draws nothing behind
     * them. Only for an application that showed one (seen/). */
    if (g_strcmp0 (last_sidebar, "none\n") != 0 && is_seen ()) {
        GListModel *list = fn.toplevels ();
        guint n = g_list_model_get_n_items (list);
        gboolean any = FALSE;
        for (guint i = 0; i < n && !any; i++) {
            g_autoptr (GObject) toplevel = g_list_model_get_item (list, i);
            any = fn.has_class (toplevel, CLASS);
        }
        if (!any)
            write_sidebar ("none\n");
    }
    return G_SOURCE_REMOVE;
}

/* Checked at idle: a split view that unmaps is still mapped while its
 * signal runs, and many changes come together. */
static void
queue_window (gpointer window)
{
    if (!window || !G_TYPE_CHECK_INSTANCE_TYPE (window, fn.window_type ()))
        return;
    g_hash_table_add (pending, g_object_ref (window));
    if (!pending_id)
        pending_id = g_idle_add (check_pending, NULL);
}

static void
check_all (void)
{
    GListModel *list = fn.toplevels ();
    guint n = g_list_model_get_n_items (list);
    for (guint i = 0; i < n; i++) {
        g_autoptr (GObject) window = g_list_model_get_item (list, i);
        queue_window (window);
    }
}

static void
on_view_changed (GObject *view, GParamSpec *pspec, gpointer data)
{
    queue_window (fn.get_root (view));
}

static void
on_view_unmap (gpointer view, gpointer data)
{
    queue_window (fn.get_root (view));
}

static void
on_high_contrast (GObject *manager, GParamSpec *pspec, gpointer data)
{
    g_object_get (manager, "high-contrast", &high_contrast, NULL);
    check_all ();
}

/* Every widget that maps passes here: split views are followed from
 * then on (folded or unfolded, unmapped). */
static gboolean
on_map (GSignalInvocationHint *hint, guint n, const GValue *values, gpointer data)
{
    gpointer widget = g_value_get_object (&values[0]);
    if (!is_split_view (widget))
        return TRUE;
    if (!watching_style) {
        watching_style = TRUE;
        GObject *manager = fn.style_manager ();
        g_object_get (manager, "high-contrast", &high_contrast, NULL);
        g_signal_connect (manager, "notify::high-contrast", G_CALLBACK (on_high_contrast), NULL);
    }
    if (!g_object_get_data (widget, CLASS)) {
        g_object_set_data (widget, CLASS, GINT_TO_POINTER (1));
        g_signal_connect (widget, "notify::collapsed", G_CALLBACK (on_view_changed), NULL);
        if (G_TYPE_CHECK_INSTANCE_TYPE (widget, fn.overlay_type ()))
            g_signal_connect (widget, "notify::show-sidebar", G_CALLBACK (on_view_changed), NULL);
        g_signal_connect (widget, "unmap", G_CALLBACK (on_view_unmap), NULL);
    }
    queue_window (fn.get_root (widget));
    return TRUE;
}

static void
on_conf_changed (GFileMonitor *m, GFile *file, GFile *other, GFileMonitorEvent event, gpointer data)
{
    if (event != G_FILE_MONITOR_EVENT_CHANGES_DONE_HINT && event != G_FILE_MONITOR_EVENT_CREATED &&
        event != G_FILE_MONITOR_EVENT_DELETED && event != G_FILE_MONITOR_EVENT_RENAMED &&
        event != G_FILE_MONITOR_EVENT_MOVED_IN)
        return;
    read_conf ();
    check_all ();
}

/* Started from the main loop, once GTK is up. */
static gboolean
start (gpointer data)
{
    static int tries;
    if (!fn.is_initialized ()) {
        /* Not a GTK program after all, or not yet: a few more looks. */
        if (++tries < 20)
            g_timeout_add (500, start, NULL);
        return G_SOURCE_REMOVE;
    }
    dir = g_build_filename (g_get_home_dir (), ".config", "xeeonos", "glass", NULL);
    pending = g_hash_table_new_full (NULL, NULL, g_object_unref, NULL);
    read_conf ();
    g_autoptr (GFile) conf = g_file_new_build_filename (dir, "glass.conf", NULL);
    monitor = g_file_monitor_file (conf, G_FILE_MONITOR_WATCH_MOVES, NULL, NULL);
    if (monitor)
        g_signal_connect (monitor, "changed", G_CALLBACK (on_conf_changed), NULL);
    g_type_class_ref (fn.widget_type ());
    guint map = g_signal_lookup ("map", fn.widget_type ());
    if (map)
        g_signal_add_emission_hook (map, 0, on_map, NULL, NULL);
    /* Windows already up (shown before the main loop ran). */
    check_all ();
    return G_SOURCE_REMOVE;
}

G_MODULE_EXPORT void
g_io_module_load (GIOModule *module)
{
    static gboolean loaded;
    if (loaded || !find_gtk ())
        return;
    loaded = TRUE;
    /* Never unloaded: our hooks stay in GTK. */
    g_type_module_use (G_TYPE_MODULE (module));
    g_idle_add (start, NULL);
}

G_MODULE_EXPORT void
g_io_module_unload (GIOModule *module)
{
}
