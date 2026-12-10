// XeeonOS Shell: the look of the XeeonOS desktop (docs/desktop.md).
//
// - The top bar is clear over the wallpaper and becomes solid as soon as a
//   window touches it (style class `xeeonos-solid`, stylesheet-*.css).
// - Static blur: the wallpaper, made small once (GdkPixbuf) and mixed with
//   the colour of the desktop, is the background of the dock, of the
//   quick settings and of the overview. St stretches the small picture
//   smoothly, which looks like a strong blur, and draws it like any other
//   background: nothing is blurred again while the desktop is in use.
// - XeeonOS updates: an icon in the top bar and a tile in the quick
//   settings while an update is ready (files written by XeeonOS Updates
//   and xctl, see docs/update-app.md); the tile opens XeeonOS Updates.

import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {QuickToggle, SystemIndicator} from 'resource:///org/gnome/shell/ui/quickSettings.js';

const STATE_DIR = '/var/lib/xeeonos';
const SYSTEM_UPDATE = 'update-available';
const EXTENSIONS_UPDATE = 'extensions-update-available';
const UPDATE_APP = 'io.github.ivansollazzo.XeeonosUpdate.desktop';

// Width of the small copy of the wallpaper: the smaller, the stronger the
// blur. Mixed with the desktop colour: 0 = only the colour, 255 = only the
// wallpaper.
const BLUR_WIDTH = 64;
const BLUR_MIX = {dark: 120, light: 150};
const TINT = {dark: 0x18181bff, light: 0xfafafaff};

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
        // switches; after a few seconds it switches anyway.
        this._timer = 0;
        if (Main.layoutManager._startingUp) {
            Main.layoutManager.connectObject('startup-complete', () => this._afterStartup(), this);
        } else {
            this._apply();
        }
    }

    _afterStartup() {
        let waited = 0;
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            waited += 250;
            if (Main.overview.animationInProgress && waited < 5000)
                return GLib.SOURCE_CONTINUE;
            if (Main.overview.visible && waited < 5000) {
                Main.overview.hide();
                return GLib.SOURCE_CONTINUE;
            }
            this._timer = 0;
            this._apply();
            return GLib.SOURCE_REMOVE;
        });
    }

    _apply() {
        if (Main.layoutManager._startingUp)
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

// --- Top bar: clear or solid -------------------------------------------

class PanelLook {
    constructor() {
        this._windows = new Set();
        global.display.connectObject(
            'window-created', (_d, w) => this._watch(w),
            'restacked', () => this._update(),
            this);
        global.window_manager.connectObject('switch-workspace', () => this._update(), this);
        Main.overview.connectObject(
            'showing', () => this._update(),
            'hidden', () => this._update(),
            this);
        Main.layoutManager.connectObject('monitors-changed', () => this._update(), this);
        for (const actor of global.get_window_actors())
            this._watch(actor.meta_window);
        this._update();
    }

    _watch(win) {
        if (this._windows.has(win))
            return;
        this._windows.add(win);
        win.connectObject(
            'position-changed', () => this._update(),
            'size-changed', () => this._update(),
            'notify::minimized', () => this._update(),
            'unmanaged', () => {
                win.disconnectObject(this);
                this._windows.delete(win);
                this._update();
            },
            this);
    }

    _update() {
        const panel = Main.panel;
        const monitor = Main.layoutManager.primaryMonitor;
        let solid = false;
        if (monitor && !Main.overview.visible) {
            const [, panelY] = panel.get_transformed_position();
            const bottom = panelY + panel.height;
            const workspace = global.workspace_manager.get_active_workspace();
            solid = workspace.list_windows().some(w =>
                w.showing_on_its_workspace() &&
                !w.minimized &&
                w.get_monitor() === monitor.index &&
                w.get_window_type() !== Meta.WindowType.DESKTOP &&
                w.get_frame_rect().y <= bottom);
        }
        if (solid)
            panel.add_style_class_name('xeeonos-solid');
        else
            panel.remove_style_class_name('xeeonos-solid');
    }

    destroy() {
        for (const win of this._windows)
            win.disconnectObject(this);
        this._windows.clear();
        global.display.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        Main.panel.remove_style_class_name('xeeonos-solid');
    }
}

// --- Static blur ---------------------------------------------------------

class StaticBlur {
    constructor(cacheDir) {
        this._cacheDir = cacheDir;
        this._image = null; // {path, width, height}
        this._targets = new Map(); // actor -> extra style (string)
        this._background = new Gio.Settings({schema_id: 'org.gnome.desktop.background'});
        this._interface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        this._background.connectObject('changed', () => this._reload(), this);
        this._interface.connectObject('changed::color-scheme', () => this._reload(), this);
        Main.layoutManager.connectObject('monitors-changed', () => this._refreshAll(), this);

        // The overview: one blurred background for every monitor, behind
        // the workspaces.
        this._overview = new St.Widget({
            name: 'xeeonosOverviewBackground',
            style_class: 'xeeonos-overview-background',
        });
        Main.layoutManager.overviewGroup.insert_child_at_index(this._overview, 0);

        this._reload();
    }

    _scheme() {
        return this._interface.get_string('color-scheme') === 'prefer-dark' ? 'dark' : 'light';
    }

    _wallpaper(scheme) {
        const key = scheme === 'dark' ? 'picture-uri-dark' : 'picture-uri';
        let uri = this._background.get_string(key);
        if (!uri)
            uri = this._background.get_string('picture-uri');
        try {
            return Gio.File.new_for_uri(uri).get_path();
        } catch {
            return null;
        }
    }

    // A small copy of the wallpaper mixed with the colour of the desktop,
    // made once per wallpaper and scheme and kept in the user's cache.
    _reload() {
        const scheme = this._scheme();
        const source = this._wallpaper(scheme);
        this._image = null;
        if (source && GLib.file_test(source, GLib.FileTest.EXISTS)) {
            try {
                const info = Gio.File.new_for_path(source).query_info('time::modified', 0, null);
                const stamp = info.get_attribute_uint64('time::modified');
                const name = GLib.compute_checksum_for_string(GLib.ChecksumType.SHA256,
                    `${source}:${stamp}:${scheme}:${BLUR_WIDTH}:${BLUR_MIX[scheme]}`, -1);
                const path = GLib.build_filenamev([this._cacheDir, `blur-${name.slice(0, 16)}.png`]);
                const [, srcWidth, srcHeight] = GdkPixbuf.Pixbuf.get_file_info(source);
                if (!GLib.file_test(path, GLib.FileTest.EXISTS)) {
                    const small = GdkPixbuf.Pixbuf.new_from_file_at_scale(source, BLUR_WIDTH, -1, true);
                    const mixed = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, false, 8,
                        small.get_width(), small.get_height());
                    mixed.fill(TINT[scheme]);
                    small.composite(mixed, 0, 0, small.get_width(), small.get_height(),
                        0, 0, 1, 1, GdkPixbuf.InterpType.BILINEAR, BLUR_MIX[scheme]);
                    GLib.mkdir_with_parents(this._cacheDir, 0o700);
                    mixed.savev(path, 'png', [], []);
                }
                this._image = {path, width: srcWidth, height: srcHeight};
            } catch (e) {
                console.warn(`XeeonOS Shell: no blurred wallpaper: ${e.message}`);
            }
        }
        this._refreshAll();
    }

    // The style that makes an actor show its part of the blurred wallpaper,
    // as the wallpaper is placed on the monitor ("zoom": it covers it).
    _styleFor(actor) {
        if (!this._image || !actor.get_stage())
            return '';
        const [x, y] = actor.get_transformed_position();
        const monitor = Main.layoutManager.monitors.find(m =>
            x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height) ??
            Main.layoutManager.primaryMonitor;
        if (!monitor)
            return '';
        const scale = Math.max(monitor.width / this._image.width, monitor.height / this._image.height);
        const width = this._image.width * scale;
        const height = this._image.height * scale;
        const left = monitor.x + (monitor.width - width) / 2 - x;
        const top = monitor.y + (monitor.height - height) / 2 - y;
        // St sizes are in logical pixels: divide by the scale factor.
        const f = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        return `background-image: url("file://${this._image.path}");` +
            `background-size: ${width / f}px ${height / f}px;` +
            `background-position: ${left / f}px ${top / f}px;` +
            'background-repeat: no-repeat;';
    }

    _refresh(actor) {
        actor.set_style(this._styleFor(actor) || null);
    }

    _refreshAll() {
        for (const actor of this._targets.keys())
            this._refresh(actor);
        // The overview group has no layout: the background covers the
        // primary monitor, with its part of the wallpaper.
        const monitor = Main.layoutManager.primaryMonitor;
        if (monitor) {
            this._overview.set_position(monitor.x, monitor.y);
            this._overview.set_size(monitor.width, monitor.height);
            if (this._overview.get_stage())
                this._refresh(this._overview);
        }
    }

    // Blur behind an actor while it exists (dock, quick settings).
    add(actor) {
        if (this._targets.has(actor))
            return;
        this._targets.set(actor, true);
        actor.add_style_class_name('xeeonos-blurred');
        let pending = 0;
        const later = () => {
            if (pending)
                return;
            pending = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                pending = 0;
                this._refresh(actor);
                return GLib.SOURCE_REMOVE;
            });
        };
        actor.connectObject(
            'notify::allocation', later,
            'notify::mapped', later,
            'destroy', () => {
                if (pending)
                    GLib.source_remove(pending);
                this._targets.delete(actor);
            },
            this);
        this._refresh(actor);
    }

    destroy() {
        this._background.disconnectObject(this);
        this._interface.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        for (const actor of this._targets.keys()) {
            actor.disconnectObject(this);
            actor.remove_style_class_name('xeeonos-blurred');
            actor.set_style(null);
        }
        this._targets.clear();
        this._overview.destroy();
    }
}

// The dock (XeeonOS Dock, a Dash to Dock) and the quick settings get the
// blurred wallpaper behind them.
class BlurTargets {
    constructor(blur) {
        this._blur = blur;
        this._findDocks();
        Main.uiGroup.connectObject('child-added', () => this._findDocks(), this);
        const menu = Main.panel.statusArea.quickSettings?.menu;
        if (menu)
            this._blur.add(menu.box);
    }

    _findDocks() {
        for (const actor of Main.uiGroup.get_children()) {
            if (actor.name !== 'dashtodockContainer')
                continue;
            const background = actor.dash?._background;
            if (background)
                this._blur.add(background);
        }
    }

    destroy() {
        Main.uiGroup.disconnectObject(this);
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
        const cache = GLib.build_filenamev([GLib.get_user_cache_dir(), 'xeeonos-shell']);
        this._light = new LightShell();
        this._panel = new PanelLook();
        this._blur = new StaticBlur(cache);
        this._targets = new BlurTargets(this._blur);
        this._updates = new UpdateIndicator();
        Main.panel.statusArea.quickSettings.addExternalIndicator(this._updates);
    }

    disable() {
        this._updates?.destroy();
        this._targets?.destroy();
        this._blur?.destroy();
        this._panel?.destroy();
        this._light?.destroy();
        this._updates = this._targets = this._blur = this._panel = this._light = null;
    }
}
