// XeeonOS Shell: the look of the XeeonOS desktop (docs/desktop.md).
//
// GNOME's own shell, as it is (no stylesheet of ours).
// - Straight to the desktop after login, also when the dock was enabled
//   after the start.
// - XeeonOS updates: an icon in the top bar and a tile in the quick
//   settings while an update is ready (files written by XeeonOS Updates
//   and xctl, see docs/update-app.md); the tile opens XeeonOS Updates.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';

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

// --- Straight to the desktop after login ------------------------------------

// GNOME opens the overview at login. XeeonOS Dock (Dash to Dock) skips it,
// but only when it is enabled while the shell starts; GNOME loads
// extensions asynchronously, and when the dock comes after the start the
// overview stays open (seen in CI on #94). So once the start is over,
// XeeonOS Shell closes it itself: it waits for any animation, and gives up
// after ten seconds.
class LoginOverview {
    constructor() {
        this._timer = 0;
        if (Main.layoutManager._startingUp)
            Main.layoutManager.connectObject('startup-complete', () => this._close(), this);
        else
            this._close();
    }

    _close() {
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
                    // was swallowed, and every hide() after it is
                    // ignored. show() sets the flag again without
                    // animating, so hide() works.
                    if (!o._shown)
                        o.show();
                    o.hide();
                }
                return GLib.SOURCE_CONTINUE;
            }
            this._timer = 0;
            console.log(`XeeonOS Shell: login overview done (overview visible: ${o.visible})`);
            return GLib.SOURCE_REMOVE;
        });
    }

    destroy() {
        Main.layoutManager.disconnectObject(this);
        if (this._timer)
            GLib.source_remove(this._timer);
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
        this._login = new LoginOverview();
        this._updates = new UpdateIndicator();
        Main.panel.statusArea.quickSettings.addExternalIndicator(this._updates);
    }

    disable() {
        this._updates?.destroy();
        this._login?.destroy();
        this._updates = this._login = null;
    }
}
