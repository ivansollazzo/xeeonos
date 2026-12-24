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
 * In a GTK 3 application with the XeeonOS theme (desktop/gtk3) it does the
 * same for a widget with GTK's style class `sidebar` that stands along one
 * side of a window: see "GTK 3" below.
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
 * GTK 3 adds two numbers: where the sidebar begins, from the window's top
 * (its title bar is above it), and the radius of the window's bottom
 * corners (0: square).
 *
 * SPDX-License-Identifier: GPL-3.0-or-later */

#include <dlfcn.h>
#include <gio/gio.h>
#include <string.h>

#define CLASS "xeeonos-glass"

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
    /* libadwaita, found once the program has loaded it */
    GType (*navigation_type) (void);
    GType (*overlay_type) (void);
    gpointer (*style_manager) (void);
} fn;

/* GTK 3 only. */
static struct {
    gpointer (*toplevel) (gpointer widget);
    gpointer (*parent) (gpointer widget);
    gpointer (*style) (gpointer widget);
    void (*add_class) (gpointer context, const char *name);
    void (*remove_class) (gpointer context, const char *name);
    gboolean (*has_class) (gpointer context, const char *name);
    void (*add_provider) (gpointer context, gpointer provider, guint priority);
    gpointer (*provider_new) (void);
    gboolean (*provider_load) (gpointer provider, const char *data, gssize length, GError **error);
    gboolean (*translate) (gpointer from, gpointer to, int x, int y, int *to_x, int *to_y);
    int (*width) (gpointer widget);
    int (*height) (gpointer widget);
    gpointer (*child) (gpointer bin);
    guint (*border_width) (gpointer container);
    gpointer (*settings) (void);
    gpointer (*display) (void);
    gpointer (*titlebar) (gpointer window);
    GList *(*toplevels) (void);
    GType (*container_type) (void);
    void (*forall) (gpointer container, void (*callback) (gpointer, gpointer), gpointer data);
} gtk3;

static gboolean is_gtk3;
static gboolean sidebars_on;     /* from glass.conf */
static gboolean excluded;        /* this application is in Excluded= */
static gboolean high_contrast;   /* libadwaita's, the system's setting */
static gboolean watching_style;
static char *app_id;
static char *dir;                /* ~/.config/xeeonos/glass */
static GFileMonitor *monitor;
static GHashTable *pending;      /* windows to check again, at idle */
static guint pending_id;

static void *gtk3_library;

static gpointer
sym (const char *name)
{
    return dlsym (gtk3_library ? gtk3_library : RTLD_DEFAULT, name);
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
    /* All of GTK 4, or nothing (GTK 3 has no gtk_widget_add_css_class). */
    return fn.widget_type && fn.window_type && fn.is_initialized && fn.get_root &&
           fn.get_mapped && fn.first_child && fn.next_sibling && fn.add_class &&
           fn.remove_class && fn.has_class && fn.toplevels;
}

static gboolean
find_gtk3 (void)
{
    /* Where Python and JavaScript load GTK, its names are not visible to
     * all: ask the library itself, only if the program has it. */
    gtk3_library = dlopen ("libgtk-3.so.0", RTLD_LAZY | RTLD_NOLOAD);
    if (!gtk3_library)
        return FALSE;
    fn.widget_type = sym ("gtk_widget_get_type");
    fn.window_type = sym ("gtk_window_get_type");
    fn.get_mapped = sym ("gtk_widget_get_mapped");
    gtk3.toplevel = sym ("gtk_widget_get_toplevel");
    gtk3.parent = sym ("gtk_widget_get_parent");
    gtk3.style = sym ("gtk_widget_get_style_context");
    gtk3.add_class = sym ("gtk_style_context_add_class");
    gtk3.remove_class = sym ("gtk_style_context_remove_class");
    gtk3.has_class = sym ("gtk_style_context_has_class");
    gtk3.add_provider = sym ("gtk_style_context_add_provider");
    gtk3.provider_new = sym ("gtk_css_provider_new");
    gtk3.provider_load = sym ("gtk_css_provider_load_from_data");
    gtk3.translate = sym ("gtk_widget_translate_coordinates");
    gtk3.width = sym ("gtk_widget_get_allocated_width");
    gtk3.height = sym ("gtk_widget_get_allocated_height");
    gtk3.child = sym ("gtk_bin_get_child");
    gtk3.border_width = sym ("gtk_container_get_border_width");
    gtk3.settings = sym ("gtk_settings_get_default");
    gtk3.display = sym ("gdk_display_get_default");
    gtk3.titlebar = sym ("gtk_window_get_titlebar");
    gtk3.toplevels = sym ("gtk_window_list_toplevels");
    gtk3.container_type = sym ("gtk_container_get_type");
    gtk3.forall = sym ("gtk_container_forall");
    /* GTK 4 has neither gtk_widget_get_toplevel nor GtkBin. */
    return fn.widget_type && fn.window_type && fn.get_mapped && gtk3.toplevel && gtk3.parent &&
           gtk3.style && gtk3.add_class && gtk3.remove_class && gtk3.has_class &&
           gtk3.add_provider && gtk3.provider_new && gtk3.provider_load &&
           gtk3.translate && gtk3.width && gtk3.height && gtk3.child &&
           gtk3.border_width && gtk3.settings && gtk3.display && gtk3.titlebar &&
           gtk3.toplevels && gtk3.container_type && gtk3.forall;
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
    excluded = FALSE;
    if (!g_key_file_load_from_file (file, path, G_KEY_FILE_NONE, NULL))
        return;
    sidebars_on = g_key_file_get_boolean (file, "Glass", "Sidebars", NULL);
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
    if (glass) {
        follow_size (window);
        note_sidebar (window, view);
    }
    if (glass && !fn.has_class (window, CLASS))
        fn.add_class (window, CLASS);
    else if (!glass && fn.has_class (window, CLASS))
        fn.remove_class (window, CLASS);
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

/* --- GTK 3 ---------------------------------------------------------------
 *
 * GTK 3 has no split view, only a style class, `sidebar`, that its own
 * sidebars (GtkPlacesSidebar, GtkStackSidebar) and applications give to a
 * widget. One that stands along the left or right edge of its window, tall
 * enough, is taken for the window's sidebar; so is the first child of a
 * libhandy leaflet (HdyLeaflet) that is not folded and has a separator with
 * that class, as in Disks.
 *
 * The content next to it often paints no background of its own (it shows
 * the window's), so the window paints both: the veil (the sidebar's colour
 * at 85%) and, over it, its own colour everywhere but where the sidebar is.
 * That is a CSS provider on the window alone, with gradients that change
 * at the sidebar's edges, so they need no update when the window changes
 * size. The theme makes the sidebar itself clear (class
 * `xeeonos-glass-sidebar`, desktop/gtk3/glass.css), and what holds it
 * (`xeeonos-glass-parent`); in any other theme nothing is done. */

#define SIDEBAR_CLASS "xeeonos-glass-sidebar"
#define PARENT_CLASS "xeeonos-glass-parent" /* everything between it and the window */
#define HDY_RADIUS 15 /* adw-gtk3's $window_radius, all corners in libhandy's windows */

static GHashTable *bars; /* every mapped widget with the class `sidebar` */
static guint bars_id;

typedef struct {
    gpointer window, bar;
    gboolean end;                  /* on the right */
    int edge, width, top, radius;  /* as in the file */
    int above, below;              /* the window's own background above and below it */
} Bar;

static gboolean
theme_is_ours (void)
{
    g_autofree char *name = NULL;
    gpointer settings = gtk3.settings ();
    if (settings)
        g_object_get (settings, "gtk-theme-name", &name, NULL);
    return name && g_str_has_prefix (name, "XeeonOS");
}

static gpointer leaflet_of (gpointer widget);

/* Is `widget` the sidebar of its window? Fills `bar`. */
static gboolean
measure_bar (gpointer widget, Bar *bar)
{
    gpointer window = gtk3.toplevel (widget);
    if (!window || !G_TYPE_CHECK_INSTANCE_TYPE (window, fn.window_type ()) ||
        !fn.get_mapped (window))
        return FALSE;
    gpointer leaflet = leaflet_of (widget);
    if (leaflet) {
        gboolean folded = TRUE;
        g_object_get (leaflet, "folded", &folded, NULL);
        if (folded)
            return FALSE;
    }
    /* Only windows that GTK draws whole, on a surface with alpha. */
    gpointer style = gtk3.style (window);
    if (!gtk3.has_class (style, "csd"))
        return FALSE;
    /* The window's child fills it, title bar and shadow left out. */
    gpointer child = gtk3.child (window);
    int left, child_top, x, y;
    if (!child || !gtk3.translate (child, window, 0, 0, &left, &child_top) ||
        !gtk3.translate (widget, window, 0, 0, &x, &y))
        return FALSE;
    int border = (int) gtk3.border_width (window);
    int width = gtk3.width (child) + 2 * border;
    int height = gtk3.height (child) + 2 * border;
    int w = gtk3.width (widget), h = gtk3.height (widget);
    left -= border;
    child_top -= border;
    if (width <= 0 || height <= 0 || w <= 1 || w > width * 6 / 10 || h < height / 2)
        return FALSE;
    x -= left;
    if (x <= 1)
        bar->end = FALSE;
    else if (x + w >= width - 1)
        bar->end = TRUE;
    else
        return FALSE;
    /* The window's top: its title bar's, when it has one of its own. */
    int top = child_top, tx, ty;
    gpointer titlebar = gtk3.titlebar (window);
    if (titlebar && fn.get_mapped (titlebar) && gtk3.translate (titlebar, window, 0, 0, &tx, &ty))
        top = MIN (top, ty);
    bar->window = window;
    bar->bar = widget;
    bar->width = width;
    bar->edge = bar->end ? x : x + w;
    bar->top = y - top;
    /* GTK paints the window's background below a title bar of its own. */
    bar->above = MAX (0, y - child_top);
    bar->below = MAX (0, child_top + height - (y + h));
    bar->radius = gtk3.has_class (style, "unified") ? HDY_RADIUS : 0;
    return bar->top >= 0;
}

/* XeeonOS Shell knows one sidebar per application: a second window gets
 * glass only if its sidebar is in the same place. */
static gboolean
same_place (const Bar *a, const Bar *b)
{
    return a->end == b->end && a->top == b->top && a->radius == b->radius &&
           (a->end ? a->width - a->edge == b->width - b->edge : a->edge == b->edge);
}

static void
paint_window (const Bar *bar)
{
    int size = bar->end ? bar->width - bar->edge : bar->edge;
    g_autofree char *css = g_strdup_printf (
        "." CLASS ".background { background-color: alpha(@sidebar_bg_color, 0.85); }"
        "." CLASS ".background:backdrop { background-color: alpha(@sidebar_backdrop_color, 0.85); }"
        "." CLASS ".background, ." CLASS ".background:backdrop { background-image:"
        " linear-gradient(to %s, transparent %dpx, @window_bg_color %dpx),"
        " linear-gradient(to bottom, @window_bg_color %dpx, transparent %dpx),"
        " linear-gradient(to top, @window_bg_color %dpx, transparent %dpx); }",
        bar->end ? "left" : "right", size, size, bar->above, bar->above, bar->below, bar->below);
    gpointer provider = g_object_get_data (bar->window, CLASS "-provider");
    if (!provider) {
        provider = gtk3.provider_new ();
        g_object_set_data_full (bar->window, CLASS "-provider", provider, g_object_unref);
        /* Just above what applications set for themselves (600). */
        gtk3.add_provider (gtk3.style (bar->window), provider, 601);
    }
    if (g_strcmp0 (css, g_object_get_data (bar->window, CLASS "-css")) != 0) {
        gtk3.provider_load (provider, css, -1, NULL);
        g_object_set_data_full (bar->window, CLASS "-css", g_steal_pointer (&css), g_free);
    }
}

static gboolean
check_bars (gpointer data)
{
    static Bar shown; /* the place last written */
    static GHashTable *marked; /* widgets (windows, sidebars) with our classes */
    bars_id = 0;
    if (!marked)
        marked = g_hash_table_new_full (NULL, NULL, g_object_unref, NULL);
    /* The largest sidebar of each window (one can be inside another). */
    g_autoptr (GHashTable) windows = g_hash_table_new_full (NULL, NULL, NULL, g_free);
    GHashTableIter iter;
    gpointer widget, value;
    g_hash_table_iter_init (&iter, bars);
    while (g_hash_table_iter_next (&iter, &widget, NULL)) {
        Bar bar = { 0 };
        if (!fn.get_mapped (widget) || !measure_bar (widget, &bar))
            continue;
        Bar *best = g_hash_table_lookup (windows, bar.window);
        if (!best || gtk3.width (widget) * gtk3.height (widget) >
                     gtk3.width (best->bar) * gtk3.height (best->bar))
            g_hash_table_insert (windows, bar.window, g_memdup2 (&bar, sizeof bar));
    }
    gboolean ours = theme_is_ours ();
    if (g_hash_table_size (windows) && ours && application_id ())
        note_seen ();
    const Bar *place = NULL;
    if (sidebars_on && !excluded && ours && application_id ()) {
        g_hash_table_iter_init (&iter, windows);
        while (g_hash_table_iter_next (&iter, NULL, &value)) {
            if (!place || same_place (value, &shown))
                place = value;
        }
    }
    g_autoptr (GHashTable) now = g_hash_table_new (NULL, NULL);
    if (place) {
        shown = *place;
        g_autofree char *line = g_strdup_printf ("%s %d %d %d %d\n", place->end ? "end" : "start",
                                                 place->edge, place->width, place->top, place->radius);
        write_sidebar (line);
        g_hash_table_iter_init (&iter, windows);
        while (g_hash_table_iter_next (&iter, NULL, &value)) {
            Bar *bar = value;
            if (!same_place (bar, place))
                continue;
            paint_window (bar);
            gtk3.add_class (gtk3.style (bar->window), CLASS);
            gtk3.add_class (gtk3.style (bar->bar), SIDEBAR_CLASS);
            g_hash_table_add (now, bar->window);
            g_hash_table_add (now, bar->bar);
            for (gpointer p = gtk3.parent (bar->bar); p && p != bar->window; p = gtk3.parent (p)) {
                gtk3.add_class (gtk3.style (p), PARENT_CLASS);
                g_hash_table_add (now, p);
            }
        }
    } else if (last_sidebar || is_seen ()) {
        write_sidebar ("none\n");
    }
    g_hash_table_iter_init (&iter, marked);
    while (g_hash_table_iter_next (&iter, &widget, NULL)) {
        if (g_hash_table_contains (now, widget))
            continue;
        gtk3.remove_class (gtk3.style (widget), CLASS);
        gtk3.remove_class (gtk3.style (widget), SIDEBAR_CLASS);
        gtk3.remove_class (gtk3.style (widget), PARENT_CLASS);
        g_hash_table_iter_remove (&iter);
    }
    g_hash_table_iter_init (&iter, now);
    while (g_hash_table_iter_next (&iter, &widget, NULL)) {
        if (!g_hash_table_contains (marked, widget))
            g_hash_table_add (marked, g_object_ref (widget));
    }
    return G_SOURCE_REMOVE;
}

static void
queue_bars (void)
{
    if (!bars_id)
        bars_id = g_idle_add_full (G_PRIORITY_HIGH_IDLE, check_bars, NULL, NULL);
}

static void
on_bar_gone (gpointer data, GObject *widget)
{
    g_hash_table_remove (bars, widget);
    queue_bars ();
}

static void
first_child (gpointer widget, gpointer found)
{
    if (!*(gpointer *) found)
        *(gpointer *) found = widget;
}

/* The leaflet that `widget` is a child of, or NULL. */
static gpointer
leaflet_of (gpointer widget)
{
    gpointer parent = gtk3.parent (widget);
    return parent && g_str_equal (G_OBJECT_TYPE_NAME (parent), "HdyLeaflet") ? parent : NULL;
}

static void
follow_bar (gpointer widget)
{
    if (!gtk3.has_class (gtk3.style (widget), "sidebar"))
        return;
    /* A separator next to a sidebar has the class too. */
    if (g_str_has_suffix (G_OBJECT_TYPE_NAME (widget), "Separator")) {
        gpointer leaflet = leaflet_of (widget);
        widget = NULL;
        if (leaflet)
            gtk3.forall (leaflet, first_child, &widget);
        if (!widget)
            return;
    }
    if (g_hash_table_add (bars, widget)) {
        g_object_weak_ref (widget, on_bar_gone, NULL);
        /* Moved or resized (the user drags its edge, the window grows),
         * hidden: again. */
        g_signal_connect_after (widget, "size-allocate", G_CALLBACK (queue_bars), NULL);
        g_signal_connect_after (widget, "unmap", G_CALLBACK (queue_bars), NULL);
    }
    queue_bars ();
}

static gboolean
on_map3 (GSignalInvocationHint *hint, guint n, const GValue *values, gpointer data)
{
    follow_bar (g_value_get_object (&values[0]));
    return TRUE;
}

/* What was already up (shown before the main loop ran). */
static void
follow_mapped (gpointer widget, gpointer data)
{
    if (!fn.get_mapped (widget))
        return;
    follow_bar (widget);
    if (G_TYPE_CHECK_INSTANCE_TYPE (widget, gtk3.container_type ()))
        gtk3.forall (widget, follow_mapped, NULL);
}

static void
start3 (void)
{
    bars = g_hash_table_new (NULL, NULL);
    GList *windows = gtk3.toplevels ();
    for (GList *l = windows; l; l = l->next)
        follow_mapped (l->data, NULL);
    g_list_free (windows);
    /* Another theme, or High Contrast (GTK 3 changes the theme for it). */
    g_signal_connect (gtk3.settings (), "notify::gtk-theme-name", G_CALLBACK (queue_bars), NULL);
}

static void
on_conf_changed (GFileMonitor *m, GFile *file, GFile *other, GFileMonitorEvent event, gpointer data)
{
    if (event != G_FILE_MONITOR_EVENT_CHANGES_DONE_HINT && event != G_FILE_MONITOR_EVENT_CREATED &&
        event != G_FILE_MONITOR_EVENT_DELETED && event != G_FILE_MONITOR_EVENT_RENAMED &&
        event != G_FILE_MONITOR_EVENT_MOVED_IN)
        return;
    read_conf ();
    if (is_gtk3)
        queue_bars ();
    else
        check_all ();
}

/* Started from the main loop, once GTK is up. */
static gboolean
start (gpointer data)
{
    static int tries;
    if (is_gtk3 ? !gtk3.display () : !fn.is_initialized ()) {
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
        g_signal_add_emission_hook (map, 0, is_gtk3 ? on_map3 : on_map, NULL, NULL);
    if (is_gtk3) {
        start3 ();
        return G_SOURCE_REMOVE;
    }
    /* Windows already up (shown before the main loop ran). */
    check_all ();
    return G_SOURCE_REMOVE;
}

/* No GTK 4 when the module was loaded: a GTK 3 application, or a program
 * without GTK. Looked at only now, once, from the main loop: a Python
 * application loads GTK after GIO. */
static gboolean
start_late (gpointer data)
{
    is_gtk3 = find_gtk3 ();
    if (is_gtk3)
        start (NULL);
    return G_SOURCE_REMOVE;
}

G_MODULE_EXPORT void
g_io_module_load (GIOModule *module)
{
    static gboolean loaded;
    if (loaded)
        return;
    loaded = TRUE;
    /* Never unloaded: our hooks stay in GTK. */
    g_type_module_use (G_TYPE_MODULE (module));
    if (find_gtk ())
        g_idle_add (start, NULL);
    else
        g_idle_add (start_late, NULL);
}

G_MODULE_EXPORT void
g_io_module_unload (GIOModule *module)
{
}
