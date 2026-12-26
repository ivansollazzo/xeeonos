/*
 * Privacy & Security > Disk Encryption and > Firewall.
 *
 * Disk Encryption (docs/encryption.md): the data partition is always
 * encrypted; the disk password at startup is `xctl encryption on|off`,
 * changing it `xctl encryption change`, the TPM `xctl encryption tpm
 * on|off`. Passwords go to xctl on its standard input, never on its
 * command line.
 *
 * Firewall (docs/firewall.md): closed to incoming connections, but the
 * ports opened here (`xctl firewall allow|deny <port>/<tcp|udp>`), by the
 * SSH server or by an extension.
 *
 * Copyright 2026 The XeeonOS authors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#include <config.h>

#include <glib/gi18n-lib.h>

#include "xeeonos.h"

/* ---- asking for passwords ---- */

typedef void (*PasswordsDone) (const char *current, const char *new_password, gpointer data);

typedef struct {
    GtkWidget *current;   /* AdwPasswordEntryRow, or NULL */
    GtkWidget *new1;
    GtkWidget *new2;
    AdwAlertDialog *dialog;
    PasswordsDone done;
    gpointer data;
} Passwords;

static void
passwords_check (Passwords *p)
{
    gboolean ok = TRUE;

    if (p->current != NULL && *gtk_editable_get_text (GTK_EDITABLE (p->current)) == '\0')
        ok = FALSE;
    if (p->new1 != NULL) {
        const char *a = gtk_editable_get_text (GTK_EDITABLE (p->new1));
        const char *b = gtk_editable_get_text (GTK_EDITABLE (p->new2));
        if (*a == '\0' || g_strcmp0 (a, b) != 0)
            ok = FALSE;
    }
    adw_alert_dialog_set_response_enabled (p->dialog, "ok", ok);
}

static void
passwords_response (AdwAlertDialog *dialog, const char *response, Passwords *p)
{
    if (g_strcmp0 (response, "ok") == 0)
        p->done (p->current ? gtk_editable_get_text (GTK_EDITABLE (p->current)) : NULL,
                 p->new1 ? gtk_editable_get_text (GTK_EDITABLE (p->new1)) : NULL, p->data);
}

static GtkWidget *
password_row (Passwords *p, GtkWidget *list, const char *title)
{
    GtkWidget *row = adw_password_entry_row_new ();

    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), title);
    g_signal_connect_swapped (row, "changed", G_CALLBACK (passwords_check), p);
    gtk_list_box_append (GTK_LIST_BOX (list), row);
    return row;
}

/* A dialog asking for the current password, a new one (twice), or both. */
static void
ask_passwords (GtkWidget *any, const char *heading, const char *body, const char *action,
               gboolean current, gboolean new_password, PasswordsDone done, gpointer data)
{
    Passwords *p = g_new0 (Passwords, 1);
    GtkWidget *list;

    p->done = done;
    p->data = data;
    p->dialog = ADW_ALERT_DIALOG (adw_alert_dialog_new (heading, body));
    list = gtk_list_box_new ();
    gtk_list_box_set_selection_mode (GTK_LIST_BOX (list), GTK_SELECTION_NONE);
    gtk_widget_add_css_class (list, "boxed-list");
    if (current)
        p->current = password_row (p, list, XE_("Current Password or Recovery Key"));
    if (new_password) {
        p->new1 = password_row (p, list, XE_("New Password"));
        p->new2 = password_row (p, list, XE_("Repeat the New Password"));
    }
    adw_alert_dialog_set_extra_child (p->dialog, list);
    adw_alert_dialog_add_responses (p->dialog, "cancel", XE_("_Cancel"), "ok", action, NULL);
    adw_alert_dialog_set_response_appearance (p->dialog, "ok", ADW_RESPONSE_SUGGESTED);
    adw_alert_dialog_set_default_response (p->dialog, "ok");
    adw_alert_dialog_set_close_response (p->dialog, "cancel");
    adw_alert_dialog_set_response_enabled (p->dialog, "ok", FALSE);
    g_signal_connect_data (p->dialog, "response", G_CALLBACK (passwords_response), p,
                           (GClosureNotify) (void (*) (void)) g_free, 0);
    adw_dialog_present (ADW_DIALOG (p->dialog), any);
}

/* ---- Disk Encryption ---- */

typedef struct {
    AdwNavigationPage *page;
    AdwPreferencesGroup *password_group;
    AdwPreferencesGroup *tpm_group;
    AdwSwitchRow *password_row;
    GtkWidget *change_row;
    GtkWidget *key_row;
    AdwSwitchRow *tpm_row;
    GtkWidget *not_encrypted;
    gboolean loading;
    gboolean password_on;
    gboolean tpm_on;
} Encryption;

static void encryption_refresh (Encryption *e);

/* The recovery key in xctl's answer: 8 groups of 8 letters. */
static char *
recovery_key (const char *out)
{
    g_autoptr(GRegex) re = g_regex_new ("[a-z]{8}(-[a-z]{8}){7}", 0, 0, NULL);
    g_autoptr(GMatchInfo) m = NULL;

    if (g_regex_match (re, out, 0, &m))
        return g_match_info_fetch (m, 0);
    return NULL;
}

static void
key_copy (GtkWidget *button, const char *key)
{
    gdk_clipboard_set_text (gtk_widget_get_clipboard (button), key);
    gtk_button_set_icon_name (GTK_BUTTON (button), "object-select-symbolic");
}

static void
show_recovery_key (GtkWidget *any, const char *key)
{
    AdwDialog *dialog = adw_alert_dialog_new (XE_("Recovery Key"),
                                              XE_("If the disk password is forgotten, this key opens the disk. Write it down and keep it somewhere safe: it is shown only now."));
    GtkWidget *box, *label, *copy;

    box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 6);
    gtk_widget_set_halign (box, GTK_ALIGN_CENTER);
    label = gtk_label_new (key);
    gtk_label_set_selectable (GTK_LABEL (label), TRUE);
    gtk_label_set_wrap (GTK_LABEL (label), TRUE);
    gtk_label_set_wrap_mode (GTK_LABEL (label), PANGO_WRAP_CHAR);
    gtk_widget_add_css_class (label, "monospace");
    gtk_widget_add_css_class (label, "title-4");
    gtk_box_append (GTK_BOX (box), label);
    copy = gtk_button_new_from_icon_name ("edit-copy-symbolic");
    gtk_widget_set_valign (copy, GTK_ALIGN_CENTER);
    gtk_widget_set_tooltip_text (copy, XE_("Copy"));
    gtk_widget_add_css_class (copy, "flat");
    g_signal_connect_data (copy, "clicked", G_CALLBACK (key_copy), g_strdup (key),
                           (GClosureNotify) (void (*) (void)) g_free, 0);
    gtk_box_append (GTK_BOX (box), copy);
    adw_alert_dialog_set_extra_child (ADW_ALERT_DIALOG (dialog), box);
    adw_alert_dialog_add_response (ADW_ALERT_DIALOG (dialog), "close", XE_("I Wrote It Down"));
    adw_dialog_present (dialog, any);
}

static void
encryption_done (gboolean ok, const char *out, const char *err, gpointer data)
{
    Encryption *e = g_object_get_data (G_OBJECT (data), "xe-encryption");
    g_autofree char *key = NULL;

    if (ok) {
        key = recovery_key (out);
        if (key != NULL)
            show_recovery_key (GTK_WIDGET (e->page), key);
        else
            xe_toast (GTK_WIDGET (e->password_group), XE_("Saved"));
    } else if (!xe_cancelled (err)) {
        g_autofree char *why = xe_error_text (err, XE_("It did not work."));
        xe_alert (GTK_WIDGET (e->page), XE_("Nothing was changed"), why);
    }
    encryption_refresh (e);
    g_object_unref (e->page);
}

static void
run_encryption (Encryption *e, const char *const *args, const char *input)
{
    gtk_widget_set_sensitive (GTK_WIDGET (e->password_group), FALSE);
    gtk_widget_set_sensitive (GTK_WIDGET (e->tpm_group), FALSE);
    xe_admin (args, input, encryption_done, g_object_ref (e->page));
}

static void
password_on_given (const char *current, const char *new_password, gpointer data)
{
    const char *args[] = { "encryption", "on", "--password-stdin", NULL };
    g_autofree char *input = g_strconcat (new_password, "\n", NULL);

    run_encryption (data, args, input);
}

static void
password_off_given (const char *current, const char *new_password, gpointer data)
{
    const char *args[] = { "encryption", "off", "--password-stdin", NULL };
    g_autofree char *input = g_strconcat (current, "\n", NULL);

    run_encryption (data, args, input);
}

static void
change_given (const char *current, const char *new_password, gpointer data)
{
    const char *args[] = { "encryption", "change", "--password-stdin", NULL };
    /* A new recovery key only: the same password again. */
    g_autofree char *input = g_strconcat (current, "\n", new_password ? new_password : current, "\n", NULL);

    run_encryption (data, args, input);
}

static void
tpm_on_given (const char *current, const char *new_password, gpointer data)
{
    const char *args[] = { "encryption", "tpm", "on", "--password-stdin", NULL };
    g_autofree char *input = g_strconcat (current, "\n", NULL);

    run_encryption (data, args, input);
}

static void
password_switched (Encryption *e)
{
    gboolean on = adw_switch_row_get_active (e->password_row);

    if (e->loading || on == e->password_on)
        return;
    /* Back to the real state until it changed. */
    e->loading = TRUE;
    adw_switch_row_set_active (e->password_row, e->password_on);
    e->loading = FALSE;
    if (on)
        ask_passwords (GTK_WIDGET (e->page), XE_("Ask for a Password at Startup?"),
                       XE_("The disk password is asked at every start, before anything else. A recovery key is shown once: it opens the disk if the password is forgotten."),
                       XE_("_Turn On"), FALSE, TRUE, password_on_given, e);
    else
        ask_passwords (GTK_WIDGET (e->page), XE_("Start Without a Password?"),
                       XE_("The disk stays encrypted, but it opens by itself: anyone with this computer can read your files. The recovery key stops working."),
                       XE_("_Turn Off"), TRUE, FALSE, password_off_given, e);
}

static void
change_clicked (Encryption *e)
{
    ask_passwords (GTK_WIDGET (e->page), XE_("Change the Disk Password"),
                   XE_("A new recovery key comes with it: the old one stops working."),
                   XE_("_Change"), TRUE, TRUE, change_given, e);
}

static void
key_clicked (Encryption *e)
{
    ask_passwords (GTK_WIDGET (e->page), XE_("New Recovery Key?"),
                   XE_("The old recovery key stops working. The password stays the same."),
                   XE_("_Make a New Key"), TRUE, FALSE, change_given, e);
}

static void
tpm_switched (Encryption *e)
{
    gboolean on = adw_switch_row_get_active (e->tpm_row);

    if (e->loading || on == e->tpm_on)
        return;
    e->loading = TRUE;
    adw_switch_row_set_active (e->tpm_row, e->tpm_on);
    e->loading = FALSE;
    if (on) {
        ask_passwords (GTK_WIDGET (e->page), XE_("Unlock Automatically?"),
                       XE_("The security chip of this computer (TPM) opens the disk by itself, as long as Secure Boot is unchanged. The password and the recovery key keep working."),
                       XE_("_Turn On"), TRUE, FALSE, tpm_on_given, e);
    } else {
        const char *args[] = { "encryption", "tpm", "off", NULL };
        run_encryption (e, args, NULL);
    }
}

static void
encryption_state (JsonObject *state, gpointer data)
{
    Encryption *e = g_object_get_data (G_OBJECT (data), "xe-encryption");
    JsonObject *enc = xe_obj (state, "encryption");
    gboolean encrypted = xe_bool (enc, "encrypted", FALSE);
    gboolean known = enc != NULL && json_object_has_member (enc, "password") &&
                     !json_node_is_null (json_object_get_member (enc, "password"));
    gboolean possible = xe_bool (enc, "tpm_possible", FALSE);

    e->password_on = xe_bool (enc, "password", FALSE);
    e->tpm_on = xe_bool (enc, "tpm", FALSE);
    e->loading = TRUE;
    adw_switch_row_set_active (e->password_row, e->password_on);
    adw_switch_row_set_active (e->tpm_row, e->tpm_on);
    e->loading = FALSE;
    gtk_widget_set_visible (e->not_encrypted, state != NULL && !encrypted);
    gtk_widget_set_visible (GTK_WIDGET (e->password_group), encrypted);
    gtk_widget_set_visible (GTK_WIDGET (e->tpm_group), encrypted);
    gtk_widget_set_sensitive (GTK_WIDGET (e->password_group), known);
    gtk_widget_set_visible (e->change_row, e->password_on);
    gtk_widget_set_visible (e->key_row, e->password_on);
    gtk_widget_set_sensitive (GTK_WIDGET (e->tpm_group), known && e->password_on && (possible || e->tpm_on));
    if (!possible && !e->tpm_on)
        adw_action_row_set_subtitle (ADW_ACTION_ROW (e->tpm_row), XE_("Needs a TPM 2.0 chip and Secure Boot on."));
    else
        adw_action_row_set_subtitle (ADW_ACTION_ROW (e->tpm_row), XE_("Needs the password on and Secure Boot on."));
    g_object_unref (e->page);
}

static void
encryption_refresh (Encryption *e)
{
    xe_state (encryption_state, g_object_ref (e->page));
}

AdwNavigationPage *
xe_encryption_page_new (void)
{
    Encryption *e = g_new0 (Encryption, 1);
    AdwPreferencesPage *prefs;
    AdwPreferencesGroup *group;
    GtkWidget *row;

    e->page = xe_page_new (XE_("Disk Encryption"), "xeeonos-encryption", &prefs);
    g_object_set_data_full (G_OBJECT (e->page), "xe-encryption", e, g_free);
    /* As GNOME\'s own pages: what the page is about, at its top. */
    adw_preferences_page_set_description (prefs, XE_("Your files are always encrypted. With a password, nobody can read them without it, not even with the disk in another computer."));

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    row = adw_action_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("This disk is not encrypted"));
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("It was installed before encryption existed: reinstall to encrypt it."));
    adw_preferences_group_add (group, row);
    e->not_encrypted = GTK_WIDGET (group);
    gtk_widget_set_visible (e->not_encrypted, FALSE);
    adw_preferences_page_add (prefs, group);

    e->password_group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (e->password_group, XE_("Password"));
    adw_preferences_group_set_description (e->password_group, XE_("Changing it asks for the password of an administrator."));
    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Ask for the _Password at Startup"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    adw_action_row_set_subtitle (ADW_ACTION_ROW (row), XE_("The recovery key opens the disk too."));
    e->password_row = ADW_SWITCH_ROW (row);
    g_signal_connect_swapped (row, "notify::active", G_CALLBACK (password_switched), e);
    adw_preferences_group_add (e->password_group, row);
    row = adw_button_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("_Change Password…"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    g_signal_connect_swapped (row, "activated", G_CALLBACK (change_clicked), e);
    e->change_row = row;
    adw_preferences_group_add (e->password_group, row);
    row = adw_button_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("New _Recovery Key…"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    g_signal_connect_swapped (row, "activated", G_CALLBACK (key_clicked), e);
    e->key_row = row;
    adw_preferences_group_add (e->password_group, row);
    adw_preferences_page_add (prefs, e->password_group);

    e->tpm_group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (e->tpm_group, XE_("Unlock With This Computer"));
    adw_preferences_group_set_description (e->tpm_group, XE_("The security chip (TPM) opens the disk by itself, as long as Secure Boot does not change. The password and the recovery key keep working."));
    row = adw_switch_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (row), XE_("Unlock _Automatically"));
    adw_preferences_row_set_use_underline (ADW_PREFERENCES_ROW (row), TRUE);
    e->tpm_row = ADW_SWITCH_ROW (row);
    g_signal_connect_swapped (row, "notify::active", G_CALLBACK (tpm_switched), e);
    adw_preferences_group_add (e->tpm_group, row);
    adw_preferences_page_add (prefs, e->tpm_group);

    g_signal_connect_swapped (e->page, "showing", G_CALLBACK (encryption_refresh), e);
    return e->page;
}

/* ---- Firewall ---- */

typedef struct {
    AdwNavigationPage *page;
    AdwPreferencesGroup *ports;
    GtkWidget *off;
} Firewall;

static void firewall_refresh (Firewall *f);

typedef struct {
    Firewall *f;
    GPtrArray *todo;   /* argv tails still to run: "allow 22/tcp" */
} PortJob;

static void port_next (PortJob *job);

static void
port_done (gboolean ok, const char *out, const char *err, gpointer data)
{
    PortJob *job = data;

    if (!ok) {
        if (!xe_cancelled (err)) {
            g_autofree char *why = xe_error_text (err, XE_("It did not work."));
            xe_alert (GTK_WIDGET (job->f->page), XE_("Could not change the firewall"), why);
        }
        g_ptr_array_set_size (job->todo, 0);
    }
    port_next (job);
}

static void
port_next (PortJob *job)
{
    if (job->todo->len == 0) {
        firewall_refresh (job->f);
        g_object_unref (job->f->page);
        g_ptr_array_unref (job->todo);
        g_free (job);
        return;
    }
    {
        g_autofree char *step = g_ptr_array_steal_index (job->todo, 0);
        g_auto(GStrv) words = g_strsplit (step, " ", 2);
        const char *args[] = { "firewall", words[0], words[1], NULL };
        xe_admin (args, NULL, port_done, job);
    }
}

/* Run "allow|deny <port>/<proto>" steps one after the other. */
static void
ports_change (Firewall *f, const char *verb, const char *number, gboolean tcp, gboolean udp)
{
    PortJob *job = g_new0 (PortJob, 1);

    job->f = f;
    job->todo = g_ptr_array_new_with_free_func (g_free);
    if (tcp)
        g_ptr_array_add (job->todo, g_strdup_printf ("%s %s/tcp", verb, number));
    if (udp)
        g_ptr_array_add (job->todo, g_strdup_printf ("%s %s/udp", verb, number));
    g_object_ref (f->page);
    port_next (job);
}

typedef struct {
    Firewall *f;
    char *number;
    gboolean tcp, udp;
} Closing;

static void
close_confirmed (Closing *c)
{
    ports_change (c->f, "deny", c->number, c->tcp, c->udp);
}

static void
closing_free (Closing *c)
{
    g_free (c->number);
    g_free (c);
}

static void
close_clicked (GtkWidget *button, Firewall *f)
{
    Closing *c = g_new0 (Closing, 1);
    g_autofree char *heading = NULL;

    c->f = f;
    c->number = g_strdup (g_object_get_data (G_OBJECT (button), "xe-number"));
    c->tcp = GPOINTER_TO_INT (g_object_get_data (G_OBJECT (button), "xe-tcp"));
    c->udp = GPOINTER_TO_INT (g_object_get_data (G_OBJECT (button), "xe-udp"));
    g_object_set_data_full (G_OBJECT (f->page), "xe-closing", c, (GDestroyNotify) closing_free);
    heading = g_strdup_printf (XE_("Close Port %s?"), c->number);
    xe_confirm (GTK_WIDGET (f->page), heading, XE_("Other computers will no longer be able to connect to it."),
                XE_("_Close Port"), TRUE, G_CALLBACK (close_confirmed), c);
}

typedef struct {
    Firewall *f;
    GtkWidget *number;
    GtkWidget *proto;
    AdwAlertDialog *dialog;
} Opening;

static void
open_check (Opening *o)
{
    const char *text = gtk_editable_get_text (GTK_EDITABLE (o->number));
    gint64 n = g_ascii_strtoll (text, NULL, 10);
    gboolean digits = *text != '\0';

    for (const char *c = text; *c; c++)
        if (!g_ascii_isdigit (*c))
            digits = FALSE;
    adw_alert_dialog_set_response_enabled (o->dialog, "ok", digits && n > 0 && n < 65536);
}

static void
open_response (AdwAlertDialog *dialog, const char *response, Opening *o)
{
    guint proto = adw_combo_row_get_selected (ADW_COMBO_ROW (o->proto));

    if (g_strcmp0 (response, "ok") == 0)
        ports_change (o->f, "allow", gtk_editable_get_text (GTK_EDITABLE (o->number)), proto != 1, proto != 0);
}

static void
open_clicked (Firewall *f)
{
    Opening *o = g_new0 (Opening, 1);
    GtkWidget *list;
    GtkStringList *protos;

    o->f = f;
    o->dialog = ADW_ALERT_DIALOG (adw_alert_dialog_new (XE_("Open a Port"),
                                                        XE_("Other computers can then connect to this one on it. Open only the ports of programs you trust.")));
    list = gtk_list_box_new ();
    gtk_list_box_set_selection_mode (GTK_LIST_BOX (list), GTK_SELECTION_NONE);
    gtk_widget_add_css_class (list, "boxed-list");
    o->number = adw_entry_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (o->number), XE_("Port Number"));
    adw_entry_row_set_input_purpose (ADW_ENTRY_ROW (o->number), GTK_INPUT_PURPOSE_DIGITS);
    g_signal_connect_swapped (o->number, "changed", G_CALLBACK (open_check), o);
    gtk_list_box_append (GTK_LIST_BOX (list), o->number);
    protos = gtk_string_list_new (NULL);
    gtk_string_list_append (protos, "TCP");
    gtk_string_list_append (protos, "UDP");
    gtk_string_list_append (protos, XE_("TCP and UDP"));
    o->proto = adw_combo_row_new ();
    adw_preferences_row_set_title (ADW_PREFERENCES_ROW (o->proto), XE_("Protocol"));
    adw_combo_row_set_model (ADW_COMBO_ROW (o->proto), G_LIST_MODEL (protos));
    g_object_unref (protos);
    gtk_list_box_append (GTK_LIST_BOX (list), o->proto);
    adw_alert_dialog_set_extra_child (o->dialog, list);
    adw_alert_dialog_add_responses (o->dialog, "cancel", XE_("_Cancel"), "ok", XE_("_Open"), NULL);
    adw_alert_dialog_set_response_appearance (o->dialog, "ok", ADW_RESPONSE_SUGGESTED);
    adw_alert_dialog_set_close_response (o->dialog, "cancel");
    adw_alert_dialog_set_response_enabled (o->dialog, "ok", FALSE);
    g_signal_connect_data (o->dialog, "response", G_CALLBACK (open_response), o,
                           (GClosureNotify) (void (*) (void)) g_free, 0);
    adw_dialog_present (ADW_DIALOG (o->dialog), GTK_WIDGET (f->page));
}

/* Who opened a port, when it is known: the SSH server while it is on
 * (xctl ssh-server), the extension Sharing. Only ports opened by hand get a
 * close button; the others close with what opened them. */
static const char *
port_owner (const char *number, JsonObject *state)
{
    JsonObject *ssh = xe_obj (state, "ssh");

    if (g_str_equal (number, "22")
        && (xe_bool (ssh, "running", FALSE) || xe_bool (ssh, "enabled", FALSE)))
        return XE_("Secure Shell");
    if (g_str_equal (number, "53317"))
        return XE_("Sharing (opened by the extension)");
    return NULL;
}

static void
firewall_state (JsonObject *state, gpointer data)
{
    Firewall *f = g_object_get_data (G_OBJECT (data), "xe-firewall");
    JsonObject *fw = xe_obj (state, "firewall");
    JsonArray *open = xe_arr (fw, "open");
    g_autoptr(GHashTable) protos = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
    g_autoptr(GPtrArray) order = g_ptr_array_new_with_free_func (g_free);
    JsonArray *ext;
    guint shown = 0;

    xe_clear_group (f->ports);
    gtk_widget_set_visible (f->off, fw != NULL && !xe_bool (fw, "active", FALSE));
    /* "22/tcp", "53317/tcp", "53317/udp" -> 22: tcp; 53317: tcp+udp */
    for (guint i = 0; open != NULL && i < json_array_get_length (open); i++) {
        const char *p = json_array_get_string_element (open, i);
        g_auto(GStrv) parts = p ? g_strsplit (p, "/", 2) : NULL;
        guint bits;

        if (parts == NULL || parts[0] == NULL || parts[1] == NULL)
            continue;
        if (!g_hash_table_contains (protos, parts[0]))
            g_ptr_array_add (order, g_strdup (parts[0]));
        bits = GPOINTER_TO_UINT (g_hash_table_lookup (protos, parts[0]));
        bits |= g_str_equal (parts[1], "tcp") ? 1 : 2;
        g_hash_table_insert (protos, g_strdup (parts[0]), GUINT_TO_POINTER (bits));
    }
    for (guint i = 0; i < order->len; i++) {
        const char *number = g_ptr_array_index (order, i);
        guint bits = GPOINTER_TO_UINT (g_hash_table_lookup (protos, number));
        const char *owner = port_owner (number, state);
        g_autofree char *title = g_strdup_printf ("%s %s", number,
                                                  bits == 3 ? XE_("TCP and UDP") : bits == 1 ? "TCP" : "UDP");
        GtkWidget *row = xe_row (title, owner ? owner : XE_("Opened by hand"), NULL);
        GtkWidget *close;

        adw_preferences_group_add (f->ports, row);
        if (owner != NULL)
            continue;
        close = gtk_button_new_from_icon_name ("user-trash-symbolic");
        gtk_widget_set_valign (close, GTK_ALIGN_CENTER);
        gtk_widget_add_css_class (close, "flat");
        gtk_widget_set_tooltip_text (close, XE_("Close Port"));
        g_object_set_data_full (G_OBJECT (close), "xe-number", g_strdup (number), g_free);
        g_object_set_data (G_OBJECT (close), "xe-tcp", GINT_TO_POINTER (bits & 1));
        g_object_set_data (G_OBJECT (close), "xe-udp", GINT_TO_POINTER ((bits & 2) != 0));
        g_signal_connect (close, "clicked", G_CALLBACK (close_clicked), f);
        adw_action_row_add_suffix (ADW_ACTION_ROW (row), close);
    }
    /* What the extensions that are on open (docs/firewall.md): closed by
     * turning the extension off, so no close button here. */
    ext = xe_arr (fw, "extensions");
    for (guint i = 0; ext != NULL && i < json_array_get_length (ext); i++) {
        JsonObject *o = json_array_get_object_element (ext, i);
        JsonArray *ports = xe_arr (o, "ports");
        const char *name = xe_str (o, "name");
        const char *who = NULL;
        g_autoptr(GString) title = g_string_new (NULL);
        g_autofree char *sub = NULL;

        for (guint j = 0; ports != NULL && j < json_array_get_length (ports); j++) {
            const char *p = json_array_get_string_element (ports, j);
            g_auto(GStrv) parts = p ? g_strsplit (p, "/", 2) : NULL;
            g_autofree char *proto = parts && parts[0] && parts[1] ? g_ascii_strup (parts[1], -1) : NULL;

            if (proto == NULL)
                continue;
            if (title->len > 0)
                g_string_append (title, ", ");
            g_string_append_printf (title, "%s %s", parts[0], proto);
        }
        if (name == NULL || title->len == 0)
            continue;
        if (g_str_equal (name, "printing"))
            who = XE_("Printing");
        else if (g_str_equal (name, "scanner"))
            who = XE_("Scanner");
        sub = xe_bool (o, "local", FALSE)
            /* TRANSLATORS: %s is an extension, e.g. "Printing" */
            ? g_strdup_printf (XE_("%s (opened by the extension, local network only)"), who ? who : name)
            : g_strdup_printf (XE_("%s (opened by the extension)"), who ? who : name);
        adw_preferences_group_add (f->ports, xe_row (title->str, sub, NULL));
        shown++;
    }
    if (order->len == 0 && shown == 0)
        adw_preferences_group_add (f->ports, xe_row (XE_("None"), XE_("Nothing can connect to this computer from outside."), NULL));
    g_object_unref (f->page);
}

static void
firewall_refresh (Firewall *f)
{
    xe_state (firewall_state, g_object_ref (f->page));
}

AdwNavigationPage *
xe_firewall_page_new (void)
{
    Firewall *f = g_new0 (Firewall, 1);
    AdwPreferencesPage *prefs;
    AdwPreferencesGroup *group;
    GtkWidget *button, *content;

    f->page = xe_page_new (XE_("Firewall"), "xeeonos-firewall", &prefs);
    g_object_set_data_full (G_OBJECT (f->page), "xe-firewall", f, g_free);
    /* As GNOME\'s own pages: what the page is about, at its top. */
    adw_preferences_page_set_description (prefs, XE_("Closed to connections from other computers, except on the ports open here. Connections that this computer starts always work."));

    group = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_add (group, xe_row (XE_("The firewall is off"),
                                              XE_("Restart the computer: it is turned on at every start."),
                                              "dialog-warning-symbolic"));
    f->off = GTK_WIDGET (group);
    gtk_widget_set_visible (f->off, FALSE);
    adw_preferences_page_add (prefs, group);

    f->ports = ADW_PREFERENCES_GROUP (adw_preferences_group_new ());
    adw_preferences_group_set_title (f->ports, XE_("Open Ports"));
    adw_preferences_group_set_description (f->ports, XE_("Changing them asks for the password of an administrator."));
    content = adw_button_content_new ();
    adw_button_content_set_icon_name (ADW_BUTTON_CONTENT (content), "list-add-symbolic");
    adw_button_content_set_label (ADW_BUTTON_CONTENT (content), XE_("_Open a Port…"));
    adw_button_content_set_use_underline (ADW_BUTTON_CONTENT (content), TRUE);
    button = gtk_button_new ();
    gtk_button_set_child (GTK_BUTTON (button), content);
    gtk_widget_add_css_class (button, "flat");
    g_signal_connect_swapped (button, "clicked", G_CALLBACK (open_clicked), f);
    adw_preferences_group_set_header_suffix (f->ports, button);
    adw_preferences_page_add (prefs, f->ports);

    g_signal_connect_swapped (f->page, "showing", G_CALLBACK (firewall_refresh), f);
    return f->page;
}
