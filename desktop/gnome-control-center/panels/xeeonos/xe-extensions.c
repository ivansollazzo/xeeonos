/*
 * System > Extensions: the system extensions installed and those published
 * for the running version, each with a switch (docs/extensions.md).
 *
 * The list comes from `xctl extensions list --json` (no root needed): first
 * with --offline (this computer only, at once), then without (those
 * published, looked for below). A switch says first what xctl would ask in
 * a terminal (extensions needed, extensions in conflict, a special one),
 * then systemd starts xeeonos-extension-enable@<name>.service or
 * xeeonos-extension-disable@<name>.service (`xctl extensions enable|disable
 * <name> --yes`, as root; polkit asks for an administrator's password).
 * xctl writes what it is doing into /run/xeeonos-extension/status.
 *
 * Titles and descriptions come from the extensions' manifests, in English;
 * they are translated with our own texts (po/).
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "xeeonos.h"

#define EXT_STATUS "/run/xeeonos-extension/status"

typedef struct {
    char *name, *title, *icon, *description;
    gboolean special, installed, on, running, included;
    GStrv requires, conflicts;
} Ext;

static void
ext_free (Ext *e)
{
    g_free (e->name);
    g_free (e->title);
    g_free (e->icon);
    g_free (e->description);
    g_strfreev (e->requires);
    g_strfreev (e->conflicts);
    g_free (e);
}

typedef struct {
    char *version;
    GPtrArray *installed; /* Ext */
    GPtrArray *available;
    char *note;
} Listing;

static void
listing_free (Listing *l)
{
    if (l == NULL)
        return;
    g_free (l->version);
    g_ptr_array_unref (l->installed);
    g_ptr_array_unref (l->available);
    g_free (l->note);
    g_free (l);
}

typedef struct {
    GtkWidget *row;
    GtkWidget *toggle;
    GtkWidget *spinner;
    GtkWidget *progress;
    Ext *ext;           /* owned by the listing */
} Row;

typedef struct {
    AdwNavigationPage *page;
    GtkStack *stack;
    AdwStatusPage *error;
    GtkSearchEntry *search;
    AdwPreferencesGroup *installed;
    AdwPreferencesGroup *available;
    GtkWidget *looking;
    guint generation;
    GPtrArray *rows;    /* Row */
    Listing *listing;
    gboolean busy;
    /* apply */
    char *unit;
    Ext *applying;
    gboolean applying_on;
    gint64 started;
    gboolean seen;
    char *invocation;
    guint waited;
    guint tick_id;
} Extensions;

static void load (Extensions *x);

/* ---- the listing ---- */

static const char *
tr_manifest (const char *text)
{
    /* The manifests are in English; our po/ translates the known ones. */
    return text != NULL && *text != '\0' ? g_dgettext (XE_DOMAIN, text) : "";
}

static GStrv
strings_of (JsonObject *o, const char *member)
{
    JsonArray *a = xe_arr (o, member);
    GStrvBuilder *b = g_strv_builder_new ();
    GStrv out;

    for (guint i = 0; a != NULL && i < json_array_get_length (a); i++) {
        const char *s = json_array_get_string_element (a, i);
        if (s != NULL)
            g_strv_builder_add (b, s);
    }
    out = g_strv_builder_end (b);
    g_strv_builder_unref (b);
    return out;
}

static GPtrArray *
exts_of (JsonObject *root, const char *member, gboolean installed)
{
    JsonArray *a = xe_arr (root, member);
    GPtrArray *out = g_ptr_array_new_with_free_func ((GDestroyNotify) ext_free);

    for (guint i = 0; a != NULL && i < json_array_get_length (a); i++) {
        JsonObject *o = json_array_get_object_element (a, i);
        const char *name = xe_str (o, "name");
        const char *title = xe_str (o, "title");
        const char *icon = xe_str (o, "icon");
        Ext *e;

        if (name == NULL || *name == '\0')
            continue;
        e = g_new0 (Ext, 1);
        e->name = g_strdup (name);
        e->title = g_strdup (title && *title ? tr_manifest (title) : name);
        /* An icon the theme does not have would leave the row without one,
         * out of line with the others (ROCm's "amd-symbolic"). */
        e->icon = g_strdup (icon && *icon && gtk_icon_theme_has_icon (gtk_icon_theme_get_for_display (gdk_display_get_default ()), icon)
                                ? icon : "application-x-addon-symbolic");
        e->description = g_strdup (tr_manifest (xe_str (o, "description")));
        e->special = xe_bool (o, "special", FALSE);
        e->on = xe_bool (o, "on", FALSE);
        e->running = xe_bool (o, "running", FALSE);
        e->included = xe_bool (o, "included", FALSE);
        e->installed = installed;
        e->requires = strings_of (o, "requires");
        e->conflicts = strings_of (o, "conflicts");
        g_ptr_array_add (out, e);
    }
    return out;
}

static Listing *
parse_listing (const char *out)
{
    g_auto(GStrv) lines = g_strsplit (out, "\n", -1);
    g_autoptr(JsonParser) parser = json_parser_new ();
    const char *json = NULL;
    JsonObject *root;
    Listing *l;

    /* The JSON is one line; xctl may say before it what it downloads. */
    for (int i = 0; lines[i] != NULL; i++)
        if (lines[i][0] == '{')
            json = lines[i];
    if (json == NULL || !json_parser_load_from_data (parser, json, -1, NULL) ||
        !JSON_NODE_HOLDS_OBJECT (json_parser_get_root (parser)))
        return NULL;
    root = json_node_get_object (json_parser_get_root (parser));
    l = g_new0 (Listing, 1);
    l->version = g_strdup (xe_str (root, "version"));
    l->installed = exts_of (root, "installed", TRUE);
    l->available = exts_of (root, "available", FALSE);
    l->note = g_strdup (xe_str (root, "note"));
    return l;
}

static Ext *
find (Listing *l, const char *name)
{
    GPtrArray *lists[] = { l->installed, l->available };

    for (guint k = 0; k < 2; k++)
        for (guint i = 0; i < lists[k]->len; i++) {
            Ext *e = g_ptr_array_index (lists[k], i);
            if (g_str_equal (e->name, name))
                return e;
        }
    return NULL;
}

static const char *
title_of (Listing *l, const char *name)
{
    Ext *e = find (l, name);

    return e ? e->title : name;
}

static gboolean
is_on (Listing *l, const char *name)
{
    for (guint i = 0; i < l->installed->len; i++) {
        Ext *e = g_ptr_array_index (l->installed, i);
        if (e->on && g_str_equal (e->name, name))
            return TRUE;
    }
    return FALSE;
}

/* The extensions `ext` needs that are off (each once, with theirs). */
static GPtrArray *
needed_off (Listing *l, Ext *ext)
{
    GPtrArray *out = g_ptr_array_new_with_free_func (g_free);
    g_autoptr(GPtrArray) todo = g_ptr_array_new_with_free_func (g_free);

    for (int i = 0; ext->requires[i] != NULL; i++)
        g_ptr_array_add (todo, g_strdup (ext->requires[i]));
    while (todo->len > 0) {
        char *n = g_ptr_array_steal_index (todo, todo->len - 1);
        Ext *e;

        if (g_str_equal (n, ext->name) || g_ptr_array_find_with_equal_func (out, n, g_str_equal, NULL) ||
            is_on (l, n)) {
            g_free (n);
            continue;
        }
        e = find (l, n);
        if (e != NULL)
            for (int i = 0; e->requires[i] != NULL; i++)
                g_ptr_array_add (todo, g_strdup (e->requires[i]));
        g_ptr_array_add (out, n);
    }
    return out;
}

/* Turned on, and cannot be on with `ext`. */
static void
in_conflict (Listing *l, Ext *ext, GPtrArray *out)
{
    for (guint i = 0; i < l->installed->len; i++) {
        Ext *o = g_ptr_array_index (l->installed, i);
        if (!o->on || g_str_equal (o->name, ext->name))
            continue;
        if ((g_strv_contains ((const char *const *) ext->conflicts, o->name) ||
             g_strv_contains ((const char *const *) o->conflicts, ext->name)) &&
            !g_ptr_array_find_with_equal_func (out, o->name, g_str_equal, NULL))
            g_ptr_array_add (out, g_strdup (o->name));
    }
}

/* Turned on, and need `name`. */
static GPtrArray *
needing (Listing *l, const char *name)
{
    GPtrArray *out = g_ptr_array_new_with_free_func (g_free);

    for (guint i = 0; i < l->installed->len; i++) {
        Ext *o = g_ptr_array_index (l->installed, i);
        if (o->on && g_strv_contains ((const char *const *) o->requires, name))
            g_ptr_array_add (out, g_strdup (o->name));
    }
    return out;
}

static char *
titles (Listing *l, GPtrArray *names)
{
    GString *s = g_string_new (NULL);

    for (guint i = 0; i < names->len; i++) {
        if (i > 0)
            g_string_append (s, ", ");
        g_string_append (s, title_of (l, g_ptr_array_index (names, i)));
    }
    return g_string_free (s, FALSE);
}

/* ---- drawing ---- */

static void
filter (Extensions *x)
{
    g_autofree char *text = g_utf8_strdown (gtk_editable_get_text (GTK_EDITABLE (x->search)), -1);
    guint shown_installed = 0, shown_available = 0;

    for (guint i = 0; x->rows != NULL && i < x->rows->len; i++) {
        Row *r = g_ptr_array_index (x->rows, i);
        g_autofree char *hay = g_utf8_strdown (r->ext->name, -1);
        g_autofree char *t = g_utf8_strdown (r->ext->title, -1);
        g_autofree char *d = g_utf8_strdown (r->ext->description, -1);
        gboolean visible = *text == '\0' || strstr (hay, text) || strstr (t, text) || strstr (d, text);

        gtk_widget_set_visible (r->row, visible);
        if (visible) {
            if (r->ext->installed)
                shown_installed++;
            else
                shown_available++;
        }
    }
    gtk_widget_set_visible (GTK_WIDGET (x->installed), shown_installed > 0);
    gtk_widget_set_visible (GTK_WIDGET (x->available), *text == '\0' || shown_available > 0);
}

static void switched (Extensions *x, Ext *ext, gboolean on);

static void
row_activated (GtkWidget *row, Extensions *x)
{
    Row *r = g_object_get_data (G_OBJECT (row), "xe-row");

    if (r != NULL)
        switched (x, r->ext, !r->ext->on);
}

static GtkWidget *
tag_new (const char *text, gboolean warning)
{
    GtkWidget *tag = gtk_label_new (text);

    gtk_widget_set_valign (tag, GTK_ALIGN_CENTER);
    gtk_widget_add_css_class (tag, "caption-heading");
    gtk_widget_add_css_class (tag, warning ? "warning" : "dimmed");
    return tag;
}

static Row *
row_for (Extensions *x, Ext *ext)
{
    Row *r = g_new0 (Row, 1);
    GtkWidget *row, *icon, *title_line, *title, *text, *prefix, *desc;

    r->ext = ext;
    row = adw_action_row_new ();
    r->row = row;
    gtk_accessible_update_property (GTK_ACCESSIBLE (row), GTK_ACCESSIBLE_PROPERTY_LABEL, ext->title, -1);
    icon = gtk_image_new_from_icon_name (ext->icon);
    gtk_widget_set_valign (icon, GTK_ALIGN_CENTER);
    title_line = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 8);
    title = gtk_label_new (ext->title);
    gtk_label_set_xalign (GTK_LABEL (title), 0);
    gtk_label_set_ellipsize (GTK_LABEL (title), PANGO_ELLIPSIZE_END);
    gtk_box_append (GTK_BOX (title_line), title);
    if (ext->included)
        gtk_box_append (GTK_BOX (title_line), tag_new (XE_("Included"), FALSE));
    if (ext->installed && ext->on != ext->running)
        gtk_box_append (GTK_BOX (title_line), tag_new (XE_("Restart needed"), TRUE));
    if (!ext->on)
        for (int i = 0; ext->requires[i] != NULL; i++)
            if (!is_on (x->listing, ext->requires[i])) {
                g_autofree char *needs = g_strdup_printf (XE_("Needs %s"), title_of (x->listing, ext->requires[i]));
                gtk_box_append (GTK_BOX (title_line), tag_new (needs, FALSE));
            }
    text = gtk_box_new (GTK_ORIENTATION_VERTICAL, 2);
    gtk_widget_set_hexpand (text, TRUE);
    gtk_widget_set_valign (text, GTK_ALIGN_CENTER);
    gtk_widget_set_margin_top (text, 8);
    gtk_widget_set_margin_bottom (text, 8);
    gtk_box_append (GTK_BOX (text), title_line);
    if (*ext->description != '\0') {
        desc = gtk_label_new (ext->description);
        gtk_label_set_xalign (GTK_LABEL (desc), 0);
        gtk_label_set_wrap (GTK_LABEL (desc), TRUE);
        gtk_widget_add_css_class (desc, "dimmed");
        gtk_box_append (GTK_BOX (text), desc);
    }
    prefix = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 12);
    gtk_widget_set_hexpand (prefix, TRUE);
    gtk_box_append (GTK_BOX (prefix), icon);
    gtk_box_append (GTK_BOX (prefix), text);
    adw_action_row_add_prefix (ADW_ACTION_ROW (row), prefix);

    r->spinner = adw_spinner_new ();
    gtk_widget_set_visible (r->spinner, FALSE);
    r->progress = gtk_label_new (NULL);
    gtk_widget_add_css_class (r->progress, "dimmed");
    gtk_widget_add_css_class (r->progress, "caption");
    gtk_widget_set_visible (r->progress, FALSE);
    if (ext->installed) {
        r->toggle = gtk_switch_new ();
        gtk_switch_set_active (GTK_SWITCH (r->toggle), ext->on);
        gtk_widget_set_valign (r->toggle, GTK_ALIGN_CENTER);
        /* The switch only shows the state: a click on the row asks first,
         * and the list is drawn again once it changed. */
        gtk_widget_set_can_target (r->toggle, FALSE);
        gtk_widget_set_can_focus (r->toggle, FALSE);
    } else {
        r->toggle = gtk_button_new_with_mnemonic (XE_("_Install"));
        gtk_widget_set_valign (r->toggle, GTK_ALIGN_CENTER);
        gtk_widget_set_can_target (r->toggle, FALSE);
        gtk_widget_set_can_focus (r->toggle, FALSE);
    }
    adw_action_row_add_suffix (ADW_ACTION_ROW (row), r->spinner);
    adw_action_row_add_suffix (ADW_ACTION_ROW (row), r->progress);
    adw_action_row_add_suffix (ADW_ACTION_ROW (row), r->toggle);
    gtk_list_box_row_set_activatable (GTK_LIST_BOX_ROW (row), TRUE);
    g_object_set_data (G_OBJECT (row), "xe-row", r);
    g_signal_connect (row, "activated", G_CALLBACK (row_activated), x);
    return r;
}

static void
fill (Extensions *x, Listing *listing, gboolean looking)
{
    g_autofree char *title = NULL;
    const char *desc;

    xe_clear_group (x->installed);
    xe_clear_group (x->available);
    g_clear_pointer (&x->rows, g_ptr_array_unref);
    listing_free (x->listing);
    x->listing = listing;
    x->rows = g_ptr_array_new_with_free_func (g_free);

    title = g_strdup_printf (XE_("Available for XeeonOS %s"), listing->version ? listing->version : "");
    adw_preferences_group_set_title (x->available, title);
    gtk_widget_set_visible (x->looking, looking);
    if (looking)
        desc = XE_("Looking for more extensions…");
    else if (listing->note != NULL && strstr (listing->note, "no network") != NULL)
        desc = XE_("Connect to the internet to see them.");
    else if (listing->note != NULL)
        desc = XE_("They could not be checked now.");
    else if (listing->available->len == 0)
        desc = XE_("None for now.");
    else
        desc = XE_("Downloaded when you install them.");
    adw_preferences_group_set_description (x->available, desc);
    for (guint i = 0; i < listing->installed->len; i++) {
        Row *r = row_for (x, g_ptr_array_index (listing->installed, i));
        adw_preferences_group_add (x->installed, r->row);
        g_ptr_array_add (x->rows, r);
    }
    for (guint i = 0; i < listing->available->len; i++) {
        Row *r = row_for (x, g_ptr_array_index (listing->available, i));
        adw_preferences_group_add (x->available, r->row);
        g_ptr_array_add (x->rows, r);
    }
    filter (x);
}

/* ---- loading ---- */

typedef struct {
    Extensions *x;
    guint generation;
} Load;

static void
loaded_all (gboolean ok, const char *out, const char *err, gpointer data)
{
    Load *ld = data;
    Extensions *x = ld->x;
    Listing *l;

    if (ld->generation == x->generation && !x->busy) {
        l = ok ? parse_listing (out) : NULL;
        if (l != NULL) {
            fill (x, l, FALSE);
        } else {
            gtk_widget_set_visible (x->looking, FALSE);
            adw_preferences_group_set_description (x->available, XE_("They could not be checked now."));
        }
    }
    g_object_unref (x->page);
    g_free (ld);
}

static void
loaded_here (gboolean ok, const char *out, const char *err, gpointer data)
{
    Load *ld = data;
    Extensions *x = ld->x;
    Listing *here;

    if (ld->generation != x->generation) {
        g_object_unref (x->page);
        g_free (ld);
        return;
    }
    here = ok ? parse_listing (out) : NULL;
    if (here == NULL) {
        g_autofree char *why = xe_error_text (err, NULL);
        adw_status_page_set_description (x->error, why);
        gtk_stack_set_visible_child_name (x->stack, "error");
        g_object_unref (x->page);
        g_free (ld);
        return;
    }
    /* Keep the available ones of the last look while looking again. */
    if (x->listing != NULL && g_strcmp0 (x->listing->version, here->version) == 0) {
        for (guint i = 0; i < x->listing->available->len; i++) {
            Ext *e = g_ptr_array_index (x->listing->available, i);
            if (find (here, e->name) == NULL) {
                g_ptr_array_add (here->available, g_ptr_array_steal_index (x->listing->available, i));
                i--;
            }
        }
    }
    fill (x, here, TRUE);
    {
        const char *argv[] = { XE_XCTL, "extensions", "list", "--json", NULL };
        xe_run (argv, NULL, loaded_all, ld);
    }
}

static void
load (Extensions *x)
{
    const char *argv[] = { XE_XCTL, "extensions", "list", "--json", "--offline", NULL };
    Load *ld;

    /* A switch is changing: the list is loaded again once it is done. */
    if (x->busy)
        return;
    x->generation++;
    gtk_stack_set_visible_child_name (x->stack, "list");
    ld = g_new0 (Load, 1);
    ld->x = x;
    ld->generation = x->generation;
    g_object_ref (x->page);
    xe_run (argv, NULL, loaded_here, ld);
}

/* ---- turning on and off ---- */

static Row *
row_of (Extensions *x, const char *name)
{
    for (guint i = 0; x->rows != NULL && i < x->rows->len; i++) {
        Row *r = g_ptr_array_index (x->rows, i);
        if (g_str_equal (r->ext->name, name))
            return r;
    }
    return NULL;
}

static char *
invocation_id (const char *unit)
{
    g_autofree char *out = NULL;
    const char *argv[] = { "systemctl", "show", "-P", "InvocationID", unit, NULL };

    if (!g_spawn_sync (NULL, (char **) argv, NULL, G_SPAWN_SEARCH_PATH | G_SPAWN_STDERR_TO_DEV_NULL, NULL, NULL,
                       &out, NULL, NULL, NULL))
        return g_strdup ("");
    return g_strdup (g_strstrip (out));
}

/* Reads /run/xeeonos-extension/status, if written since the start:
 * "phase" and "percent" and "detail". */
static GHashTable *
ext_status (gint64 since)
{
    g_autoptr(GFile) file = g_file_new_for_path (EXT_STATUS);
    g_autoptr(GFileInfo) info = g_file_query_info (file, G_FILE_ATTRIBUTE_TIME_MODIFIED, 0, NULL, NULL);
    g_autofree char *text = NULL;
    g_auto(GStrv) lines = NULL;
    GHashTable *s;

    if (info == NULL || (gint64) g_file_info_get_attribute_uint64 (info, G_FILE_ATTRIBUTE_TIME_MODIFIED) < since ||
        !g_file_get_contents (EXT_STATUS, &text, NULL, NULL))
        return NULL;
    s = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, g_free);
    lines = g_strsplit (text, "\n", -1);
    for (int i = 0; lines[i] != NULL; i++) {
        char *eq = strchr (lines[i], '=');
        if (eq != NULL)
            g_hash_table_insert (s, g_strndup (lines[i], eq - lines[i]), g_strdup (eq + 1));
    }
    return s;
}

static char *
progress_text (gboolean on, GHashTable *s)
{
    const char *phase = s ? g_hash_table_lookup (s, "phase") : NULL;
    const char *percent = s ? g_hash_table_lookup (s, "percent") : NULL;

    if (g_strcmp0 (phase, "download") == 0 && percent != NULL)
        return g_strdup_printf (XE_("Downloading %s%%"), percent);
    if (g_strcmp0 (phase, "download") == 0)
        return g_strdup (XE_("Downloading…"));
    return g_strdup (on ? XE_("Turning on…") : XE_("Turning off…"));
}

static void
apply_done (Extensions *x, const char *error)
{
    g_autoptr(GHashTable) s = ext_status (x->started);
    g_autofree char *message = NULL;
    const char *phase = s ? g_hash_table_lookup (s, "phase") : NULL;
    const char *detail = s ? g_hash_table_lookup (s, "detail") : NULL;

    if (error != NULL)
        message = g_strdup (error);
    else if (g_strcmp0 (phase, "failed") == 0)
        message = g_strdup (detail ? detail : XE_("It did not work."));
    else if (xe_unit_failed (x->unit))
        message = g_strdup_printf (XE_("It did not work (see journalctl -u %s)."), x->unit);
    else if (g_strcmp0 (phase, "done") == 0 && detail != NULL && *detail != '\0')
        message = g_strdup_printf (XE_("Restart the computer to finish turning %s on or off."), x->applying->title);
    else if (x->applying_on)
        message = g_strdup_printf (XE_("%s is on"), x->applying->title);
    else
        message = g_strdup_printf (XE_("%s is off"), x->applying->title);
    xe_toast (GTK_WIDGET (x->installed), message);
    x->busy = FALSE;
    x->applying = NULL;
    g_clear_pointer (&x->unit, g_free);
    g_clear_pointer (&x->invocation, g_free);
    load (x);
}

/* Twice a second until this run of the unit has ended: right after
 * StartUnit the job may still wait in systemd's queue, so it counts as
 * ended once it was seen running or has a new invocation id, or after 10
 * seconds of neither. */
static gboolean
apply_tick (gpointer data)
{
    Extensions *x = data;
    g_autoptr(GHashTable) s = ext_status (x->started);
    Row *r = row_of (x, x->applying->name);
    gboolean ended = FALSE;

    if (r != NULL) {
        g_autofree char *text = progress_text (x->applying_on, s);
        gtk_label_set_label (GTK_LABEL (r->progress), text);
    }
    x->waited++;
    if (xe_unit_running (x->unit)) {
        x->seen = TRUE;
    } else {
        g_autofree char *now = invocation_id (x->unit);
        ended = x->seen || g_strcmp0 (now, x->invocation) != 0 || x->waited >= 20;
    }
    if (!ended)
        return G_SOURCE_CONTINUE;
    x->tick_id = 0;
    apply_done (x, NULL);
    return G_SOURCE_REMOVE;
}

static void
apply_started (gboolean ok, const char *error, gpointer data)
{
    Extensions *x = g_object_get_data (G_OBJECT (data), "xe-extensions");

    if (!ok) {
        if (x->tick_id != 0)
            g_source_remove (x->tick_id);
        x->tick_id = 0;
        apply_done (x, error);
    }
    g_object_unref (x->page);
}

static void
apply (Extensions *x, Ext *ext, gboolean on)
{
    Row *r = row_of (x, ext->name);

    x->busy = TRUE;
    /* An answer still on its way would draw the list as it was. */
    x->generation++;
    gtk_widget_set_visible (x->looking, FALSE);
    x->applying = ext;
    x->applying_on = on;
    x->unit = g_strdup_printf ("xeeonos-extension-%s@%s.service", on ? "enable" : "disable", ext->name);
    x->invocation = invocation_id (x->unit);
    x->started = g_get_real_time () / G_USEC_PER_SEC;
    x->seen = FALSE;
    x->waited = 0;
    /* The switch moves at once; the words say it is not done yet. */
    if (r != NULL) {
        g_autofree char *text = progress_text (on, NULL);
        if (GTK_IS_SWITCH (r->toggle))
            gtk_switch_set_active (GTK_SWITCH (r->toggle), on);
        else
            gtk_widget_set_visible (r->toggle, FALSE);
        gtk_widget_set_visible (r->spinner, TRUE);
        gtk_label_set_label (GTK_LABEL (r->progress), text);
        gtk_widget_set_visible (r->progress, TRUE);
    }
    x->tick_id = g_timeout_add (500, apply_tick, x);
    xe_unit_start (x->unit, apply_started, g_object_ref (x->page));
}

typedef struct {
    Extensions *x;
    Ext *ext;
    gboolean on;
} Pending;

static void
confirmed (Pending *p)
{
    apply (p->x, p->ext, p->on);
}

/* A switch was flipped: say first what else changes, then do it. */
static void
switched (Extensions *x, Ext *ext, gboolean on)
{
    g_autoptr(GPtrArray) body = g_ptr_array_new_with_free_func (g_free);
    gboolean destructive = FALSE;
    g_autofree char *heading = NULL;
    g_autofree char *text = NULL;
    Pending *p;

    if (x->busy || x->listing == NULL)
        return;
    if (on) {
        g_autoptr(GPtrArray) needed = needed_off (x->listing, ext);
        g_autoptr(GPtrArray) conflicting = g_ptr_array_new_with_free_func (g_free);

        if (needed->len > 0) {
            GString *s = g_string_new (NULL);
            g_string_printf (s, XE_("%s needs other extensions, which will be turned on too:"), ext->title);
            for (guint i = 0; i < needed->len; i++) {
                Ext *e = find (x->listing, g_ptr_array_index (needed, i));
                g_string_append_printf (s, "\n• %s — %s", title_of (x->listing, g_ptr_array_index (needed, i)),
                                        e ? e->description : "");
            }
            g_ptr_array_add (body, g_string_free (s, FALSE));
        }
        in_conflict (x->listing, ext, conflicting);
        for (guint i = 0; i < needed->len; i++) {
            Ext *e = find (x->listing, g_ptr_array_index (needed, i));
            if (e != NULL)
                in_conflict (x->listing, e, conflicting);
        }
        if (conflicting->len > 0) {
            g_autofree char *names = titles (x->listing, conflicting);
            g_ptr_array_add (body, g_strdup_printf (XE_("It cannot be on together with: %s. They will be turned off."), names));
            destructive = TRUE;
        }
    } else {
        g_autoptr(GPtrArray) need = needing (x->listing, ext->name);

        if (ext->special) {
            g_ptr_array_add (body, g_strdup_printf (XE_("%s is a special extension: %s. Without it, what depends on it stops working for everyone on this computer. Nothing is deleted: turning it on again brings everything back."), ext->title, ext->description));
            destructive = TRUE;
        }
        if (need->len > 0) {
            g_autofree char *names = titles (x->listing, need);
            g_ptr_array_add (body, g_strdup_printf (XE_("These extensions need it and will be turned off too: %s."), names));
            destructive = TRUE;
        }
    }
    if (body->len == 0) {
        apply (x, ext, on);
        return;
    }
    g_ptr_array_add (body, NULL);
    text = g_strjoinv ("\n\n", (char **) body->pdata);
    heading = g_strdup_printf (on ? XE_("Turn On %s?") : XE_("Turn Off %s?"), ext->title);
    p = g_new0 (Pending, 1);
    p->x = x;
    p->ext = ext;
    p->on = on;
    /* (Freed with the page: small, and at most one per click.) */
    g_object_set_data_full (G_OBJECT (x->page), "xe-pending", p, g_free);
    xe_confirm (GTK_WIDGET (x->page), heading, text, on ? XE_("_Turn On") : XE_("_Turn Off"), destructive,
                G_CALLBACK (confirmed), p);
}

/* ---- the page ---- */

static void
extensions_free (Extensions *x)
{
    if (x->tick_id != 0)
        g_source_remove (x->tick_id);
    g_clear_pointer (&x->rows, g_ptr_array_unref);
    listing_free (x->listing);
    g_free (x->unit);
    g_free (x->invocation);
    g_free (x);
}

AdwNavigationPage *
xe_extensions_page_new (void)
{
    Extensions *x = g_new0 (Extensions, 1);
    AdwNavigationPage *page;
    AdwPreferencesPage *prefs;
    GtkWidget *group, *again, *toasts, *view;

    page = xe_page_new (XE_("Extensions"), "xeeonos-extensions", &prefs);
    x->page = page;
    g_object_set_data_full (G_OBJECT (page), "xe-extensions", x, (GDestroyNotify) extensions_free);

    x->search = GTK_SEARCH_ENTRY (gtk_search_entry_new ());
    gtk_search_entry_set_placeholder_text (x->search, XE_("Search extensions"));
    g_signal_connect_swapped (x->search, "search-changed", G_CALLBACK (filter), x);
    group = adw_preferences_group_new ();
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), GTK_WIDGET (x->search));
    adw_preferences_page_add (prefs, ADW_PREFERENCES_GROUP (group));

    x->installed = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (x->installed, XE_("Installed"));
    adw_preferences_group_set_description (x->installed, XE_("Turned on for everyone on this computer. Changing them asks for the password of an administrator."));
    adw_preferences_page_add (prefs, x->installed);

    x->available = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    x->looking = adw_spinner_new ();
    gtk_widget_set_valign (x->looking, GTK_ALIGN_CENTER);
    gtk_widget_set_visible (x->looking, FALSE);
    adw_preferences_group_set_header_suffix (x->available, x->looking);
    adw_preferences_page_add (prefs, x->available);

    /* The page as xe_page_new made it: header bar, toasts, the preferences;
     * a stack in front of the preferences for the error. */
    toasts = gtk_widget_get_parent (GTK_WIDGET (prefs));
    view = gtk_widget_get_ancestor (toasts, ADW_TYPE_TOOLBAR_VIEW);
    g_object_ref (prefs);
    adw_toast_overlay_set_child (ADW_TOAST_OVERLAY (toasts), NULL);
    x->stack = GTK_STACK (gtk_stack_new ());
    x->error = ADW_STATUS_PAGE (adw_status_page_new ());
    adw_status_page_set_icon_name (x->error, "dialog-warning-symbolic");
    adw_status_page_set_title (x->error, XE_("The extensions could not be listed"));
    again = gtk_button_new_with_mnemonic (XE_("_Try Again"));
    gtk_widget_set_halign (again, GTK_ALIGN_CENTER);
    gtk_widget_add_css_class (again, "pill");
    g_signal_connect_swapped (again, "clicked", G_CALLBACK (load), x);
    adw_status_page_set_child (x->error, again);
    gtk_stack_add_named (x->stack, GTK_WIDGET (x->error), "error");
    gtk_stack_add_named (x->stack, GTK_WIDGET (prefs), "list");
    g_object_unref (prefs);
    gtk_stack_set_visible_child_name (x->stack, "list");
    adw_toast_overlay_set_child (ADW_TOAST_OVERLAY (toasts), GTK_WIDGET (x->stack));
    (void) view;

    g_signal_connect_swapped (page, "showing", G_CALLBACK (load), x);
    return page;
}
