// XeeonOS Shell: the look of the XeeonOS desktop (docs/desktop.md).
//
// GNOME's own shell theme is kept as it is (no stylesheet of ours): its
// light version in light mode, its dark version in dark mode.
// - XeeonOS updates: an icon in the top bar and a tile in the quick
//   settings while an update is ready (files written by XeeonOS Updates
//   and xctl, see docs/update-app.md); the tile opens XeeonOS Updates.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {QuickToggle, SystemIndicator} from 'resource:///org/gnome/shell/ui/quickSettings.js';

const STATE_DIR = '/var/lib/xeeonos';
const SYSTEM_UPDATE = 'update-available';
const EXTENSIONS_UPDATE = 'extensions-update-available';
const UPDATE_APP = 'io.github.ivansollazzo.XeeonosUpdate.desktop';

// The few words of the extension, in the languages of XeeonOS.
const WORDS = {
    en: {update: 'XeeonOS update', ready: '%s ready', extensions: 'System extensions', newer: 'Updates ready'},
    it: {update: 'Aggiornamento', ready: '%s pronto', extensions: 'Estensioni di sistema', newer: 'Aggiornamenti pronti'},
};

function words() {
    for (const name of GLib.get_language_names()) {
        const lang = name.split(/[_.@]/)[0];
        if (WORDS[lang])
            return WORDS[lang];
    }
    return WORDS.en;
}

function readText(path) {
    try {
        const [ok, bytes] = GLib.file_get_contents(path);
        return ok ? new TextDecoder().decode(bytes).trim() : null;
    } catch {
        return null;
    }
}

// --- Light shell in light mode ----------------------------------------------

// GNOME Shell is dark unless the colour scheme is "prefer-light", while
// Settings > Appearance > Light writes "default": so in light mode the
// applications are light and the shell stays dark. XeeonOS has a light
// shell in light mode (light top bar, dock and menus): the user session
// prefers light, and "default" counts as light, like for libadwaita. Only
// the shell's own choice changes, not the user's setting.
class LightShell {
    constructor() {
        Main.sessionMode.connectObject('updated', () => this._apply(), this);
        // Not while the shell starts: a theme reload then rebuilds XeeonOS
        // Dock, which closes the overview of the login in its own
        // startup-complete handler. And that handler does not always manage
        // (a hide() while the overview is still opening is ignored: the
        // testing build after #92 stayed in the overview, dark). So once the
        // start is over, XeeonOS Shell closes the overview itself, then
        // switches; after ten seconds it switches anyway.
        this._timer = 0;
        // Extensions can also be enabled after the start (GNOME loads them
        // asynchronously): then XeeonOS Dock missed the start too and
        // GNOME's login overview is still open, so the same wait.
        if (Main.layoutManager._startingUp)
            Main.layoutManager.connectObject('startup-complete', () => this._afterStartup(), this);
        else
            this._afterStartup();
    }

    _afterStartup() {
        console.log(`XeeonOS Shell: settling (starting up: ${Main.layoutManager._startingUp})`);
        let waited = 0;
        let last = '';
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            waited += 250;
            const o = Main.overview;
            // For the journal: how the overview is, each time it changes.
            const state = `visible ${o.visible}, shown ${o._shown}, ` +
                `animating ${o.animationInProgress}, state ${o._shownState}`;
            if (state !== last)
                console.log(`XeeonOS Shell: overview ${state} (${waited} ms)`);
            last = state;
            if (o.visible && waited < 10000) {
                if (!o.animationInProgress) {
                    // Visible but no longer "shown": an earlier hide()
                    // was swallowed (it only clears the flag while the
                    // startup keeps the overview up), and every hide()
                    // after it is ignored. show() sets the flag again
                    // without animating, so hide() works.
                    if (!o._shown)
                        o.show();
                    o.hide();
                }
                return GLib.SOURCE_CONTINUE;
            }
            this._timer = 0;
            this._apply();
            return GLib.SOURCE_REMOVE;
        });
    }

    _apply() {
        if (Main.layoutManager._startingUp || this._timer)
            return;
        if (Main.sessionMode.colorScheme !== 'prefer-dark')
            return;
        console.log(`XeeonOS Shell: light shell (overview visible: ${Main.overview.visible})`);
        Main.sessionMode.colorScheme = 'prefer-light';
        // Main reloads the theme (and the extensions their stylesheets).
        St.Settings.get().notify('color-scheme');
    }

    destroy() {
        Main.sessionMode.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        if (this._timer)
            GLib.source_remove(this._timer);
        if (Main.sessionMode.colorScheme === 'prefer-light') {
            Main.sessionMode.colorScheme = 'prefer-dark';
            St.Settings.get().notify('color-scheme');
        }
    }
}

// --- XeeonOS updates -------------------------------------------------------

const UpdateToggle = GObject.registerClass(
class UpdateToggle extends QuickToggle {
    constructor() {
        super({
            title: words().update,
            iconName: 'software-update-available-symbolic',
            toggleMode: false,
        });
        this.checked = true;
        this.connect('clicked', () => {
            this.checked = true;
            Main.panel.closeQuickSettings();
            const app = Gio.DesktopAppInfo.new(UPDATE_APP);
            app?.launch([], global.create_app_launch_context(0, -1));
        });
    }
});

const UpdateIndicator = GObject.registerClass(
class UpdateIndicator extends SystemIndicator {
    constructor() {
        super();
        this._icon = this._addIndicator();
        this._icon.icon_name = 'software-update-available-symbolic';
        this._toggle = new UpdateToggle();
        this.quickSettingsItems.push(this._toggle);

        this._monitor = Gio.File.new_for_path(STATE_DIR)
            .monitor_directory(Gio.FileMonitorFlags.NONE, null);
        this._monitor.connect('changed', (_m, file) => {
            const name = file.get_basename();
            if (name === SYSTEM_UPDATE || name === EXTENSIONS_UPDATE)
                this._sync();
        });
        this._sync();
    }

    _sync() {
        const w = words();
        const system = readText(`${STATE_DIR}/${SYSTEM_UPDATE}`);
        const extensions = readText(`${STATE_DIR}/${EXTENSIONS_UPDATE}`);
        // The system first (XeeonOS Updates updates its extensions with it).
        if (system) {
            this._toggle.title = w.update;
            this._toggle.subtitle = w.ready.replace('%s', system.split('\n')[0]);
        } else if (extensions) {
            this._toggle.title = w.extensions;
            this._toggle.subtitle = w.newer;
        }
        const ready = Boolean(system || extensions);
        this._icon.visible = ready;
        this._toggle.visible = ready;
    }

    destroy() {
        this._monitor.cancel();
        this.quickSettingsItems.forEach(item => item.destroy());
        super.destroy();
    }
});

// --- The extension ---------------------------------------------------------

export default class XeeonosShell extends Extension {
    enable() {
        this._light = new LightShell();
        this._updates = new UpdateIndicator();
        Main.panel.statusArea.quickSettings.addExternalIndicator(this._updates);
    }

    disable() {
        this._updates?.destroy();
        this._light?.destroy();
        this._updates = this._light = null;
    }
}
