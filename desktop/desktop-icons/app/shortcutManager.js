/* DING: Desktop Icons New Generation for GNOME Shell
 *
 * Adw/Gtk4 Port Copyright (C) 2025 Sundeep Mediratta (smedius@gmail.com)
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, version 3 of the License.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 */

import {Adw, Gdk, Gio, GLib, GObject, Gtk, Pango} from '../dependencies/gi.js';
import {_} from '../dependencies/gettext.js';
import {DefaultShortcuts} from '../dependencies/localFiles.js';

export {ShortcutManager};

const DisplayShortcutRow = GObject.registerClass(
    class DisplayShortcutRow extends Adw.ActionRow {
        constructor({actionname, actionmap, readaccel}) {
            super({});
            this.actionNamed = actionname;
            this.actionMap = actionmap;
            this.readaccel = readaccel;

            this._defaultShortcuts = DefaultShortcuts;
            this.accelLabel = new Gtk.Label({
                label: '',
                xalign: 1,
                css_classes: ['monospace'],
                ellipsize: Pango.EllipsizeMode.END,
                max_width_chars: 28,
                width_chars: 16,
                halign: Gtk.Align.END,
                hexpand: false,
                single_line_mode: true,
            });
            this.add_suffix(this.accelLabel);
            this.updateRow();
        }

        updateRow() {
            const accels = this.readaccel(this.actionNamed);
            let accelList = [];

            if (Array.isArray(accels))
                accelList = accels;
            else if (typeof accels === 'string' && accels.length)
                accelList = accels.split(',');

            this.accelText = _('None');
            if (accelList.length)
                this.accelText = accelList.map(a => a.trim()).join(', ');

            this.accelLabel.set_label(this.accelText);
            this.accelLabel.set_tooltip_text(this.accelText);

            this.description =
                this._defaultShortcuts[this.actionNamed].Hint ||
                this._prettify(this.actionNamed);

            this.set_title(this.description);
        }

        _prettify(name) {
            const prettyName =
                name.charAt(0).toUpperCase() +
                name.slice(1).replace(/[-_]/g, ' ');

            return prettyName;
        }
    }
);

const EditableShortcutRow = GObject.registerClass(
    class EditableShortcutRow extends DisplayShortcutRow {
        constructor({actionname, actionmap, readaccel, writeaccel}) {
            super({actionname, actionmap, readaccel});
            this.writeaccel = writeaccel;

            if (Adw.get_minor_version() > 2)
                this.set_subtitle_selectable(false);

            this.addEditor();
        }

        updateRow() {
            super.updateRow();
            this.use_markup = false;
            this.defaultAccel = this._defaultShortcuts[this.actionNamed].Accel;
            const subtitlestring = _('Default Shortcut:');
            const subtitle = this.defaultAccel ? this.defaultAccel : _('None');
            this.set_subtitle(`${subtitlestring} ${subtitle}`);
        }

        addEditor() {
            this.editIcon = Gtk.Image.new_from_icon_name('ding-xapp-edit-symbolic');
            this.editIcon.margin_start = 10;
            this.add_suffix(this.editIcon);
            this.set_activatable_widget(this.editIcon);
            this.makeActive();
        }

        makeActive() {
            this.activatable = true;
            this.set_sensitive = true;
            this.connect('activated', () => this.setShortcut());
        }

        setShortcut() {
            if (this.changingKey)
                return;

            this.changingKey = true;
            this.accelLabel.set_label(_('Type new...'));

            this.resetIcon = Gtk.Image.new_from_icon_name('revert');
            this.resetIcon.margin_start = 10;

            this.clearIcon = Gtk.Image.new_from_icon_name('no');
            this.clearIcon.margin_start = 10;

            const shortcutEditor = new Gtk.Entry({
                editable: false,
                hexpand: false,
                vexpand: false,
                halign: Gtk.Align.END,
                valign: Gtk.Align.CENTER,
                xalign: 0,  // Right-align
                placeholder_text:
                    _('Modifier + Key (e.g. Ctrl + Alt + D)'),
                width_chars: 30,
                can_focus: true,
                has_frame: true,
                primary_icon_name: 'ding-edit-undo-symbolic',
                primary_icon_tooltip_text: _('Reset to Default'),
                primary_icon_sensitive: this.defaultAccel !== this.accelText,
                primary_icon_activatable: true,
                secondary_icon_name: 'ding-edit-delete-symbolic',
                secondary_icon_tooltip_text: _('No Accelerator'),
                secondary_icon_sensitive: true,
                secondary_icon_activatable: true,
            });

            const keyController = new Gtk.EventControllerKey();
            shortcutEditor.add_controller(keyController);

            let popover = new Gtk.Popover({
                has_arrow: false,
                autohide: true,
                child: shortcutEditor,
            });
            popover.set_parent(this.accelLabel);
            popover.set_position(Gtk.PositionType.BOTTOM);
            popover.popup();

            shortcutEditor.grab_focus_without_selecting();

            const finishEditing = () => {
                this.changingKey = false;
                this.updateRow();
            };

            shortcutEditor.connect('activate', () => {
                const newaccelstring = '';
                shortcutEditor.set_text('');
                this.writeaccel(this.actionNamed, newaccelstring);
                popover.popdown();
            }); // on Enter

            shortcutEditor.connect('icon-press', (entry, position) => {
                switch (position) {
                case Gtk.EntryIconPosition.PRIMARY:
                    this.writeaccel(this.actionNamed, this.defaultAccel);
                    popover.hide();
                    break;
                case Gtk.EntryIconPosition.SECONDARY:
                    shortcutEditor.emit('activate');
                    break;
                }
            });


            // On popover close (via outside click)
            popover.connect('hide', () => {
                finishEditing();
                popover.unparent();
                popover = null;
            });

            keyController.connect(
                'key-pressed', (actor, keyval, keycode, state) => {
                    let newaccelstring;

                    if (keyval === Gdk.KEY_Escape)
                        popover.popdown();

                    if (state &&
                    keyval !== Gdk.KEY_Shift_L &&
                    keyval !== Gdk.KEY_Shift_R &&
                    keyval !== Gdk.KEY_Control_L &&
                    keyval !== Gdk.KEY_Control_R &&
                    keyval !== Gdk.KEY_Alt_L &&
                    keyval !== Gdk.KEY_Alt_R &&
                    keyval !== Gdk.KEY_Meta_L &&
                    keyval !== Gdk.KEY_Meta_R &&
                    keyval !== Gdk.KEY_Super_L &&
                    keyval !== Gdk.KEY_Super_R &&
                    keyval !== Gdk.KEY_Caps_Lock &&
                    keyval !== Gdk.KEY_Num_Lock &&
                    keyval !== Gdk.KEY_AltGr_L &&
                    keyval !== Gdk.KEY_AltGr_R &&
                    keyval !== Gdk.KEY_ISO_Level3_Shift &&
                    keyval !== Gdk.KEY_ISO_Level3_Lock &&
                    keyval !== Gdk.KEY_ISO_Level5_Shift &&
                    keyval !== Gdk.KEY_ISO_Level5_Lock
                    ) {
                        const mask =
                            state & Gtk.accelerator_get_default_mod_mask();

                        newaccelstring = Gtk.accelerator_name(keyval, mask);
                        shortcutEditor.set_text(newaccelstring);
                        const oldaccelstring = this.readaccel(this.actionNamed);

                        if (oldaccelstring !== newaccelstring)
                            this.writeaccel(this.actionNamed, newaccelstring);

                        popover.hide();
                    }

                    return true;
                });
        }
    }
);

const ShortcutViewer = GObject.registerClass(
class ShortcutViewer extends Adw.PreferencesGroup {
    constructor(params = {}) {
        super({});
        this._shortcutManager = params.manager;
        this._actionMap = this._shortcutManager._mainApp;
        this._localShortcuts = this._shortcutManager._localShortcuts;

        this.readaccel =
            this._shortcutManager.readActionShortcut
            .bind(this._shortcutManager);

        this.set_title(_('System Shortcuts'));
        this.set_description(_('Common System Defined Keyboard Shortcuts'));
        this._addLocalShortcuts();
    }

    _addLocalShortcuts() {
        if (!this._actionMap)
            return;

        const actions =
            this._actionMap.list_actions()
            .sort((a, b) => {
                return a
                .localeCompare(
                    b,
                    {
                        sensitivity: 'accent',
                        numeric: 'true',
                        localeMatcher: 'lookup',
                    }
                );
            });

        for (const action of actions) {
            if (this._localShortcuts[action]?.Edit ||
                this._localShortcuts[action]?.Global ||
                !this._localShortcuts[action]?.Accel
            )
                continue;

            const actionRow =
                new DisplayShortcutRow({
                    'actionname': action,
                    'actionmap': this._actionMap,
                    'readaccel': this.readaccel.bind(this),
                });

            this.add(actionRow);
        }
    }
});

const LocalShortcutEditor = GObject.registerClass(
class LocalShortcutEditor extends Adw.PreferencesGroup {
    constructor(params = {}) {
        super({});
        this._shortcutManager = params.manager;
        this._actionMap = this._shortcutManager._mainApp;
        this._localShortcuts = this._shortcutManager._localShortcuts;
        this._rows = [];

        this.readaccel =
            this._shortcutManager.readActionShortcut
            .bind(this._shortcutManager);

        this.writeaccel =
            this._shortcutManager.writeActionShortcut
            .bind(this._shortcutManager);

        this.set_title(_('Local Shortcuts'));
        this.set_description(_('Application Keyboard Shortcuts'));
        this._addLocalShortcuts();
    }

    _addLocalShortcuts() {
        if (!this._actionMap)
            return;

        const actions =
            this._actionMap.list_actions()
            .sort((a, b) => {
                return a
                .localeCompare(
                    b,
                    {
                        sensitivity: 'accent',
                        numeric: 'true',
                        localeMatcher: 'lookup',
                    }
                );
            });

        for (const action of actions) {
            if (!this._localShortcuts[action]?.Edit)
                continue;

            const actionRow =
                new EditableShortcutRow({
                    'actionname': action,
                    'actionmap': this._actionMap,
                    'readaccel': this.readaccel.bind(this),
                    'writeaccel': this.writeaccel.bind(this),
                });

            this.add(actionRow);
            this._rows.push(actionRow);
        }
    }

    update() {
        this._rows.forEach(row => row.updateRow());
    }
});

const PortalShortcutEditor = GObject.registerClass(
    class PortalShortcutEditor extends Adw.PreferencesGroup {
        constructor(manager) {
            super({title: _('Global Shortcuts')});
            this._manager = manager;

            const appId = manager._mainApp.get_application_id();
            this._rows = [];
            for (const [id, info] of Object.entries(DefaultShortcuts)) {
                if (!info.Global)
                    continue;

                const row = new Adw.ActionRow({
                    title: info.Hint, use_markup: false,
                });

                row.set_tooltip_text(`${appId}:${id}`);
                this.add(row);
                this._rows.push([id, row]);
            }

            this._configure = new Adw.ActionRow({activatable: true});

            this._infoIcon = Gtk.Image.new_from_icon_name(
                'dialog-information-symbolic'
            );

            this._configure.add_suffix(this._infoIcon);

            this._configure.connect('activated', () => {
                const portal = this._manager.portal;
                if (portal.status === 'ready' && !portal.canConfigure)
                    this._showConfigurationInformation();
                else
                    this._manager.configurePortalShortcuts();
            });

            this.add(this._configure);
            this.update();
        }

        _showConfigurationInformation() {
            const appId = this._manager._mainApp.get_application_id();

            const instructions = _(
                'Use your desktop’s keyboard shortcut settings to find ' +
                'these shortcuts by name or application ID. If your desktop ' +
                'uses a configuration file, use the application and action ' +
                'IDs below.'
            );

            const content = new Gtk.Box({
                orientation: Gtk.Orientation.VERTICAL,
                spacing: 12,
            });

            content.append(new Gtk.Label({
                label: instructions, wrap: true, max_width_chars: 48,
                xalign: 0,
            }));

            const application = new Gtk.Label({
                label: appId, selectable: true, xalign: 0,
            });

            application.add_css_class('monospace');
            content.append(application);

            const actions = new Gtk.Box({
                orientation: Gtk.Orientation.VERTICAL,
                spacing: 8,
            });

            for (const [id, row] of this._rows) {
                const action = new Gtk.Label({
                    label: row.get_title(), wrap: true, xalign: 0,
                });

                const actionId = new Gtk.Label({
                    label: id, selectable: true, xalign: 0,
                });

                actionId.add_css_class('monospace');

                const entry = new Gtk.Box({
                    orientation: Gtk.Orientation.VERTICAL,
                });

                entry.append(action);
                entry.append(actionId);
                actions.append(entry);
            }

            content.append(new Gtk.ScrolledWindow({
                hscrollbar_policy: Gtk.PolicyType.NEVER,
                max_content_height: 240,
                propagate_natural_height: true,
                child: actions,
            }));

            const popover = new Gtk.Popover({child: content});
            popover.set_parent(this._configure);
            popover.connect('closed', () => popover.unparent());
            popover.popup();
        }

        update() {
            const portal = this._manager.portal;
            const status = portal?.status;
            const registered = status === 'ready';
            const registering = status === 'waiting' || status === 'starting';
            let description = _('Global shortcuts unavailable');
            if (registered)
                description = _('Registered with the desktop portal');
            else if (registering)
                description = _('Registering global shortcuts…');

            this.set_description(description);
            for (const [id, row] of this._rows) {
                let subtitle = '';
                if (registered) {
                    const assignment = portal.assignments.get(id);

                    subtitle = assignment?.trigger_description ||
                        _('No keybinding reported');
                } else if (!registering) {
                    subtitle = _('Not registered');
                }

                row.set_subtitle(subtitle);
            }

            if (!portal) {
                this._configure.set_visible(false);
                return;
            }

            const showInformation = registered && !portal.canConfigure;
            let title = _('Retry Setup');
            if (portal.canConfigure)
                title = _('Configure Global Shortcuts');
            else if (showInformation)
                title = _('Configuration Information');

            this._configure.set_title(title);
            this._infoIcon.set_visible(showInformation);

            this._configure.set_visible(
                showInformation || portal.canConfigure || portal.canRetry
            );
        }
    }
);

class ShortcutManager {
    constructor(desktopManager) {
        this._desktopManager = desktopManager;
        this._desktopSettings = desktopManager.Prefs.desktopSettings;
        this._mainApp = desktopManager.mainApp;
        this._localShortcuts = DefaultShortcuts;
        this._overRideMap = new Map();
        this._initializeOurShortcuts();
        this._monitorUserShortcuts();
        this._refreshUserShortcuts();
        this._mainApp.connect(
            'action-added',
            (_app, name) => this._setAccel(name)
        );
        this._mainApp.connect(
            'action-enabled-changed',
            (_app, name, _enabled) => this._setAccel(name)
        );
        this._migrateGlobalShortcutOverrides();
        // XeeonOS: no global shortcuts through the portal. Registering them
        // opened GNOME's "Add Keyboard Shortcuts" dialog at the first start
        // (for "show or hide the desktop icons" and the removed widgets);
        // the icons are turned off in Settings > Desktop instead.
        this.portal = null;
        if (this.portal)
            this._mainApp.connect('shutdown', () => this.portal.stop());
    }

    _startPortalShortcuts() {
        const getPreferredShortcuts = () => this._portalShortcutDefinitions();

        const activateGlobalShortcut = action => {
            if (!DefaultShortcuts[action]?.Global)
                return;

            const shortcut = this._mainApp.lookup_action(action);
            if (shortcut?.get_enabled())
                shortcut.activate(null);
        };

        const updateGlobalShortcutAssignments = assignments => {
            if (assignments)
                this._savePortalAssignments(assignments);

            this._portalShortcutGroup?.update();
        };

        this.portal = this._desktopManager.DBusUtils.startGlobalShortcutsRemote(
            getPreferredShortcuts,
            activateGlobalShortcut,
            updateGlobalShortcutAssignments
        );
    }

    _portalShortcutDefinitions() {
        const definitions = [];

        const overrides = this._desktopSettings
            .get_value('globalshortcutoverrides').deepUnpack();

        for (const [id, info] of Object.entries(DefaultShortcuts)) {
            if (!info.Global)
                continue;

            const accelerator = overrides[id] || (info.GlobalAccel ?? '');
            definitions.push([id, info.Hint, accelerator]);
        }

        return definitions;
    }

    _savePortalAssignments(assignments) {
        const overrides = this._desktopSettings
            .get_value('globalshortcutoverrides').deepUnpack();

        let changed = false;

        for (const [id, info] of assignments) {
            if (!DefaultShortcuts[id]?.Global)
                continue;

            const accelerator = this._parsePortalTrigger(
                info.trigger_description
            );

            if (accelerator && overrides[id] !== accelerator) {
                overrides[id] = accelerator;
                changed = true;
            }
        }

        if (changed) {
            this._desktopSettings.set_value(
                'globalshortcutoverrides', new GLib.Variant('a{ss}', overrides)
            );
        }
    }

    _migrateGlobalShortcutOverrides() {
        const overrides = this._desktopSettings
            .get_value('globalshortcutoverrides').deepUnpack();

        if (Object.hasOwn(overrides, 'toggleVisibility'))
            return;

        const legacy = this._desktopSettings.get_user_value('togglevisibility');
        const accelerator = legacy?.deepUnpack()[0];
        if (!accelerator)
            return;

        overrides.toggleVisibility = accelerator;

        this._desktopSettings.set_value(
            'globalshortcutoverrides', new GLib.Variant('a{ss}', overrides)
        );
    }

    _parsePortalTrigger(description) {
        if (typeof description !== 'string')
            return '';

        // A portal description is display text. Only accept clear key chords.
        const modifiers = {
            ctrl: '<Control>', control: '<Control>', shift: '<Shift>',
            alt: '<Alt>', logo: '<Super>', super: '<Super>',
        };

        const parts = description.trim().split('+');
        const key = parts.pop().trim();

        const prefixes = parts.map(part =>
            modifiers[part.trim().toLowerCase()]);

        if (!/^\w+$/.test(key) ||
            prefixes.some(prefix => typeof prefix !== 'string') ||
            new Set(prefixes).size !== prefixes.length)
            return '';

        const [valid, keyval, mask] = Gtk.accelerator_parse(
            prefixes.join('') + key
        );

        return valid && Gtk.accelerator_valid(keyval, mask)
            ? Gtk.accelerator_name(keyval, mask) : '';
    }

    async configurePortalShortcuts() {
        if (!this.portal)
            return;
        if (this.portal.canConfigure) {
            if (!await this.portal.configure()) {
                this._shortCutsWindow?.add_toast(new Adw.Toast({
                    title: _('The desktop could not open shortcut settings'),
                }));
            }
        } else {
            this.portal.retry();
        }
    }

    // this function is not used, but is another way of setting action
    // descriptions.
    _setStateHints() {
        for (const [actionName, {Hint}] of
            Object.entries(this._localShortcuts)
        ) {
            const action = this._mainApp.lookup_action(actionName);

            if (action) {
                action.set_state_hint(
                    GLib.Variant.new_string(Hint)
                );
            }
        }
    }

    _monitorUserShortcuts() {
        this._userShortcutMonitor = this._desktopSettings.connect(
            'changed',
            (obj, key) => {
                if (key === 'shortcutoverrides')
                    this._refreshUserShortcuts();
            }
        );
    }

    _refreshUserShortcuts() {
        this._readUserShortcuts();
        this._migrateLegacyNavigationShortcuts();
        this._setAllAccels();
    }

    _readUserShortcuts() {
        const value =
            this._desktopSettings.get_value('shortcutoverrides')
            .deep_unpack();

        this._overRideMap = new Map(Object.entries(value));
    }

    _writeUserShortcuts() {
        const value = Object.fromEntries(this._overRideMap);
        const variant = new GLib.Variant('a{ss}', value);
        this._desktopSettings.set_value('shortcutoverrides', variant);
    }

    _migrateLegacyNavigationShortcuts() {
        const legacyNavigationShortcuts = {
            chooseIconLeft: 'Left',
            chooseIconRight: 'Right',
            chooseIconUp: 'Up',
            chooseIconDown: 'Down',
        };
        let migrated = false;

        for (const [actionName, legacyAccel] of
            Object.entries(legacyNavigationShortcuts)
        ) {
            if (this._overRideMap.get(actionName) !== legacyAccel)
                continue;

            this._overRideMap.delete(actionName);
            migrated = true;
        }

        if (migrated)
            this._writeUserShortcuts();
    }

    _setAllAccels() {
        for (const actionName of Object.keys(this._localShortcuts))
            this._setAccel(actionName);
    }

    _setAccel(actionName) {
        const action = this._mainApp.lookup_action(actionName);

        if (!action || !this._localShortcuts[actionName])
            return;

        const accel = this._readOverRideActionShortcut(actionName);
        const accelarray = accel.length ? accel.split(',') : [];

        this._mainApp.set_accels_for_action(
            `app.${actionName}`, accelarray
        );
    }

    _readOverRideActionShortcut(actionName) {
        const shortcutDefinition = this._localShortcuts[actionName];

        if (!shortcutDefinition)
            return '';

        const defaultShortCut = shortcutDefinition.Accel ?? '';
        const userShortcut = this._overRideMap.get(actionName);

        const overrideShortCut = this._overRideMap.has(actionName)
            ? userShortcut
            : defaultShortCut;

        return overrideShortCut;
    }

    readActionShortcut(actionName) {
        return this._mainApp.get_accels_for_action(`app.${actionName}`);
    }

    writeActionShortcut(actionName, accel) {
        if (accel.length || accel === '')
            this._overRideMap.set(actionName, accel);
        else
            this._overRideMap.delete(actionName);

        this._desktopSettings.block_signal_handler(this._userShortcutMonitor);
        this._writeUserShortcuts();
        this._setAccel(actionName);
        this._desktopSettings.unblock_signal_handler(this._userShortcutMonitor);
    }

    _initializeOurShortcuts() {
        const showShortcutViewer =
            Gio.SimpleAction.new('showShortcutViewer', null);
        showShortcutViewer.connect('activate', () => {
            this._showShortcutViewer();
        });
        this._mainApp.add_action(showShortcutViewer);

        const textEntryAccelsTurnOn =
            Gio.SimpleAction.new('textEntryAccelsTurnOn', null);
        textEntryAccelsTurnOn.connect('activate', () => {
            this._textEntryAccelsTurnOn();
        });
        this._mainApp.add_action(textEntryAccelsTurnOn);

        const textEntryAccelsTurnOff =
            Gio.SimpleAction.new('textEntryAccelsTurnOff', null);
        textEntryAccelsTurnOff.connect('activate', () => {
            this._textEntryAccelsTurnOff();
        });
        this._mainApp.add_action(textEntryAccelsTurnOff);
    }

    _textEntryAccelsTurnOn() {
        this._setTextEntryAccelState(true);
    }

    _textEntryAccelsTurnOff() {
        this._setTextEntryAccelState(false);
    }

    _setTextEntryAccelState(enabled) {
        const textEntryActions = [
            'previewAction',
            'unselectAll',
            'openOneFileAction',
            'openInNewWindow',
            'movetotrash',
            'chooseIconLeft',
            'chooseIconRight',
            'chooseIconUp',
            'chooseIconDown',
            'menuKeyPressed',
            'findFiles',
            'toggleKeyboardSelection',
            'doPaste',
            'doUndo',
            'doRedo',
            'selectAll',
            'docut',
            'docopy',
        ];

        for (const actionName of textEntryActions) {
            const accels = enabled
                ? this._readOverRideActionShortcut(actionName).split(',')
                    .filter(Boolean)
                : [''];
            this._mainApp.set_accels_for_action(`app.${actionName}`, accels);
        }
    }

    _resetLocalShortcuts() {
        this._overRideMap = new Map();
        this._writeUserShortcuts();
        this._refreshUserShortcuts();
        this.localShortcutGroup?.update();
    }

    closeShortcutViewer() {
        if (!this._shortCutsWindow)
            return;

        this._shortCutsWindow.close();
    }

    _showShortcutViewer() {
        if (this._shortCutsWindow)
            return;

        const shortcutsWindow = new Adw.PreferencesWindow();

        shortcutsWindow.set_can_navigate_back(true);
        shortcutsWindow.set_search_enabled(true);
        shortcutsWindow.set_application(this._mainApp);
        shortcutsWindow.set_default_size(400, 600);
        shortcutsWindow.set_decorated(true);
        shortcutsWindow.set_deletable(true);
        shortcutsWindow.set_name('shortcutsWindow');
        shortcutsWindow.set_title('Shortcuts');
        shortcutsWindow.set_default_size(600, 650);

        // Do not make modal or skip-taskbar as we have a .desktop icon
        // showing up in the dock for the window to assist navigation.
        // const modal = true;
        // this._DesktopIconsUtil.windowHidePagerTaskbarModal(
        //     shortcutsWindow, modal);

        const shortcutsFrame = Adw.PreferencesPage.new();
        shortcutsFrame.set_name(_('Keyboard Shortcuts'));

        const systemShortcutGroup = new ShortcutViewer({manager: this});
        shortcutsFrame.add(systemShortcutGroup);

        // XeeonOS: no portal shortcuts (see _initShortcuts), so no editor.
        this._portalShortcutGroup = null;

        this.localShortcutGroup = new LocalShortcutEditor({manager: this});
        shortcutsFrame.add(this.localShortcutGroup);

        const resetGroup = new Adw.PreferencesGroup({
            title: _('Reset Shortcuts'),
            description: _('Restore default application shortcut assignments'),
        });
        const resetButton = new Adw.ActionRow({
            title: _('Reset Application Shortcuts'),
        });
        const icon = Gtk.Image.new_from_icon_name('ding-edit-undo-symbolic');
        resetButton.add_suffix(icon);
        resetButton.set_activatable_widget(icon);
        resetButton.connect('activated', this._resetLocalShortcuts.bind(this));
        resetButton.get_style_context().add_class('destructive-action');
        resetGroup.add(resetButton);
        shortcutsFrame.add(resetGroup);

        shortcutsWindow.add(shortcutsFrame);

        this._shortCutsWindow = shortcutsWindow;

        shortcutsWindow.connect('close-request', () => {
            this._shortCutsWindow = null;
            this._portalShortcutGroup = null;
            this.localShortcutGroup = null;
        });

        shortcutsWindow.show();
    }
}
