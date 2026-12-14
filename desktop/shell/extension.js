// XeeonOS Shell: the look of the XeeonOS desktop (docs/desktop.md).
//
// GNOME's own shell, with two touches (stylesheet.css only styles them):
// - the top bar clear over the wallpaper, dark or white text by its
//   brightness, GNOME's black bar as soon as a window touches it;
// - the dock as dark glass: the wallpaper blurred behind it, a soft shadow.
// - Straight to the desktop after login, also when the dock was enabled
//   after the start.
// - XeeonOS updates: an icon in the top bar and a tile in the quick
//   settings while an update is ready (files written by XeeonOS Updates
//   and xctl, see docs/update-app.md); the tile opens XeeonOS Updates.

import Cairo from 'cairo';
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

// --- The wallpaper, small ----------------------------------------------------

// A 64-pixel-wide copy of the wallpaper of the current scheme, made once per
// wallpaper and kept in the user's cache: the top bar reads its brightness,
// the dock stretches it behind itself (stretched that much, it looks like a
// strong blur, and nothing is blurred again while the desktop is in use).
const SMALL_WIDTH = 64;

class SmallWallpaper {
    constructor(cacheDir, onChanged) {
        this._cacheDir = cacheDir;
        this._onChanged = onChanged;
        this.path = null;        // the small PNG
        this.pixbuf = null;
        this.width = this.height = 0; // size of the real wallpaper
        this._background = new Gio.Settings({schema_id: 'org.gnome.desktop.background'});
        this._interface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        this._background.connectObject('changed', () => this._reload(), this);
        this._interface.connectObject('changed::color-scheme', () => this._reload(), this);
        this._reload();
    }

    _source() {
        const dark = this._interface.get_string('color-scheme') === 'prefer-dark';
        let uri = this._background.get_string(dark ? 'picture-uri-dark' : 'picture-uri');
        if (!uri)
            uri = this._background.get_string('picture-uri');
        try {
            return Gio.File.new_for_uri(uri).get_path();
        } catch {
            return null;
        }
    }

    _reload() {
        this.path = null;
        this.pixbuf = null;
        const source = this._source();
        if (source && GLib.file_test(source, GLib.FileTest.EXISTS)) {
            try {
                const info = Gio.File.new_for_path(source).query_info('time::modified', 0, null);
                const stamp = info.get_attribute_uint64('time::modified');
                const name = GLib.compute_checksum_for_string(GLib.ChecksumType.SHA256,
                    `${source}:${stamp}:${SMALL_WIDTH}`, -1).slice(0, 16);
                const path = GLib.build_filenamev([this._cacheDir, `wallpaper-${name}.png`]);
                const [, width, height] = GdkPixbuf.Pixbuf.get_file_info(source);
                if (!GLib.file_test(path, GLib.FileTest.EXISTS)) {
                    const small = GdkPixbuf.Pixbuf.new_from_file_at_scale(source, SMALL_WIDTH, -1, true);
                    GLib.mkdir_with_parents(this._cacheDir, 0o700);
                    small.savev(path, 'png', [], []);
                }
                this.pixbuf = GdkPixbuf.Pixbuf.new_from_file(path);
                this.path = path;
                this.width = width;
                this.height = height;
            } catch (e) {
                console.warn(`XeeonOS Shell: no small wallpaper: ${e.message}`);
            }
        }
        this._onChanged();
    }

    // Mean brightness (0-1) of the top `fraction` of the wallpaper.
    topBrightness(fraction) {
        const p = this.pixbuf;
        if (!p)
            return 0;
        const rows = Math.max(1, Math.ceil(p.get_height() * fraction));
        const pixels = p.get_pixels();
        const stride = p.get_rowstride();
        const n = p.get_n_channels();
        let sum = 0;
        for (let y = 0; y < rows; y++) {
            for (let x = 0; x < p.get_width(); x++) {
                const i = y * stride + x * n;
                sum += 0.2126 * pixels[i] + 0.7152 * pixels[i + 1] + 0.0722 * pixels[i + 2];
            }
        }
        return sum / (rows * p.get_width() * 255);
    }

    destroy() {
        this._background.disconnectObject(this);
        this._interface.disconnectObject(this);
    }
}

// --- Top bar: clear over the wallpaper, black under a window -------------

// Over the wallpaper the bar is clear, its text and icons dark or white by
// the brightness of the wallpaper under it, with a soft shadow like the
// dock's (stylesheet.css: classes xeeonos-clear + xeeonos-on-light or
// xeeonos-on-dark). As soon as a window touches it (a maximized window, or
// one moved under it) and in the overview, it is GNOME's own bar again.
class TopBar {
    constructor(wallpaper) {
        this._wallpaper = wallpaper;
        this._state = '';
        this._windows = new Set();
        global.display.connectObject(
            'window-created', (_d, w) => this._watch(w),
            'restacked', () => this.update(),
            this);
        global.window_manager.connectObject('switch-workspace', () => this.update(), this);
        Main.overview.connectObject(
            'showing', () => this.update(),
            'hidden', () => this.update(),
            this);
        Main.layoutManager.connectObject('monitors-changed', () => this.update(), this);
        for (const actor of global.get_window_actors())
            this._watch(actor.meta_window);
        this.update();
    }

    _watch(win) {
        if (this._windows.has(win))
            return;
        this._windows.add(win);
        win.connectObject(
            'position-changed', () => this.update(),
            'size-changed', () => this.update(),
            'notify::minimized', () => this.update(),
            'unmanaged', () => {
                win.disconnectObject(this);
                this._windows.delete(win);
                this.update();
            },
            this);
    }

    _covered() {
        const panel = Main.panel;
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return false;
        const [, panelY] = panel.get_transformed_position();
        const bottom = panelY + panel.height;
        const workspace = global.workspace_manager.get_active_workspace();
        return workspace.list_windows().some(w =>
            w.showing_on_its_workspace() &&
            !w.minimized &&
            w.get_monitor() === monitor.index &&
            w.get_window_type() !== Meta.WindowType.DESKTOP &&
            w.get_frame_rect().y <= bottom);
    }

    update() {
        let state = 'solid';
        if (Main.overview.visible)
            state = 'overview';
        else if (!this._covered()) {
            const monitor = Main.layoutManager.primaryMonitor;
            const fraction = monitor ? Main.panel.height / monitor.height : 0.03;
            state = this._wallpaper.topBrightness(fraction) > 0.55 ? 'on light' : 'on dark';
        }
        if (state === this._state)
            return;
        this._state = state;
        console.log(`XeeonOS Shell: top bar ${state === 'on light' || state === 'on dark' ? `clear (${state})` : state}`);
        const panel = Main.panel;
        const clear = state.startsWith('on ');
        for (const [name, on] of [
            ['xeeonos-clear', clear],
            ['xeeonos-on-light', state === 'on light'],
            ['xeeonos-on-dark', state === 'on dark'],
        ]) {
            if (on)
                panel.add_style_class_name(name);
            else
                panel.remove_style_class_name(name);
        }
    }

    destroy() {
        for (const win of this._windows)
            win.disconnectObject(this);
        this._windows.clear();
        global.display.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        for (const name of ['xeeonos-clear', 'xeeonos-on-light', 'xeeonos-on-dark'])
            Main.panel.remove_style_class_name(name);
    }
}

// --- Dock: dark glass with a shadow -----------------------------------------

// Behind XeeonOS Dock (a Dash to Dock), a drawing of our own: a soft shadow
// and, clipped to the dock's rounded corners, the small wallpaper stretched
// (blurred) under a dark tint. It lives in the shell's top layer just below
// the dock and follows the dock's background, so nothing of it is clipped by
// the dock (the shadow drawn by the dock itself was cut at its edges) and no
// picture is drawn as a rectangle behind rounded corners (the grey square of
// 26.12-testing.318). The dock's own background is transparent
// (stylesheet.css).
//
// The shadow is GNOME's own window shadow (libadwaita window.csd):
//   box-shadow: 0 0 14px 5px rgba(0,0,0,.15), 0 0 5px 2px rgba(0,0,0,.10),
//               0 0 0 1px rgba(0,0,0,.05);
// each layer [blur, spread, alpha], CSS blur = 2 sigma of a Gaussian.
const SHADOW_LAYERS = [[14, 5, 0.15], [5, 2, 0.10], [0, 1, 0.05]];
const SHADOW = 27;             // room around the dock: 5 + 1.5 * 14, rounded up
const SHADOW_Y = 0;            // centred, like the windows' shadow
const TINT = [36 / 255, 36 / 255, 40 / 255, 0.62];

// P(X > z) for a standard normal X (Abramowitz-Stegun 7.1.26 erf).
function gaussianTail(z) {
    const x = Math.abs(z) / Math.SQRT2;
    const t = 1 / (1 + 0.3275911 * x);
    const erf = 1 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t -
        0.284496736) * t + 0.254829592) * t * Math.exp(-x * x);
    return z >= 0 ? (1 - erf) / 2 : (1 + erf) / 2;
}

const DockGlass = GObject.registerClass(
class DockGlass extends St.DrawingArea {
    constructor(wallpaper, container) {
        super({name: 'xeeonosDockGlass', reactive: false});
        this._wallpaper = wallpaper;
        this._container = container;
        this._background = container.dash._background;
        this._surface = null;
        this._surfacePath = null;
        Main.uiGroup.insert_child_below(this, container);
        // Clears the dock's own background (stylesheet.css): the class
        // makes our rule beat Dash to Dock's built-in theme.
        container.add_style_class_name('xeeonos-glass');
        // Every actor between the dock's background and the shell's top
        // layer: the dock moves by moving them (intellihide slides it).
        for (let a = this._background; a && a !== Main.uiGroup; a = a.get_parent()) {
            a.connectObject(
                'notify::allocation', () => this._sync(),
                'notify::translation-x', () => this._sync(),
                'notify::translation-y', () => this._sync(),
                'notify::mapped', () => this._sync(),
                'notify::opacity', () => this._sync(),
                this);
        }
        this._background.connectObject('destroy', () => this.destroy(), this);
        this._sync();
        console.log('XeeonOS Shell: dock glass on');
    }

    // One journal line each time the glass changes state (CI reads them).
    _state(state) {
        if (state === this._lastState)
            return;
        this._lastState = state;
        console.log(`XeeonOS Shell: dock glass ${state}`);
    }

    _sync() {
        const bg = this._background;
        if (!bg.mapped || !bg.get_stage()) {
            this.hide();
            this._state('hidden (dock not mapped)');
            return;
        }
        const f = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const [x, y] = bg.get_transformed_position();
        const [w, h] = bg.get_transformed_size();
        // Intellihide slides the dock out of the screen: hide the glass too,
        // or its shadow peeks out at the screen edge.
        const monitor = Main.layoutManager.findMonitorForActor(bg);
        if (monitor && (y >= monitor.y + monitor.height - 1 ||
                        y + h <= monitor.y + 1 ||
                        x >= monitor.x + monitor.width - 1 ||
                        x + w <= monitor.x + 1)) {
            this.hide();
            this._state('hidden (dock off screen)');
            return;
        }
        // Always right under the dock, never over it.
        if (this.get_parent() === Main.uiGroup &&
            this._container.get_parent() === Main.uiGroup &&
            this.get_next_sibling() !== this._container)
            Main.uiGroup.set_child_below_sibling(this, this._container);
        this.set_position(Math.round(x - SHADOW * f), Math.round(y - SHADOW * f));
        this.set_size(Math.round(w + 2 * SHADOW * f), Math.round(h + (2 * SHADOW + SHADOW_Y) * f));
        this.opacity = this._container.opacity;
        this.show();
        this.queue_repaint();
        const below = this.get_next_sibling() === this._container;
        this._state(`shown ${Math.round(w)}x${Math.round(h)}+${Math.round(x)}+${Math.round(y)}` +
            ` opacity ${this.opacity}${below ? '' : ' NOT under the dock'}`);
    }

    wallpaperChanged() {
        this._surface = null;
        this._surfacePath = null;
        this.queue_repaint();
    }

    _rounded(cr, x, y, w, h, r) {
        r = Math.min(r, w / 2, h / 2);
        cr.newSubPath();
        cr.arc(x + w - r, y + r, r, -Math.PI / 2, 0);
        cr.arc(x + w - r, y + h - r, r, 0, Math.PI / 2);
        cr.arc(x + r, y + h - r, r, Math.PI / 2, Math.PI);
        cr.arc(x + r, y + r, r, Math.PI, 3 * Math.PI / 2);
        cr.closePath();
    }

    vfunc_repaint() {
        // Everything in the actor's own pixels (stage pixels; St sizes
        // already include the scale factor), whatever the surface's.
        const cr = this.get_context();
        const f = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const [width] = this.get_surface_size();
        const W = this.width, H = this.height;
        if (!this._painted) {
            this._painted = true;
            console.log(`XeeonOS Shell: dock glass painted ${W}x${H} (surface ${width})`);
        }
        if (W <= 0 || H <= 0) {
            cr.$dispose();
            return;
        }
        cr.scale(width / W, width / W);
        const s = SHADOW * f, sy = SHADOW_Y * f;
        const w = W - 2 * s, h = H - 2 * s - sy;
        const r = this._background.get_theme_node().get_border_radius(St.Corner.TOPLEFT) || 24 * f;

        // The shadow, ring by ring outside the dock (the glass is see-through,
        // so nothing is drawn under it): at distance d from the dock's edge a
        // layer covers alpha * P(blurred edge beyond d), the Gaussian tail.
        cr.setFillRule(Cairo.FillRule.EVEN_ODD);
        for (let d = 0; d < s; d += 1) {
            let clear = 1;
            for (const [blur, spread, alpha] of SHADOW_LAYERS) {
                const sigma = blur / 2 * f;
                const x = d + 0.5 - spread * f;
                const cover = sigma > 0 ? gaussianTail(x / sigma) : (x < 0 ? 1 : 0);
                clear *= 1 - alpha * cover;
            }
            const a = 1 - clear;
            if (a < 0.002)
                break;
            cr.setSourceRGBA(0, 0, 0, a);
            this._rounded(cr, s - d - 1, s + sy - d - 1, w + 2 * (d + 1), h + 2 * (d + 1), r + d + 1);
            this._rounded(cr, s - d, s + sy - d, w + 2 * d, h + 2 * d, r + d);
            cr.fill();
        }
        cr.setFillRule(Cairo.FillRule.WINDING);

        // The glass: the stretched wallpaper as it lies under the dock,
        // then the tint, clipped to the dock's shape.
        cr.save();
        this._rounded(cr, s, s, w, h, r);
        cr.clip();
        const wp = this._wallpaper;
        if (wp.path && wp.path !== this._surfacePath) {
            try {
                this._surface = Cairo.ImageSurface.createFromPNG(wp.path);
                this._surfacePath = wp.path;
            } catch {
                this._surface = null;
            }
        }
        const [ax, ay] = this.get_transformed_position();
        const monitor = Main.layoutManager.monitors.find(m =>
            ax + W / 2 >= m.x && ax + W / 2 < m.x + m.width && ay >= m.y && ay < m.y + m.height) ??
            Main.layoutManager.primaryMonitor;
        if (this._surface && monitor && wp.width) {
            // "zoom": the wallpaper covers the monitor.
            const zoom = Math.max(monitor.width / wp.width, monitor.height / wp.height);
            const shown = wp.width * zoom;   // wallpaper width on screen
            const left = monitor.x + (monitor.width - wp.width * zoom) / 2;
            const top = monitor.y + (monitor.height - wp.height * zoom) / 2;
            cr.save();
            cr.translate(left - ax, top - ay);
            const k = shown / SMALL_WIDTH;
            cr.scale(k, k);
            cr.setSourceSurface(this._surface, 0, 0);
            const pattern = cr.getSource();
            pattern.setFilter(Cairo.Filter.BILINEAR);
            pattern.setExtend(Cairo.Extend.PAD);
            cr.paint();
            cr.restore();
        }
        cr.setSourceRGBA(...TINT);
        cr.paint();
        cr.restore();

        // A thin light edge, like GNOME's popovers in dark.
        cr.setSourceRGBA(1, 1, 1, 0.06);
        cr.setLineWidth(f);
        this._rounded(cr, s + f / 2, s + f / 2, w - f, h - f, r - f / 2);
        cr.stroke();
        cr.$dispose();
    }

    destroy() {
        for (let a = this._background; a && a !== Main.uiGroup; a = a.get_parent())
            a.disconnectObject(this);
        this._background.disconnectObject(this);
        this._container.remove_style_class_name('xeeonos-glass');
        super.destroy();
    }
});

// Finds XeeonOS Dock (also when it comes after us or is rebuilt) and keeps
// one glass behind each.
class DockGlasses {
    constructor(wallpaper) {
        this._wallpaper = wallpaper;
        this._glasses = new Map(); // container -> DockGlass
        Main.uiGroup.connectObject(
            'child-added', () => this._find(),
            'child-removed', () => this._find(),
            this);
        this._find();
    }

    _find() {
        // Adding a glass adds a child to uiGroup, which calls us again: the
        // glass must be known before it is created (26.12 PR #96 stacked
        // ~200 glasses over the dock and hid its icons).
        if (this._finding)
            return;
        this._finding = true;
        try {
            this._findDocks();
        } finally {
            this._finding = false;
        }
        if (this._glasses.size !== this._logged) {
            this._logged = this._glasses.size;
            console.log(`XeeonOS Shell: dock glasses ${this._glasses.size}`);
        }
    }

    _findDocks() {
        for (const actor of Main.uiGroup.get_children()) {
            if (actor.name !== 'dashtodockContainer' || this._glasses.has(actor))
                continue;
            if (!actor.dash?._background)
                continue;
            this._glasses.set(actor, null);
            const glass = new DockGlass(this._wallpaper, actor);
            this._glasses.set(actor, glass);
            actor.connectObject('destroy', () => {
                this._glasses.get(actor)?.destroy();
                this._glasses.delete(actor);
            }, this);
        }
    }

    wallpaperChanged() {
        for (const glass of this._glasses.values())
            glass?.wallpaperChanged();
    }

    destroy() {
        Main.uiGroup.disconnectObject(this);
        for (const [actor, glass] of this._glasses) {
            actor.disconnectObject(this);
            glass?.destroy();
        }
        this._glasses.clear();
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
        this._wallpaper = new SmallWallpaper(cache, () => {
            this._bar?.update();
            this._glasses?.wallpaperChanged();
        });
        this._bar = new TopBar(this._wallpaper);
        this._glasses = new DockGlasses(this._wallpaper);
        this._login = new LoginOverview();
        this._updates = new UpdateIndicator();
        Main.panel.statusArea.quickSettings.addExternalIndicator(this._updates);
    }

    disable() {
        this._updates?.destroy();
        this._login?.destroy();
        this._glasses?.destroy();
        this._bar?.destroy();
        this._wallpaper?.destroy();
        this._updates = this._login = this._glasses = this._bar = this._wallpaper = null;
    }
}
