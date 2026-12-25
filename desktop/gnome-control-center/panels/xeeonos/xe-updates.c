/*
 * System > Updates: new versions of XeeonOS and new builds of the system
 * extensions turned on, installed with a progress bar; the channel and the
 * background check (docs/updates.md).
 *
 * It does no update work itself; xctl does:
 * - looking: `xctl update --check`, then (if the system is up to date)
 *   `xctl update --extensions --check` (no root needed);
 * - installing: systemd starts xeeonos-update.service (`xctl update`:
 *   system and extensions) or xeeonos-update-extensions.service (`xctl
 *   update --extensions`), as root, through polkit (50-xeeonos-update.rules).
 *   xctl writes what it is doing into /run/xeeonos-update/status, read twice
 *   a second for the progress bar. Closing Settings does not stop the
 *   update; opening the page again picks it up.
 * - preferences: `pkexec xctl channel set <name>` and `pkexec xctl update
 *   --set-check-interval 1d|off`.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "xeeonos.h"

#define SERVICE       "xeeonos-update.service"
#define EXT_SERVICE   "xeeonos-update-extensions.service"
#define STATUS_FILE   "/run/xeeonos-update/status"
#define AVAILABLE     "/var/lib/xeeonos/update-available"
#define EXT_AVAILABLE "/var/lib/xeeonos/extensions-update-available"
#define INSTALLED     "/var/lib/xeeonos/update-installed"
#define EXT_RESTART   "/run/xeeonos/extensions-restart"
#define RELEASES      "https://github.com/xeeonos/core/releases/tag/v"
#define UP_TO_DATE    "xeeonos-up-to-date-symbolic"

typedef enum {
    ST_CHECKING,
    ST_UP_TO_DATE,
    ST_SYSTEM,       /* a new version to install */
    ST_EXTENSIONS,   /* new builds of extensions to install */
    ST_INSTALLING,
    ST_DONE_SYSTEM,  /* installed, waiting for a restart */
    ST_DONE_EXT,
    ST_WAITING,      /* the extensions are not ready for the new version */
    ST_FAILED,
} State;

typedef struct {
    AdwNavigationPage *page;
    GtkImage *icon;
    GtkLabel *title;
    GtkLabel *text;
    AdwPreferencesGroup *list;
    AdwSpinner *spinner;
    GtkProgressBar *progress;
    GtkLabel *phase;
    GtkLabel *detail;
    GtkLinkButton *notes;
    GtkButton *main;
    GtkButton *cancel;
    AdwPreferencesGroup *prefs_group;
    AdwComboRow *channel_row;
    AdwSwitchRow *auto_row;

    State state;
    gboolean extensions_kind;    /* ST_INSTALLING: extensions only */
    gint64 since;                /* ST_INSTALLING: started (unix seconds) */
    char *version;
    char *detail_text;
    GPtrArray *items;            /* ST_EXTENSIONS: "name\treason"; ST_DONE_EXT: names */
    char *channel;
    char *interval;
    GDateTime *checked;
    char *older;                 /* ST_UP_TO_DATE: the chosen channel's build, older */
    char *older_channel;         /* ... and that channel (xctl channel set) */
    char *switch_to;             /* ST_SYSTEM: installing it changes channel to this */
    GtkLabel *note;
    guint follow_id;
    guint ticks;
    gboolean applying;
} Updates;

static void show (Updates *u, State state);
static void check (Updates *u);

/* ---- the status file of xctl ---- */

typedef struct {
    char *phase, *version, *detail, *item;
    int percent;
    gint64 bytes, total, rate;
} Status;

static void
status_free (Status *s)
{
    if (s == NULL)
        return;
    g_free (s->phase);
    g_free (s->version);
    g_free (s->detail);
    g_free (s->item);
    g_free (s);
}

G_DEFINE_AUTOPTR_CLEANUP_FUNC (Status, status_free)

/* The status file, if written at `since` or later (0: any). */
static Status *
read_status (gint64 since)
{
    g_autofree char *text = NULL;
    g_auto(GStrv) lines = NULL;
    g_autoptr(GFile) file = g_file_new_for_path (STATUS_FILE);
    g_autoptr(GFileInfo) info = NULL;
    Status *s;

    info = g_file_query_info (file, G_FILE_ATTRIBUTE_TIME_MODIFIED, G_FILE_QUERY_INFO_NONE, NULL, NULL);
    if (info == NULL)
        return NULL;
    if (since > 0 && (gint64) g_file_info_get_attribute_uint64 (info, G_FILE_ATTRIBUTE_TIME_MODIFIED) < since)
        return NULL;
    if (!g_file_get_contents (STATUS_FILE, &text, NULL, NULL))
        return NULL;
    s = g_new0 (Status, 1);
    s->percent = s->bytes = s->total = s->rate = -1;
    lines = g_strsplit (text, "\n", -1);
    for (int i = 0; lines[i] != NULL; i++) {
        char *eq = strchr (lines[i], '=');
        const char *v;

        if (eq == NULL)
            continue;
        *eq = '\0';
        v = eq + 1;
        if (g_str_equal (lines[i], "phase"))
            s->phase = g_strdup (v);
        else if (g_str_equal (lines[i], "version"))
            s->version = g_strdup (v);
        else if (g_str_equal (lines[i], "detail"))
            s->detail = g_strdup (v);
        else if (g_str_equal (lines[i], "item"))
            s->item = g_strdup (v);
        else if (g_str_equal (lines[i], "percent"))
            s->percent = atoi (v);
        else if (g_str_equal (lines[i], "bytes"))
            s->bytes = g_ascii_strtoll (v, NULL, 10);
        else if (g_str_equal (lines[i], "total"))
            s->total = g_ascii_strtoll (v, NULL, 10);
        else if (g_str_equal (lines[i], "rate"))
            s->rate = g_ascii_strtoll (v, NULL, 10);
    }
    if (s->phase == NULL)
        s->phase = g_strdup ("");
    return s;
}

static char *
running_version (void)
{
    g_autofree char *text = NULL;
    g_auto(GStrv) lines = NULL;

    if (!g_file_get_contents ("/usr/lib/os-release", &text, NULL, NULL))
        return g_strdup ("");
    lines = g_strsplit (text, "\n", -1);
    for (int i = 0; lines[i] != NULL; i++)
        if (g_str_has_prefix (lines[i], "IMAGE_VERSION=")) {
            char *v = lines[i] + strlen ("IMAGE_VERSION=");
            return g_strdup (g_strstrip (g_strdelimit (v, "\"", ' ')));
        }
    return g_strdup ("");
}

/* The build code (2T15, docs/updates.md), if this build has one. */
static char *
running_build (void)
{
    g_autofree char *text = NULL;
    g_auto(GStrv) lines = NULL;

    if (!g_file_get_contents ("/usr/lib/os-release", &text, NULL, NULL))
        return NULL;
    lines = g_strsplit (text, "\n", -1);
    for (int i = 0; lines[i] != NULL; i++)
        if (g_str_has_prefix (lines[i], "XEEONOS_BUILD=")) {
            char *v = lines[i] + strlen ("XEEONOS_BUILD=");
            return g_strdup (g_strstrip (g_strdelimit (v, "\"", ' ')));
        }
    return NULL;
}

/* The build code at the end of a technical name: "27.1-2T3" -> "2T3". */
static char *
code_of (const char *version)
{
    const char *dash = version != NULL ? strchr (version, '-') : NULL;
    const char *c;

    if (dash == NULL || !g_ascii_isdigit (dash[1]))
        return NULL;
    for (c = dash + 1; g_ascii_isdigit (*c); c++)
        ;
    if (!g_ascii_isupper (*c) || !g_ascii_isdigit (c[1]))
        return NULL;
    for (c++; g_ascii_isdigit (*c); c++)
        ;
    return *c == '\0' ? g_strdup (dash + 1) : NULL;
}

/* The name people read, the same rule as xctl's version::display:
 * "27.1-2T3" -> "27.1 (testing build)", "27.1.1-1S25" -> "27.1.1",
 * "27.1-2D7" -> "27.1 (development build)", anything else (a name without
 * a build code, 26.12.7) unchanged. */
char *
xe_version_display (const char *version)
{
    g_autofree char *code = code_of (version);
    g_autofree char *base = NULL;
    const char *dash;
    int dots = 0;

    if (version == NULL)
        return g_strdup ("");
    dash = strchr (version, '-');
    base = dash != NULL ? g_strndup (version, dash - version) : g_strdup (version);
    for (const char *c = base; *c; c++) {
        if (*c == '.')
            dots++;
        else if (!g_ascii_isdigit (*c))
            return g_strdup (version);
    }
    if (code == NULL)
        return g_strdup (version);
    if (strchr (code, 'T') != NULL && dots == 1)
        /* Translators: "27.1 (testing build)". */
        return g_strdup_printf (XE_("%s (testing build)"), base);
    if (dots == 2 && strchr (code, 'S') != NULL)
        return g_strdup (base);
    if (strchr (code, 'D') != NULL)
        /* Translators: "27.1 (development build)". */
        return g_strdup_printf (XE_("%s (development build)"), base);
    return g_strdup (version);
}

/* The name with the build number for a testing or development build
 * ("27.1 (testing build), build number 2T3"), the same rule as xctl's
 * version::labeled: two builds of one month would otherwise read the same.
 * A stable version, or a name without a build code, as xe_version_display. */
char *
xe_version_labeled (const char *version)
{
    g_autofree char *name = xe_version_display (version);
    g_autofree char *code = code_of (version);

    if (code == NULL || strchr (code, 'S') != NULL || g_strcmp0 (name, version) == 0)
        return g_steal_pointer (&name);
    /* Translators: "27.1 (testing build), build number 2T3". */
    return g_strdup_printf (XE_("%s, build number %s"), name, code);
}

static gboolean
is_testing (const char *version)
{
    g_autofree char *code = code_of (version);

    return code != NULL && strchr (code, 'T') != NULL;
}

/* The build code of a version: in its name, or on the second line of the
 * note file xctl wrote for it (update-available, update-installed). */
static char *
build_of (const char *version)
{
    const char *files[] = { AVAILABLE, INSTALLED };
    char *code = code_of (version);

    for (guint i = 0; code == NULL && i < G_N_ELEMENTS (files); i++) {
        g_autofree char *text = NULL;
        g_auto(GStrv) lines = NULL;
        if (!g_file_get_contents (files[i], &text, NULL, NULL))
            continue;
        lines = g_strsplit (text, "\n", 3);
        if (lines[0] != NULL && lines[1] != NULL && g_str_equal (g_strstrip (lines[0]), version) &&
            *g_strstrip (lines[1]) != '\0')
            code = g_strdup (lines[1]);
    }
    return code;
}

static char *
read_trimmed (const char *path)
{
    char *text = NULL;

    if (!g_file_get_contents (path, &text, NULL, NULL))
        return NULL;
    /* The version is on the first line (the build code may follow). */
    if (strchr (text, '\n') != NULL)
        *strchr (text, '\n') = '\0';
    g_strstrip (text);
    if (*text == '\0') {
        g_free (text);
        return NULL;
    }
    return text;
}

/* The version installed that waits for a restart, if any. */
static char *
installed_waiting (void)
{
    g_autofree char *running = running_version ();
    char *v = read_trimmed (INSTALLED);

    if (v != NULL && g_str_equal (v, running)) {
        g_free (v);
        return NULL;
    }
    return v;
}

gboolean
xe_update_wants_attention (void)
{
    g_autofree char *installed = installed_waiting ();
    g_autofree char *available = read_trimmed (AVAILABLE);
    g_autofree char *ext = read_trimmed (EXT_AVAILABLE);
    g_autofree char *restart = read_trimmed (EXT_RESTART);

    return installed != NULL || available != NULL || ext != NULL || restart != NULL ||
           xe_unit_running (SERVICE) || xe_unit_running (EXT_SERVICE);
}

char *
xe_update_summary (void)
{
    g_autofree char *installed = installed_waiting ();
    g_autofree char *available = NULL;

    if (xe_unit_running (SERVICE) || xe_unit_running (EXT_SERVICE))
        return g_strdup (XE_("Updating…"));
    if (installed != NULL && is_testing (installed))
        return g_strdup (XE_("The new testing build is ready"));
    if (installed != NULL) {
        g_autofree char *name = xe_version_display (installed);
        return g_strdup_printf (XE_("XeeonOS %s is ready"), name);
    }
    available = read_trimmed (AVAILABLE);
    if (available != NULL && is_testing (available))
        return g_strdup (XE_("A new testing build is available"));
    if (available != NULL) {
        g_autofree char *name = xe_version_display (available);
        return g_strdup_printf (XE_("XeeonOS %s is available"), name);
    }
    if (g_file_test (EXT_AVAILABLE, G_FILE_TEST_EXISTS))
        return g_strdup (XE_("System extension updates available"));
    return g_strdup (XE_("XeeonOS is up to date"));
}

XeUpdateAction
xe_update_action (void)
{
    g_autofree char *installed = NULL;
    g_autofree char *available = NULL;

    if (xe_unit_running (SERVICE) || xe_unit_running (EXT_SERVICE))
        return XE_UPDATE_NONE;
    installed = installed_waiting ();
    if (installed != NULL)
        return XE_UPDATE_RESTART;
    available = read_trimmed (AVAILABLE);
    return available != NULL ? XE_UPDATE_INSTALL : XE_UPDATE_NONE;
}

void
xe_update_install (XeUnitDone done, gpointer data)
{
    xe_unit_start (SERVICE, done, data);
}

/* ---- the dot ---- */

static void
dot_update (GtkWidget *dot)
{
    gtk_widget_set_visible (dot, xe_update_wants_attention ());
}

static void
dot_changed (GFileMonitor *monitor, GFile *file, GFile *other, GFileMonitorEvent event, gpointer dot)
{
    dot_update (GTK_WIDGET (dot));
}

static gboolean
dot_tick (gpointer dot)
{
    dot_update (GTK_WIDGET (dot));
    return G_SOURCE_CONTINUE;
}

static void
dot_watch (GtkWidget *dot, const char *dir)
{
    g_autoptr(GFile) file = g_file_new_for_path (dir);
    GFileMonitor *monitor = g_file_monitor_directory (file, G_FILE_MONITOR_NONE, NULL, NULL);

    if (monitor == NULL)
        return;
    g_signal_connect_object (monitor, "changed", G_CALLBACK (dot_changed), dot, 0);
    g_object_set_data_full (G_OBJECT (dot), dir, monitor, g_object_unref);
}

GtkWidget *
xeeonos_update_dot_new (void)
{
    GtkWidget *dot = gtk_image_new_from_icon_name ("xeeonos-dot-symbolic");
    guint id;

    xe_init ();
    gtk_widget_add_css_class (dot, "accent");
    gtk_widget_set_valign (dot, GTK_ALIGN_CENTER);
    gtk_image_set_pixel_size (GTK_IMAGE (dot), 8);
    gtk_accessible_update_property (GTK_ACCESSIBLE (dot), GTK_ACCESSIBLE_PROPERTY_LABEL,
                                    XE_("An update needs attention"), -1);
    dot_watch (dot, "/var/lib/xeeonos");
    dot_watch (dot, "/run/xeeonos");
    /* The update services start and end without touching those folders
     * at once: look again every few seconds too. */
    id = g_timeout_add_seconds (5, dot_tick, dot);
    g_signal_connect_swapped (dot, "destroy", G_CALLBACK (g_source_remove), GUINT_TO_POINTER (id));
    dot_update (dot);
    return dot;
}

/* ---- texts ---- */

static const char *
channel_name (const char *channel)
{
    if (g_strcmp0 (channel, "stable") == 0)
        return XE_("Stable");
    if (g_strcmp0 (channel, "testing") == 0)
        return XE_("Testing");
    return channel;
}

static char *
version_line (Updates *u)
{
    g_autofree char *current = running_version ();
    g_autofree char *build = running_build ();
    GString *line = g_string_new (NULL);

    g_autofree char *name = xe_version_display (current);

    if (u->channel != NULL)
        /* Translators: "XeeonOS 27.1.1 · Stable channel". */
        g_string_printf (line, XE_("XeeonOS %s · %s channel"), name, channel_name (u->channel));
    else
        g_string_printf (line, "XeeonOS %s", name);
    if (u->state == ST_UP_TO_DATE && u->checked != NULL) {
        g_autofree char *clock = g_date_time_format (u->checked, "%H:%M");
        g_string_append (line, " · ");
        g_string_append_printf (line, XE_("last checked at %s"), clock);
    }
    if (build != NULL) {
        /* The build number on a line of its own. */
        g_string_append_c (line, '\n');
        /* Translators: "Build number 1S25". */
        g_string_append_printf (line, XE_("Build number %s"), build);
    }
    return g_string_free (line, FALSE);
}

static char *
phase_text (Status *s)
{
    if (g_str_equal (s->phase, "check"))
        return g_strdup (XE_("Checking the version…"));
    if (g_str_equal (s->phase, "prepare"))
        return g_strdup (XE_("Comparing with the installed version…"));
    if (g_str_equal (s->phase, "download")) {
        /* "rocm 2/3" -> "rocm (2 of 3)" */
        if (s->item != NULL && *s->item != '\0') {
            g_auto(GStrv) parts = g_strsplit (s->item, " ", -1);
            guint n = g_strv_length (parts);
            if (n >= 2) {
                g_auto(GStrv) count = g_strsplit (parts[n - 1], "/", 2);
                if (g_strv_length (count) == 2) {
                    g_autofree char *name = NULL;
                    g_free (parts[n - 1]);
                    parts[n - 1] = NULL;
                    name = g_strjoinv (" ", parts);
                    /* Translators: "Downloading rocm (2 of 3)…". */
                    return g_strdup_printf (XE_("Downloading %s (%s of %s)…"), name, count[0], count[1]);
                }
            }
        }
        return g_strdup (XE_("Downloading…"));
    }
    if (g_str_equal (s->phase, "verify"))
        return g_strdup (XE_("Checking the files…"));
    if (g_str_equal (s->phase, "install"))
        return g_strdup (XE_("Installing…"));
    return g_strdup ("…");
}

/* "412 MB of 890 MB · about 2 minutes" */
static char *
download_text (Status *s)
{
    GString *text;

    if (s->bytes < 0)
        return NULL;
    text = g_string_new (NULL);
    if (s->total > 0)
        g_string_printf (text, XE_("%d MB of %d MB"), (int) (s->bytes / 1000000), (int) (s->total / 1000000));
    else
        g_string_printf (text, "%d MB", (int) (s->bytes / 1000000));
    if (s->rate > 0 && s->total > 0) {
        gint64 left = (s->total - s->bytes) / s->rate;
        g_string_append (text, " · ");
        if (left < 60)
            g_string_append (text, XE_("less than a minute"));
        else
            g_string_append_printf (text,
                                    g_dngettext (XE_DOMAIN, "about %d minute", "about %d minutes", (gulong) ((left + 30) / 60)),
                                    (int) ((left + 30) / 60));
    }
    return g_string_free (text, FALSE);
}

static const char *
reason_text (const char *why)
{
    if (g_strcmp0 (why, "newer build") == 0)
        return XE_("A newer build is available");
    if (g_strcmp0 (why, "not downloaded") == 0)
        return XE_("Not downloaded yet");
    return why;
}

/* Can the update still be cancelled? Until it starts writing. */
static gboolean
cancellable (Status *s)
{
    if (s == NULL)
        return TRUE;
    return !(g_str_equal (s->phase, "install") || g_str_equal (s->phase, "done") ||
             g_str_equal (s->phase, "failed") || g_str_equal (s->phase, "up-to-date") ||
             g_str_equal (s->phase, "waiting"));
}

/* ---- showing a state ---- */

static void
set_state (Updates *u, State state, const char *version, const char *detail)
{
    char *v = g_strdup (version), *d = g_strdup (detail);

    g_free (u->version);
    g_free (u->detail_text);
    u->version = v;
    u->detail_text = d;
    show (u, state);
}

/* The title of an update: testing builds of the same month have the same
 * name, so they are called "a new testing build" (the notifications say
 * the same, apps/update-notifier). */
static char *
version_title (const char *version, gboolean ready)
{
    g_autofree char *name = xe_version_display (version);

    if (is_testing (version))
        return g_strdup (ready ? XE_("The new testing build is ready") : XE_("A new testing build is available"));
    if (ready)
        return g_strdup_printf (XE_("XeeonOS %s is ready"), name);
    return g_strdup_printf (XE_("XeeonOS %s is available"), name);
}

/* "XeeonOS 27.1 (testing build) · Build number 2T4 · installed now 2T3":
 * the line under the title, with the build numbers. */
static char *
build_line (const char *version, const char *current)
{
    g_autofree char *name = xe_version_display (version);
    g_autofree char *code = build_of (version);
    GString *line = g_string_new (NULL);

    if (is_testing (version))
        g_string_append_printf (line, "XeeonOS %s", name);
    if (code != NULL) {
        if (line->len > 0)
            g_string_append (line, " · ");
        g_string_append_printf (line, XE_("Build number %s"), code);
    }
    if (current != NULL) {
        g_autofree char *now = xe_version_display (current);
        g_autofree char *now_code = running_build ();
        if (line->len > 0)
            g_string_append (line, " · ");
        if (now_code != NULL && g_str_equal (now, name))
            /* Translators: "installed now 2T3" (the build number). */
            g_string_append_printf (line, XE_("installed now %s"), now_code);
        else if (now_code != NULL)
            /* Translators: "installed now XeeonOS 27.1.1, 1S25". */
            g_string_append_printf (line, XE_("installed now XeeonOS %s, %s"), now, now_code);
        else
            /* Translators: "installed now XeeonOS 26.12.7". */
            g_string_append_printf (line, XE_("installed now XeeonOS %s"), now);
    }
    if (line->len == 0) {
        g_string_free (line, TRUE);
        return NULL;
    }
    return g_string_free (line, FALSE);
}

static void
show (Updates *u, State state)
{
    g_autofree char *line = NULL;
    g_autofree char *current = running_version ();
    g_autofree char *title = NULL;
    const char *text = NULL;
    g_autofree char *text_owned = NULL;
    const char *button = NULL;
    const char *icon = "software-update-available-symbolic";
    g_autofree char *detail = NULL;
    gboolean busy;

    u->state = state;
    line = version_line (u);
    switch (state) {
    case ST_CHECKING:
        title = g_strdup (XE_("Looking for updates…"));
        text = line;
        break;
    case ST_UP_TO_DATE:
        title = g_strdup (XE_("XeeonOS is up to date"));
        text = line;
        button = XE_("Check for Updates");
        icon = UP_TO_DATE;
        break;
    case ST_SYSTEM:
        title = version_title (u->version, FALSE);
        detail = build_line (u->version, current);
        if (u->switch_to != NULL)
            /* Translators: "Installing it moves this computer to the Testing channel. ..." */
            text_owned = g_strdup_printf (XE_("Installing it moves this computer to the %s channel. It installs while you use the computer and starts with the next restart."), channel_name (u->switch_to));
        else
            text_owned = g_strdup (XE_("It installs while you use the computer and starts with the next restart, together with the system extensions turned on."));
        button = XE_("_Install");
        break;
    case ST_EXTENSIONS:
        title = g_strdup (XE_("System extension updates available"));
        text_owned = g_strdup_printf (XE_("New builds for XeeonOS %s."), current);
        button = XE_("_Update System Extensions");
        icon = "application-x-addon-symbolic";
        break;
    case ST_INSTALLING:
        if (u->extensions_kind) {
            title = g_strdup (XE_("Updating system extensions…"));
            icon = "application-x-addon-symbolic";
        } else if (u->version != NULL) {
            g_autofree char *name = xe_version_display (u->version);
            title = g_strdup_printf (XE_("Downloading XeeonOS %s"), name);
        } else {
            title = g_strdup (XE_("Updating XeeonOS…"));
        }
        text = XE_("You can keep using the computer, and close Settings too. When it is done, a restart is enough.");
        break;
    case ST_DONE_SYSTEM:
        title = version_title (u->version, TRUE);
        detail = build_line (u->version, NULL);
        text = XE_("Restart the computer to start using it.");
        button = XE_("_Restart Now");
        icon = "system-reboot-symbolic";
        break;
    case ST_DONE_EXT:
        title = g_strdup (XE_("System extensions updated"));
        if (u->items == NULL || u->items->len == 0) {
            text = XE_("They are already in use.");
            button = XE_("Check for Updates");
            icon = UP_TO_DATE;
        } else {
            g_autofree char *names = NULL;
            g_ptr_array_add (u->items, NULL);
            names = g_strjoinv (", ", (char **) u->items->pdata);
            g_ptr_array_remove_index (u->items, u->items->len - 1);
            text_owned = g_strdup_printf (XE_("Restart the computer to use the new build of: %s."), names);
            button = XE_("_Restart Now");
            icon = "system-reboot-symbolic";
        }
        break;
    case ST_WAITING:
        {
            g_autofree char *name = xe_version_display (u->version);
            title = g_strdup_printf (XE_("XeeonOS %s cannot be installed yet"), name);
        }
        text_owned = g_strdup_printf (XE_("The system extensions turned on (%s) are not ready for this version yet: they usually follow shortly. Try again later."), u->detail_text ? u->detail_text : "");
        button = XE_("_Try Again");
        break;
    case ST_FAILED:
        title = g_strdup (XE_("The update did not work"));
        text = XE_("Nothing was changed on the system.");
        button = XE_("_Try Again");
        icon = "dialog-warning-symbolic";
        break;
    }

    gtk_image_set_from_icon_name (u->icon, icon);
    gtk_label_set_label (u->title, title);
    if (detail != NULL) {
        g_autofree char *both = g_strdup_printf ("%s\n%s", detail, text_owned ? text_owned : (text ? text : ""));
        gtk_label_set_label (u->text, both);
    } else {
        gtk_label_set_label (u->text, text_owned ? text_owned : text);
    }
    /* Changed channel, but its newest build is older than this one. */
    if (state == ST_UP_TO_DATE && u->older != NULL && u->older_channel != NULL) {
        /* Translators: "You chose the Stable channel, but its latest version is older than this build. You will move to it as soon as a newer one comes out." */
        g_autofree char *note = g_strdup_printf (XE_("You chose the %s channel, but its latest version is older than this build. You will move to it as soon as a newer one comes out."), channel_name (u->older_channel));
        gtk_label_set_label (u->note, note);
        gtk_widget_set_visible (gtk_widget_get_parent (GTK_WIDGET (u->note)), TRUE);
    } else {
        gtk_widget_set_visible (gtk_widget_get_parent (GTK_WIDGET (u->note)), FALSE);
    }
    gtk_widget_set_visible (GTK_WIDGET (u->main), button != NULL);
    if (button != NULL)
        gtk_button_set_label (u->main, button);
    if (state == ST_SYSTEM || state == ST_EXTENSIONS || state == ST_DONE_SYSTEM ||
        (state == ST_DONE_EXT && button != NULL && strstr (button, "_R") != NULL))
        gtk_widget_add_css_class (GTK_WIDGET (u->main), "suggested-action");
    else
        gtk_widget_remove_css_class (GTK_WIDGET (u->main), "suggested-action");

    busy = state == ST_CHECKING || state == ST_INSTALLING;
    gtk_widget_set_visible (GTK_WIDGET (u->spinner), busy);
    gtk_widget_set_visible (GTK_WIDGET (u->progress), FALSE);
    gtk_progress_bar_set_fraction (u->progress, 0);
    gtk_widget_set_visible (GTK_WIDGET (u->cancel), state == ST_INSTALLING);
    gtk_widget_set_sensitive (GTK_WIDGET (u->cancel), TRUE);
    gtk_widget_set_visible (GTK_WIDGET (u->phase), state == ST_INSTALLING);
    gtk_label_set_label (u->phase, XE_("Starting…"));
    gtk_widget_set_visible (GTK_WIDGET (u->detail), state == ST_FAILED && u->detail_text != NULL);
    if (state == ST_FAILED && u->detail_text != NULL)
        gtk_label_set_label (u->detail, u->detail_text);

    /* Release notes exist for stable versions (27.1.1-1S25) only. */
    if ((state == ST_SYSTEM || state == ST_DONE_SYSTEM) && u->version != NULL &&
        !is_testing (u->version) && strchr (u->version, 'D') == NULL) {
        g_autofree char *uri = g_strconcat (RELEASES, u->version, NULL);
        gtk_link_button_set_uri (u->notes, uri);
        gtk_widget_set_visible (GTK_WIDGET (u->notes), TRUE);
    } else {
        gtk_widget_set_visible (GTK_WIDGET (u->notes), FALSE);
    }

    xe_clear_group (u->list);
    if (state == ST_EXTENSIONS && u->items != NULL) {
        for (guint i = 0; i < u->items->len; i++) {
            g_auto(GStrv) parts = g_strsplit (g_ptr_array_index (u->items, i), "\t", 2);
            adw_preferences_group_add (u->list,
                                       xe_row (parts[0], reason_text (parts[1]), "application-x-addon-symbolic"));
        }
    }
    gtk_widget_set_visible (GTK_WIDGET (u->list), state == ST_EXTENSIONS && u->items != NULL && u->items->len > 0);
}

/* ---- following an update ---- */

static void
progress_from (Updates *u, Status *s)
{
    g_autofree char *what = NULL;
    g_autofree char *dl = NULL;
    gboolean bar;

    if (s == NULL) {
        gtk_label_set_label (u->phase, XE_("Starting…"));
        return;
    }
    if (s->version != NULL && *s->version != '\0' && u->version == NULL && !u->extensions_kind) {
        u->version = g_strdup (s->version);
        show (u, ST_INSTALLING);
    }
    what = phase_text (s);
    bar = g_str_equal (s->phase, "download") && s->percent >= 0;
    gtk_widget_set_visible (GTK_WIDGET (u->spinner), !bar);
    gtk_widget_set_visible (GTK_WIDGET (u->progress), bar);
    if (bar) {
        g_autofree char *with = g_strdup_printf ("%s %d%%", what, s->percent);
        gtk_progress_bar_set_fraction (u->progress, s->percent / 100.0);
        gtk_label_set_label (u->phase, with);
    } else {
        gtk_label_set_label (u->phase, what);
    }
    dl = g_str_equal (s->phase, "download") ? download_text (s) : NULL;
    gtk_widget_set_visible (GTK_WIDGET (u->detail), dl != NULL);
    if (dl != NULL)
        gtk_label_set_label (u->detail, dl);
}

/* The state an update ends in (FALSE: still running). */
static gboolean
finished (Updates *u, Status *s)
{
    if (g_str_equal (s->phase, "done")) {
        if (!u->extensions_kind) {
            set_state (u, ST_DONE_SYSTEM, s->version, NULL);
        } else {
            g_auto(GStrv) names = g_strsplit_set (s->detail ? s->detail : "", " \t", -1);
            g_clear_pointer (&u->items, g_ptr_array_unref);
            u->items = g_ptr_array_new_with_free_func (g_free);
            for (int i = 0; names[i] != NULL; i++)
                if (*names[i] != '\0')
                    g_ptr_array_add (u->items, g_strdup (names[i]));
            show (u, ST_DONE_EXT);
        }
        return TRUE;
    }
    if (g_str_equal (s->phase, "up-to-date")) {
        show (u, ST_UP_TO_DATE);
        return TRUE;
    }
    if (g_str_equal (s->phase, "failed")) {
        set_state (u, ST_FAILED, NULL, s->detail);
        return TRUE;
    }
    if (g_str_equal (s->phase, "waiting")) {
        set_state (u, ST_WAITING, s->version, s->detail);
        return TRUE;
    }
    return FALSE;
}

static gboolean
follow_tick (gpointer data)
{
    Updates *u = data;
    g_autoptr(Status) s = NULL;
    const char *unit = u->extensions_kind ? EXT_SERVICE : SERVICE;

    if (u->state != ST_INSTALLING) {
        u->follow_id = 0;
        return G_SOURCE_REMOVE;
    }
    u->ticks++;
    s = read_status (u->since);
    if (s != NULL && finished (u, s)) {
        u->follow_id = 0;
        return G_SOURCE_REMOVE;
    }
    progress_from (u, s);
    gtk_widget_set_visible (GTK_WIDGET (u->cancel), cancellable (s));
    /* The service ended without saying how (killed, crashed): every 2
     * seconds, after the first 10. */
    if (u->ticks > 20 && u->ticks % 4 == 0 && !xe_unit_running (unit)) {
        g_autofree char *why = g_strdup_printf (XE_("The update stopped (see journalctl -u %s)."), unit);
        set_state (u, ST_FAILED, NULL, why);
        u->follow_id = 0;
        return G_SOURCE_REMOVE;
    }
    return G_SOURCE_CONTINUE;
}

static void
follow (Updates *u)
{
    u->ticks = 0;
    if (u->follow_id == 0)
        u->follow_id = g_timeout_add (500, follow_tick, u);
}

static void
started (gboolean ok, const char *error, gpointer data)
{
    Updates *u = g_object_get_data (G_OBJECT (data), "xe-updates");

    if (!ok)
        set_state (u, ST_FAILED, NULL, error);
    g_object_unref (u->page);
}

static void
install (Updates *u, gboolean extensions)
{
    u->extensions_kind = extensions;
    u->since = g_get_real_time () / G_USEC_PER_SEC;
    if (extensions)
        g_clear_pointer (&u->version, g_free);
    show (u, ST_INSTALLING);
    follow (u);
    xe_unit_start (extensions ? EXT_SERVICE : SERVICE, started, g_object_ref (u->page));
}

static void
stopped (gboolean ok, const char *error, gpointer data)
{
    Updates *u = g_object_get_data (G_OBJECT (data), "xe-updates");

    if (ok) {
        u->state = ST_CHECKING;
        check (u);
    } else {
        gtk_widget_set_sensitive (GTK_WIDGET (u->cancel), TRUE);
        xe_toast (GTK_WIDGET (u->cancel), error);
    }
    g_object_unref (u->page);
}

static void
cancel_clicked (Updates *u)
{
    g_autoptr(Status) s = read_status (0);

    if (u->state != ST_INSTALLING || !cancellable (s))
        return;
    gtk_widget_set_sensitive (GTK_WIDGET (u->cancel), FALSE);
    xe_unit_stop (u->extensions_kind ? EXT_SERVICE : SERVICE, stopped, g_object_ref (u->page));
}

/* ---- checking ---- */

/* xctl writes the names people read ("27.1 (testing build), build number
 * 2T4"): back to a name with the code in it ("27.1-2T4"), which
 * xe_version_display and build_of understand. Technical names (development
 * builds) come back unchanged. */
static char *
from_readable (const char *text)
{
    g_autofree char *name = g_strdup (text);
    g_autofree char *code = NULL;
    char *at = strstr (name, ", build number ");
    char *paren;

    g_strchomp (name);
    if (g_str_has_suffix (name, ","))
        name[strlen (name) - 1] = '\0';
    if ((at = strstr (name, ", build number ")) != NULL) {
        code = g_strdup (at + strlen (", build number "));
        *at = '\0';
    }
    paren = strstr (name, " (");
    if (paren == NULL && strchr (name, '-') != NULL)
        return g_strdup (name);         /* a technical name (development build) */
    if (paren != NULL)
        *paren = '\0';
    if (code != NULL)
        return g_strdup_printf ("%s-%s", name, code);
    return g_strdup (name);
}

/* "XeeonOS 26.12.2, build number 1S26, is available (running: ...)" -> "26.12.2-1S26" */
static char *
parse_line (const char *out, const char *marker)
{
    g_auto(GStrv) lines = g_strsplit (out, "\n", -1);

    for (int i = 0; lines[i] != NULL; i++) {
        const char *at;
        if (!g_str_has_prefix (lines[i], "XeeonOS "))
            continue;
        at = strstr (lines[i], marker);
        if (at != NULL) {
            g_autofree char *text = g_strndup (lines[i] + strlen ("XeeonOS "), at - lines[i] - strlen ("XeeonOS "));
            return from_readable (text);
        }
    }
    return NULL;
}

static void
ext_checked (gboolean ok, const char *out, const char *err, gpointer data)
{
    Updates *u = g_object_get_data (G_OBJECT (data), "xe-updates");
    g_auto(GStrv) lines = g_strsplit (out, "\n", -1);

    g_clear_pointer (&u->items, g_ptr_array_unref);
    u->items = g_ptr_array_new_with_free_func (g_free);
    /* "Extension rocm: can be updated (newer build)" */
    for (int i = 0; lines[i] != NULL; i++) {
        const char *rest, *colon;
        if (!g_str_has_prefix (lines[i], "Extension "))
            continue;
        rest = lines[i] + strlen ("Extension ");
        colon = strstr (rest, ": can be updated (");
        if (colon != NULL) {
            g_autofree char *name = g_strndup (rest, colon - rest);
            g_autofree char *why = g_strdup (colon + strlen (": can be updated ("));
            char *close = strrchr (why, ')');
            if (close != NULL)
                *close = '\0';
            g_ptr_array_add (u->items, g_strdup_printf ("%s\t%s", name, why));
        }
    }
    g_clear_pointer (&u->checked, g_date_time_unref);
    u->checked = g_date_time_new_now_local ();
    show (u, u->items->len > 0 ? ST_EXTENSIONS : ST_UP_TO_DATE);
    g_object_unref (u->page);
}

static void
checked (gboolean ok, const char *out, const char *err, gpointer data)
{
    Updates *u = g_object_get_data (G_OBJECT (data), "xe-updates");
    g_autofree char *installed = NULL;
    g_autofree char *available = NULL;

    if (!ok) {
        g_autofree char *why = xe_error_text (err, XE_("Could not look for updates."));
        set_state (u, ST_FAILED, NULL, why);
        gtk_label_set_label (u->title, XE_("Could not look for updates"));
        gtk_label_set_label (u->text, XE_("Check the connection to the internet, then try again."));
        g_object_unref (u->page);
        return;
    }
    installed = parse_line (out, " is installed");
    available = parse_line (out, " is available");
    /* Channel changes (xctl update, docs/updates.md):
     * "Change of channel: from stable to testing."
     * "The source has XeeonOS 27.1.2, build number 1S26, which is older than the running ..."
     * "The channel is now stable, but its latest build is older: ..." */
    g_clear_pointer (&u->switch_to, g_free);
    g_clear_pointer (&u->older, g_free);
    g_clear_pointer (&u->older_channel, g_free);
    {
        g_auto(GStrv) lines = g_strsplit (out, "\n", -1);
        for (int i = 0; lines[i] != NULL; i++) {
            const char *l = lines[i], *at;
            if (g_str_has_prefix (l, "Change of channel: from ") && (at = strstr (l, " to ")) != NULL) {
                const char *end = strchr (at + 4, '.');
                if (end != NULL)
                    u->switch_to = g_strndup (at + 4, end - (at + 4));
            } else if (g_str_has_prefix (l, "The source has XeeonOS ") && strstr (l, " older than the running ") != NULL) {
                u->older = g_strdup ("yes");
            } else if (g_str_has_prefix (l, "The channel is now ") && (at = strchr (l + strlen ("The channel is now "), ',')) != NULL) {
                u->older_channel = g_strndup (l + strlen ("The channel is now "), at - l - strlen ("The channel is now "));
            }
        }
    }
    if (installed != NULL) {
        set_state (u, ST_DONE_SYSTEM, installed, NULL);
    } else if (available != NULL) {
        set_state (u, ST_SYSTEM, available, NULL);
    } else {
        /* Errors here (e.g. a development build) count as nothing to do. */
        const char *argv[] = { XE_XCTL, "update", "--extensions", "--check", NULL };
        xe_run (argv, NULL, ext_checked, g_object_ref (u->page));
    }
    g_object_unref (u->page);
}

static void
check (Updates *u)
{
    const char *argv[] = { XE_XCTL, "update", "--check", NULL };
    g_autofree char *waiting = NULL;

    if (u->state == ST_INSTALLING)
        return;
    waiting = installed_waiting ();
    if (waiting != NULL) {
        set_state (u, ST_DONE_SYSTEM, waiting, NULL);
        return;
    }
    show (u, ST_CHECKING);
    xe_run (argv, NULL, checked, g_object_ref (u->page));
}

static void
main_clicked (Updates *u)
{
    switch (u->state) {
    case ST_SYSTEM:
        install (u, FALSE);
        break;
    case ST_EXTENSIONS:
        install (u, TRUE);
        break;
    case ST_DONE_SYSTEM:
        xe_reboot ();
        break;
    case ST_DONE_EXT:
        if (u->items != NULL && u->items->len > 0)
            xe_reboot ();
        else
            check (u);
        break;
    default:
        check (u);
    }
}

/* Where the page opens: an update running, a new version waiting for the
 * restart, or a fresh check. */
static void
start (Updates *u)
{
    g_autofree char *waiting = NULL;
    g_autofree char *current = NULL;
    g_autoptr(Status) s = NULL;

    if (u->state == ST_INSTALLING)
        return;
    if (xe_unit_running (SERVICE) || xe_unit_running (EXT_SERVICE)) {
        u->extensions_kind = !xe_unit_running (SERVICE);
        u->since = 0;
        g_clear_pointer (&u->version, g_free);
        show (u, ST_INSTALLING);
        follow (u);
        return;
    }
    waiting = installed_waiting ();
    if (waiting != NULL) {
        set_state (u, ST_DONE_SYSTEM, waiting, NULL);
        return;
    }
    current = running_version ();
    s = read_status (0);
    if (s != NULL && g_str_equal (s->phase, "done") && s->version != NULL && *s->version != '\0' &&
        !g_str_equal (s->version, current)) {
        set_state (u, ST_DONE_SYSTEM, s->version, NULL);
        return;
    }
    /* Checked a moment ago: keep the answer. */
    if (u->checked != NULL && u->state != ST_CHECKING && u->state != ST_FAILED) {
        g_autoptr(GDateTime) now = g_date_time_new_now_local ();
        if (g_date_time_difference (now, u->checked) < 5 * G_TIME_SPAN_MINUTE)
            return;
    }
    check (u);
}

/* ---- preferences ---- */

typedef struct {
    Updates *u;
    GtkWidget *row;
    char *channel;
} Applying;

static void
prefs_from_state (JsonObject *state, gpointer data)
{
    Updates *u = g_object_get_data (G_OBJECT (data), "xe-updates");
    const char *channel = xe_str (state, "channel");
    const char *interval = xe_str (state, "check_interval");

    u->applying = TRUE;
    g_free (u->channel);
    u->channel = g_strdup (channel);
    g_free (u->interval);
    u->interval = g_strdup (interval ? interval : "1d");
    adw_combo_row_set_selected (u->channel_row, g_strcmp0 (channel, "testing") == 0 ? 1 : 0);
    gtk_widget_set_sensitive (GTK_WIDGET (u->channel_row), channel != NULL);
    adw_switch_row_set_active (u->auto_row, g_strcmp0 (u->interval, "off") != 0);
    if (g_strcmp0 (u->interval, "6h") == 0)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (u->auto_row), XE_("Every 6 hours, with a notification when a new version is out."));
    else if (g_strcmp0 (u->interval, "7d") == 0)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (u->auto_row), XE_("Every week, with a notification when a new version is out."));
    else
        adw_action_row_set_subtitle (ADW_ACTION_ROW (u->auto_row), XE_("Every day, with a notification when a new version is out."));
    u->applying = FALSE;
    /* The texts at the top name the channel. */
    if (u->state == ST_CHECKING || u->state == ST_UP_TO_DATE) {
        g_autofree char *line = version_line (u);
        gtk_label_set_label (u->text, line);
    }
    g_object_unref (u->page);
}

static void
applied (gboolean ok, const char *out, const char *err, gpointer data)
{
    Applying *a = data;
    Updates *u = a->u;

    gtk_widget_set_sensitive (a->row, TRUE);
    if (ok) {
        xe_toast (a->row, XE_("Saved"));
        if (a->channel != NULL) {
            g_free (u->channel);
            u->channel = g_strdup (a->channel);
            g_clear_pointer (&u->checked, g_date_time_unref);
            check (u);
        }
    } else if (!xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_toast (a->row, why);
    }
    /* Show what is in place now (back to it if it failed). */
    xe_state (prefs_from_state, g_object_ref (u->page));
    g_object_unref (u->page);
    g_free (a->channel);
    g_free (a);
}

static void
channel_changed (Updates *u)
{
    const char *names[] = { "stable", "testing" };
    guint i = adw_combo_row_get_selected (u->channel_row);
    Applying *a;

    if (u->applying || i > 1 || g_strcmp0 (u->channel, names[i]) == 0)
        return;
    a = g_new0 (Applying, 1);
    a->u = u;
    a->row = GTK_WIDGET (u->channel_row);
    a->channel = g_strdup (names[i]);
    gtk_widget_set_sensitive (a->row, FALSE);
    {
        const char *args[] = { "channel", "set", names[i], NULL };
        g_object_ref (u->page);
        xe_admin (args, NULL, applied, a);
    }
}

static void
auto_changed (Updates *u)
{
    gboolean on = adw_switch_row_get_active (u->auto_row);
    const char *args[] = { "update", "--set-check-interval", on ? "1d" : "off", NULL };
    Applying *a;

    if (u->applying || on == (g_strcmp0 (u->interval, "off") != 0))
        return;
    a = g_new0 (Applying, 1);
    a->u = u;
    a->row = GTK_WIDGET (u->auto_row);
    gtk_widget_set_sensitive (a->row, FALSE);
    g_object_ref (u->page);
    xe_admin (args, NULL, applied, a);
}

/* ---- the page ---- */

static void
updates_free (Updates *u)
{
    if (u->follow_id != 0)
        g_source_remove (u->follow_id);
    g_free (u->version);
    g_free (u->detail_text);
    g_free (u->channel);
    g_free (u->interval);
    g_clear_pointer (&u->items, g_ptr_array_unref);
    g_clear_pointer (&u->checked, g_date_time_unref);
    g_free (u->older);
    g_free (u->older_channel);
    g_free (u->switch_to);
    g_free (u);
}

static void
showing (Updates *u)
{
    start (u);
    xe_state (prefs_from_state, g_object_ref (u->page));
}

static GtkWidget *
label_new (const char *css, gboolean wrap)
{
    GtkWidget *label = gtk_label_new (NULL);

    gtk_label_set_wrap (GTK_LABEL (label), wrap);
    gtk_label_set_justify (GTK_LABEL (label), GTK_JUSTIFY_CENTER);
    if (css != NULL)
        gtk_widget_add_css_class (label, css);
    return label;
}

AdwNavigationPage *
xe_updates_page_new (void)
{
    Updates *u = g_new0 (Updates, 1);
    AdwPreferencesPage *prefs;
    GtkWidget *group, *box, *column, *w;
    GtkStringList *channels;

    u->page = xe_page_new (XE_("Updates"), "xeeonos-updates", &prefs);
    g_object_set_data_full (G_OBJECT (u->page), "xe-updates", u, (GDestroyNotify) updates_free);

    /* The state, at the top, centred. */
    group = adw_preferences_group_new ();
    box = gtk_box_new (GTK_ORIENTATION_VERTICAL, 12);
    gtk_widget_set_margin_top (box, 18);
    gtk_widget_set_margin_bottom (box, 12);
    w = gtk_image_new ();
    gtk_image_set_pixel_size (GTK_IMAGE (w), 96);
    gtk_widget_add_css_class (w, "dimmed");
    u->icon = GTK_IMAGE (w);
    gtk_box_append (GTK_BOX (box), w);
    w = label_new ("title-1", TRUE);
    u->title = GTK_LABEL (w);
    gtk_box_append (GTK_BOX (box), w);
    w = label_new (NULL, TRUE);
    u->text = GTK_LABEL (w);
    gtk_box_append (GTK_BOX (box), w);
    /* After a change of channel, when that channel is older (see show). */
    {
        GtkWidget *card = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 12);
        gtk_widget_add_css_class (card, "card");
        gtk_widget_set_margin_top (card, 6);
        gtk_widget_set_halign (card, GTK_ALIGN_CENTER);
        gtk_widget_set_size_request (card, 420, -1);
        w = gtk_image_new_from_icon_name ("dialog-information-symbolic");
        gtk_widget_set_valign (w, GTK_ALIGN_START);
        g_object_set (w, "margin-start", 12, "margin-top", 14, NULL);
        gtk_box_append (GTK_BOX (card), w);
        w = label_new (NULL, TRUE);
        gtk_label_set_justify (GTK_LABEL (w), GTK_JUSTIFY_LEFT);
        gtk_label_set_xalign (GTK_LABEL (w), 0);
        gtk_widget_set_hexpand (w, TRUE);
        g_object_set (w, "margin-top", 12, "margin-bottom", 12, "margin-end", 12, NULL);
        gtk_box_append (GTK_BOX (card), w);
        gtk_widget_set_visible (card, FALSE);
        u->note = GTK_LABEL (w);
        gtk_box_append (GTK_BOX (box), card);
    }

    column = gtk_box_new (GTK_ORIENTATION_VERTICAL, 12);
    gtk_widget_set_halign (column, GTK_ALIGN_CENTER);
    gtk_widget_set_size_request (column, 360, -1);
    gtk_widget_set_margin_top (column, 6);
    w = adw_spinner_new ();
    gtk_widget_set_size_request (w, 32, 32);
    gtk_widget_set_halign (w, GTK_ALIGN_CENTER);
    u->spinner = ADW_SPINNER (w);
    gtk_box_append (GTK_BOX (column), w);
    w = gtk_progress_bar_new ();
    u->progress = GTK_PROGRESS_BAR (w);
    gtk_box_append (GTK_BOX (column), w);
    w = label_new ("dimmed", TRUE);
    u->phase = GTK_LABEL (w);
    gtk_box_append (GTK_BOX (column), w);
    w = label_new ("caption", TRUE);
    gtk_widget_add_css_class (w, "dimmed");
    gtk_label_set_selectable (GTK_LABEL (w), TRUE);
    u->detail = GTK_LABEL (w);
    gtk_box_append (GTK_BOX (column), w);
    w = gtk_link_button_new_with_label ("", XE_("What is new in this version"));
    u->notes = GTK_LINK_BUTTON (w);
    gtk_box_append (GTK_BOX (column), w);
    w = gtk_button_new ();
    gtk_button_set_use_underline (GTK_BUTTON (w), TRUE);
    gtk_widget_set_halign (w, GTK_ALIGN_CENTER);
    gtk_widget_add_css_class (w, "pill");
    u->main = GTK_BUTTON (w);
    g_signal_connect_swapped (w, "clicked", G_CALLBACK (main_clicked), u);
    gtk_box_append (GTK_BOX (column), w);
    w = gtk_button_new_with_mnemonic (XE_("_Cancel"));
    gtk_widget_set_halign (w, GTK_ALIGN_CENTER);
    gtk_widget_add_css_class (w, "pill");
    u->cancel = GTK_BUTTON (w);
    g_signal_connect_swapped (w, "clicked", G_CALLBACK (cancel_clicked), u);
    gtk_box_append (GTK_BOX (column), w);
    gtk_box_append (GTK_BOX (box), column);
    adw_preferences_group_add (ADW_PREFERENCES_GROUP (group), box);
    adw_preferences_page_add (prefs, ADW_PREFERENCES_GROUP (group));

    /* New builds of extensions, when there are. */
    u->list = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_page_add (prefs, u->list);

    /* Preferences. */
    u->prefs_group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (u->prefs_group, XE_("Settings"));
    adw_preferences_group_set_description (u->prefs_group, XE_("Changing them asks for the password of an administrator."));
    channels = gtk_string_list_new (NULL);
    gtk_string_list_append (channels, XE_("Stable"));
    gtk_string_list_append (channels, XE_("Testing"));
    w = adw_combo_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (w), XE_("_Channel"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (w), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (w), XE_("Stable: tested versions, every two weeks. Testing: what comes next."));
    adw_combo_row_set_model (ADW_COMBO_ROW (w), G_LIST_MODEL (channels));
    g_object_unref (channels);
    u->channel_row = ADW_COMBO_ROW (w);
    g_signal_connect_swapped (w, "notify::selected", G_CALLBACK (channel_changed), u);
    adw_preferences_group_add (u->prefs_group, w);
    w = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (w), XE_("Check _Automatically"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (w), TRUE);
    u->auto_row = ADW_SWITCH_ROW (w);
    g_signal_connect_swapped (w, "notify::active", G_CALLBACK (auto_changed), u);
    adw_preferences_group_add (u->prefs_group, w);
    adw_preferences_page_add (prefs, u->prefs_group);

    u->state = ST_CHECKING;
    show (u, ST_CHECKING);
    g_signal_connect_swapped (u->page, "showing", G_CALLBACK (showing), u);
    return u->page;
}
