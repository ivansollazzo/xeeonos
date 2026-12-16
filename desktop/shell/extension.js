// XeeonOS Shell: the look of the XeeonOS desktop (docs/desktop.md).
//
// GNOME's own shell, with two touches (stylesheet.css only styles them):
// - the top bar clear over the wallpaper: under it the wallpaper blurred
//   and veiled, both fading out downwards; light veil and dark text over a
//   light wallpaper, dark veil and white text otherwise (one threshold on
//   the brightness of the strip under the bar); GNOME's black bar as soon
//   as a window touches it;
// - the dock as dark glass: the wallpaper blurred behind it under the
//   bar's dark veil, always (also over a light wallpaper), a soft shadow.
// - the menus (quick settings, calendar, every popup menu) as dark glass:
//   what is under them (windows or wallpaper) blurred live, under a veil;
// - the overview and the app grid over the blurred, darkened wallpaper.
// - Straight to the desktop after login, also when the dock was enabled
//   after the start.
// - XeeonOS updates: an icon in the top bar and a tile in the quick
//   settings while an update is ready (files written by XeeonOS Updates
//   and xctl, see docs/update-app.md); the tile opens XeeonOS Updates.

import Cairo from 'cairo';
import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import {PopupMenu} from 'resource:///org/gnome/shell/ui/popupMenu.js';
import * as WorkspaceAnimation from 'resource:///org/gnome/shell/ui/workspaceAnimation.js';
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

// --- Once per frame ---------------------------------------------------------

// Runs `callback` once, just before the next frame is drawn, however many
// times it is asked meanwhile: dragging a window or sliding the dock
// changes things on every frame, and checking them more often than the
// screen is drawn is wasted (the lag Ivan saw on 26.12 testing).
class OncePerFrame {
    constructor(callback) {
        this._callback = callback;
        this._id = 0;
    }

    queue() {
        if (this._id)
            return;
        this._id = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._id = 0;
            this._callback();
            return GLib.SOURCE_REMOVE;
        });
    }

    cancel() {
        if (this._id)
            global.compositor.get_laters().remove(this._id);
        this._id = 0;
    }
}

// Runs `callback` once, when the main loop is idle, however many times it
// is asked meanwhile.
class IdleOnce {
    constructor(callback) {
        this._callback = callback;
        this._id = 0;
    }

    queue() {
        if (this._id)
            return;
        this._id = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._id = 0;
            this._callback();
            return GLib.SOURCE_REMOVE;
        });
    }

    cancel() {
        if (this._id)
            GLib.source_remove(this._id);
        this._id = 0;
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

    // Where the wallpaper lies on a monitor ("zoom": it covers the
    // monitor): its top-left corner and the size of one small pixel, in
    // stage pixels. Null without a wallpaper.
    placement(monitor) {
        if (!this.pixbuf || !monitor || !this.width)
            return null;
        const zoom = Math.max(monitor.width / this.width, monitor.height / this.height);
        return {
            left: monitor.x + (monitor.width - this.width * zoom) / 2,
            top: monitor.y + (monitor.height - this.height * zoom) / 2,
            pixel: this.width * zoom / this.pixbuf.get_width(),
        };
    }

    // Mean linear luminance (0-1, WCAG's) of the wallpaper under a rectangle
    // of the screen (stage pixels), read from the small copy: stretched
    // that much it is the blurred wallpaper the bar and the dock show.
    luminance(monitor, x, y, w, h) {
        const at = this.placement(monitor);
        if (!at)
            return 0;
        // The same rectangle of the same wallpaper: the same answer.
        const key = `${this.path} ${monitor.x},${monitor.y},${monitor.width},${monitor.height} ${x},${y},${w},${h}`;
        if (key === this._luminanceKey)
            return this._luminance;
        const p = this.pixbuf;
        const pw = p.get_width(), ph = p.get_height();
        const clamp = (v, max) => Math.min(max - 1, Math.max(0, v));
        const x0 = clamp(Math.floor((x - at.left) / at.pixel), pw);
        const x1 = clamp(Math.ceil((x + w - at.left) / at.pixel) - 1, pw);
        const y0 = clamp(Math.floor((y - at.top) / at.pixel), ph);
        const y1 = clamp(Math.ceil((y + h - at.top) / at.pixel) - 1, ph);
        const pixels = p.get_pixels();
        const stride = p.get_rowstride();
        const n = p.get_n_channels();
        const lin = c => {
            c /= 255;
            return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
        };
        let sum = 0, count = 0;
        for (let py = y0; py <= y1; py++) {
            for (let px = x0; px <= x1; px++) {
                const i = py * stride + px * n;
                sum += 0.2126 * lin(pixels[i]) + 0.7152 * lin(pixels[i + 1]) +
                    0.0722 * lin(pixels[i + 2]);
                count++;
            }
        }
        this._luminanceKey = key;
        this._luminance = count ? sum / count : 0;
        return this._luminance;
    }

    // Paints the stretched small wallpaper, as it lies on `monitor`, into a
    // Cairo context whose origin is at stage position (ax, ay).
    paint(cr, monitor, ax, ay) {
        const at = this.placement(monitor);
        if (!at || !this.path)
            return false;
        if (this.path !== this._surfacePath) {
            try {
                this._surface = Cairo.ImageSurface.createFromPNG(this.path);
                this._surfacePath = this.path;
            } catch {
                this._surface = null;
                this._surfacePath = null;
            }
        }
        if (!this._surface)
            return false;
        cr.save();
        cr.translate(at.left - ax, at.top - ay);
        cr.scale(at.pixel, at.pixel);
        cr.setSourceSurface(this._surface, 0, 0);
        const pattern = cr.getSource();
        pattern.setFilter(Cairo.Filter.BILINEAR);
        pattern.setExtend(Cairo.Extend.PAD);
        cr.paint();
        cr.restore();
        return true;
    }

    destroy() {
        this._background.disconnectObject(this);
        this._interface.disconnectObject(this);
    }
}

// --- Top bar: clear over the wallpaper, black under a window -------------

// One rule for the bar, whatever the light/dark mode: the mean
// linear luminance of the (blurred) wallpaper under the bar. Above LIGHT:
// light veil and dark text and icons; below: dark veil and white.
const LIGHT = 0.5;
// The veils, as [r, g, b, alpha at their strongest].
const VEIL_LIGHT = [250 / 255, 250 / 255, 250 / 255, 0.62];
const VEIL_DARK = [0, 0, 0, 0.50];

// Under the clear bar, in the background layer (above the wallpaper, below
// every window): the wallpaper blurred and veiled, both fading out over
// twice the bar's height. The blur is the small wallpaper stretched, whole
// up to 60% of the bar and then fading as (1 - t)^1.3; the veil fades as
// (1 - y / height)^1.8 (the "E3" mockups).
const BAR_FADE = 2;

const BarVeil = GObject.registerClass(
class BarVeil extends St.DrawingArea {
    // In the background layer, or (`parent`) on top of one of the pictures
    // of a workspace that GNOME slides while switching workspaces.
    constructor(wallpaper, parent = null) {
        super({name: 'xeeonosBarVeil', reactive: false, visible: false});
        this._wallpaper = wallpaper;
        this._light = false;
        this._main = !parent;
        (parent ?? Main.layoutManager._backgroundGroup).add_child(this);
    }

    // Placed over the top of `monitor`, light or dark veil, at (x, y) in
    // its parent (the monitor's origin in the background layer).
    place(monitor, light, x = monitor.x, y = monitor.y) {
        // Above the wallpaper, also when GNOME made a new background actor
        // (it puts them at the bottom, but stay sure).
        const group = this.get_parent();
        if (this._main && group.get_last_child() !== this)
            group.set_child_above_sibling(this, null);
        const height = Math.round(Main.panel.height * BAR_FADE);
        this.set_position(x, y);
        this.set_size(monitor.width, height);
        this._monitor = monitor;
        this._light = light;
        this.show();
        this.queue_repaint();
    }

    vfunc_repaint() {
        const cr = this.get_context();
        const [width] = this.get_surface_size();
        const W = this.width, H = this.height;
        if (W <= 0 || H <= 0 || !this._monitor) {
            cr.$dispose();
            return;
        }
        cr.scale(width / W, width / W);
        const bar = Main.panel.height;
        const steps = 12;
        // The blurred wallpaper, through a mask that fades it out.
        cr.pushGroup();
        // The wallpaper as it lies on the monitor, from the monitor's top
        // left corner: also while a workspace slides, the blur slides with
        // the wallpaper under it.
        const painted = this._wallpaper.paint(cr, this._monitor,
            this._monitor.x, this._monitor.y);
        cr.popGroupToSource();
        if (painted) {
            const mask = new Cairo.LinearGradient(0, 0, 0, H);
            const sharp = Math.min(0.99, 0.6 * bar / H);
            mask.addColorStopRGBA(0, 0, 0, 0, 1);
            for (let i = 0; i <= steps; i++) {
                const t = i / steps;
                mask.addColorStopRGBA(sharp + (1 - sharp) * t, 0, 0, 0, (1 - t) ** 1.3);
            }
            cr.mask(mask);
        }
        // The veil.
        const [r, g, b, alpha] = this._light ? VEIL_LIGHT : VEIL_DARK;
        const veil = new Cairo.LinearGradient(0, 0, 0, H);
        for (let i = 0; i <= steps; i++) {
            const t = i / steps;
            veil.addColorStopRGBA(t, r, g, b, alpha * (1 - t) ** 1.8);
        }
        cr.setSource(veil);
        cr.paint();
        cr.$dispose();
        if (!this._painted && this._main) {
            this._painted = true;
            console.log(`XeeonOS Shell: bar veil painted ${W}x${H}`);
        }
    }
});

// Over the wallpaper the bar is clear, over the veil above, its text and
// icons dark or white, with a soft shadow like the dock's (stylesheet.css:
// classes xeeonos-clear + xeeonos-on-light or xeeonos-on-dark). As soon as
// a window touches it (a maximized window, or one moved under it) and in
// the overview, it is GNOME's own bar again, and the veil goes.
//
// While workspaces slide (switching workspace), GNOME shows above every
// window a picture of each workspace with its own copy of the wallpaper,
// which hid the veil for the whole slide: each picture whose workspace has
// a clear bar gets a veil of its own, which slides with it.
class TopBar {
    constructor(wallpaper) {
        this._wallpaper = wallpaper;
        this._state = '';
        this.light = null;
        this._veil = new BarVeil(wallpaper);
        this._windows = new Set();
        // Windows moving or resizing: one check per frame, not per signal.
        this._frame = new OncePerFrame(() => this.update());
        global.display.connectObject(
            'window-created', (_d, w) => this._watch(w),
            'restacked', () => this._frame.queue(),
            this);
        global.window_manager.connectObject('switch-workspace', () => this._frame.queue(), this);
        Main.overview.connectObject(
            'showing', () => this.update(),
            'hidden', () => this.update(),
            this);
        Main.layoutManager.connectObject('monitors-changed', () => this.update(true), this);
        Main.panel.connectObject('notify::height', () => this.update(true), this);
        for (const actor of global.get_window_actors())
            this._watch(actor.meta_window);
        this._injections = new InjectionManager();
        const bar = this;
        this._injections.overrideMethod(WorkspaceAnimation.WorkspaceBackground.prototype,
            '_createBackground', create => function (...args) {
                const result = create.call(this, ...args);
                try {
                    bar._veilSwitch(this, this._workspace, this._monitor);
                } catch (e) {
                    console.warn(`XeeonOS Shell: veil while switching: ${e.message}`);
                }
                return result;
            });
        this.update();
    }

    // A veil on the picture of `workspace` that GNOME slides, if the bar
    // is clear on that workspace (positions inside the picture are from the
    // monitor's top left corner).
    _veilSwitch(picture, workspace, monitor) {
        const primary = Main.layoutManager.primaryMonitor;
        if (!workspace || !primary || monitor?.index !== primary.index ||
            this.light === null || this._covered(workspace))
            return;
        const veil = new BarVeil(this._wallpaper, picture);
        veil.place(primary, this.light, 0, 0);
        if (!this._switchLogged) {
            this._switchLogged = true;
            console.log('XeeonOS Shell: bar veil while switching workspace');
        }
    }

    _watch(win) {
        if (this._windows.has(win))
            return;
        this._windows.add(win);
        win.connectObject(
            'position-changed', () => this._frame.queue(),
            'size-changed', () => this._frame.queue(),
            'notify::minimized', () => this._frame.queue(),
            'unmanaged', () => {
                win.disconnectObject(this);
                this._windows.delete(win);
                this._frame.queue();
            },
            this);
    }

    // True when a window of `workspace` touches the bar.
    _covered(workspace = global.workspace_manager.get_active_workspace()) {
        const panel = Main.panel;
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return false;
        const [, panelY] = panel.get_transformed_position();
        const bottom = panelY + panel.height;
        return workspace.list_windows().some(w =>
            w.showing_on_its_workspace() &&
            !w.minimized &&
            w.get_monitor() === monitor.index &&
            w.get_window_type() !== Meta.WindowType.DESKTOP &&
            w.get_frame_rect().y <= bottom);
    }

    // `again`: the wallpaper, the monitors or the bar changed, draw again.
    update(again = false) {
        const monitor = Main.layoutManager.primaryMonitor;
        let light = false;
        let lum = 0;
        if (monitor) {
            lum = this._wallpaper.luminance(monitor, monitor.x, monitor.y,
                monitor.width, Math.max(1, Main.panel.height));
            light = lum > LIGHT;
        }
        if (light !== this.light) {
            this.light = light;
            console.log(`XeeonOS Shell: look ${light ? 'light' : 'dark'} (luminance ${lum.toFixed(3)})`);
            again = true;
        }
        let state = 'solid';
        if (Main.overview.visible)
            state = 'overview';
        else if (monitor && !this._covered())
            state = light ? 'on light' : 'on dark';
        if (state === this._state && !again)
            return;
        const changed = state !== this._state;
        this._state = state;
        if (state.startsWith('on ') && monitor)
            this._veil.place(monitor, light);
        else
            this._veil.hide();
        if (!changed)
            return;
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
        this._injections.clear();
        this._frame.cancel();
        for (const win of this._windows)
            win.disconnectObject(this);
        this._windows.clear();
        global.display.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        Main.panel.disconnectObject(this);
        this._veil.destroy();
        for (const name of ['xeeonos-clear', 'xeeonos-on-light', 'xeeonos-on-dark'])
            Main.panel.remove_style_class_name(name);
    }
}

// --- Dock: dark glass with a shadow -----------------------------------------

// Behind XeeonOS Dock (a Dash to Dock), a drawing of our own: a soft shadow
// and, clipped to the dock's rounded corners, the small wallpaper stretched
// (blurred) under the bar's dark veil. Always dark, whatever the wallpaper:
// GNOME's white app icons (Settings, Software) stay readable, and it is the
// same in the overview. It lives in the shell's top layer just below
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

// P(X > z) for a standard normal X (Abramowitz-Stegun 7.1.26 erf).
function gaussianTail(z) {
    const x = Math.abs(z) / Math.SQRT2;
    const t = 1 / (1 + 0.3275911 * x);
    const erf = 1 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t -
        0.284496736) * t + 0.254829592) * t * Math.exp(-x * x);
    return z >= 0 ? (1 - erf) / 2 : (1 + erf) / 2;
}

// A rounded rectangle as a Cairo path.
function roundedPath(cr, x, y, w, h, r) {
    r = Math.max(0, Math.min(r, w / 2, h / 2));
    cr.newSubPath();
    cr.arc(x + w - r, y + r, r, -Math.PI / 2, 0);
    cr.arc(x + w - r, y + h - r, r, 0, Math.PI / 2);
    cr.arc(x + r, y + h - r, r, Math.PI / 2, Math.PI);
    cr.arc(x + r, y + r, r, Math.PI, 3 * Math.PI / 2);
    cr.closePath();
}

const DockGlass = GObject.registerClass(
class DockGlass extends St.DrawingArea {
    constructor(wallpaper, container) {
        super({name: 'xeeonosDockGlass', reactive: false});
        this._wallpaper = wallpaper;
        this._container = container;
        this._background = container.dash._background;
        Main.uiGroup.insert_child_below(this, container);
        // Clears the dock's own background (stylesheet.css): the class
        // makes our rule beat Dash to Dock's built-in theme.
        container.add_style_class_name('xeeonos-glass');
        // Every actor between the dock's background and the shell's top
        // layer: the dock moves by moving them (intellihide slides it).
        // Many of them change on the same frame: one sync per frame.
        this._frame = new OncePerFrame(() => this._sync());
        this._settle = 0;
        this._size = '';
        this._place = '';
        for (let a = this._background; a && a !== Main.uiGroup; a = a.get_parent()) {
            a.connectObject(
                'notify::allocation', () => this._frame.queue(),
                'notify::translation-x', () => this._frame.queue(),
                'notify::translation-y', () => this._frame.queue(),
                'notify::mapped', () => this._frame.queue(),
                'notify::opacity', () => this._frame.queue(),
                this);
        }
        this._background.connectObject('destroy', () => this.destroy(), this);
        this._sync();
        console.log('XeeonOS Shell: dock glass on');
    }

    // One journal line each time the glass changes state (CI reads them):
    // `kind` is the state without the position, so a dock that only moves
    // (sliding in and out) writes nothing.
    _state(state, kind = state) {
        if (kind === this._lastState)
            return;
        this._lastState = kind;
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
        // Not allocated yet (the first sync, seen as "shown NaNxNaN").
        if (![x, y, w, h].every(Number.isFinite) || w <= 0 || h <= 0) {
            this.hide();
            this._state('hidden (dock not allocated)');
            return;
        }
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
        // Moving costs nothing: the drawing already made goes along. It is
        // drawn again (shadow and glass, on the CPU) only when the dock
        // changes size, and once the dock stops somewhere else, for the
        // wallpaper under it.
        const px = Math.round(x - SHADOW * f), py = Math.round(y - SHADOW * f);
        const size = `${Math.round(w + 2 * SHADOW * f)}x${Math.round(h + (2 * SHADOW + SHADOW_Y) * f)}`;
        const place = `${px},${py}`;
        this.set_position(px, py);
        if (size !== this._size) {
            this._size = size;
            this._place = place;
            const [sw, sh] = size.split('x').map(Number);
            this.set_size(sw, sh);
            this.queue_repaint();
        } else if (place !== this._place) {
            this._place = place;
            this._repaintLater();
        }
        this.opacity = this._container.opacity;
        this.show();
        const below = this.get_next_sibling() === this._container;
        const kind = `shown ${Math.round(w)}x${Math.round(h)} opacity ${this.opacity}${below ? '' : ' NOT under the dock'}`;
        this._state(`shown ${Math.round(w)}x${Math.round(h)}+${Math.round(x)}+${Math.round(y)}` +
            ` opacity ${this.opacity}${below ? '' : ' NOT under the dock'}`, kind);
    }

    // Draws again 150 ms after the last move.
    _repaintLater() {
        if (this._settle)
            GLib.source_remove(this._settle);
        this._settle = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 150, () => {
            this._settle = 0;
            this.queue_repaint();
            return GLib.SOURCE_REMOVE;
        });
    }

    wallpaperChanged() {
        this.queue_repaint();
    }

    _rounded(cr, x, y, w, h, r) {
        roundedPath(cr, x, y, w, h, r);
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
        const [ax, ay] = this.get_transformed_position();
        const monitor = Main.layoutManager.monitors.find(m =>
            ax + W / 2 >= m.x && ax + W / 2 < m.x + m.width && ay >= m.y && ay < m.y + m.height) ??
            Main.layoutManager.primaryMonitor;
        this._wallpaper.paint(cr, monitor, ax, ay);
        cr.setSourceRGBA(...VEIL_DARK);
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
        this._frame.cancel();
        if (this._settle)
            GLib.source_remove(this._settle);
        this._settle = 0;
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

// --- Menus: dark glass, blurred live -------------------------------------

// Every popup menu of the shell (quick settings, calendar, the bar's and the
// dock's menus, the desktop's right-click menu) gets, behind its content,
// what is under it (windows or wallpaper) blurred live under a dark veil,
// clipped to its rounded corners: a copy of the windows' layer
// (Clutter.Clone of global.window_group, so the menu itself is not in it)
// placed where the menu is, blurred by GNOME's own Shell.BlurEffect, and a
// small shader of ours (GlassMask) for the veil, the rounded corners and
// the faint light edge. The copy is drawn only while the menu is open.
//
// Under it, drawn once per opening, the static glass of the earlier
// versions: the wallpaper blurred under the same veil when only the
// wallpaper is under the menu, GNOME's own colour otherwise. It is what
// shows if the live blur cannot be made, and in the first frame of a menu.
//
// The glass is drawn on the menu's BoxPointer border area (an
// St.DrawingArea that GNOME puts under the content and draws nothing on in
// its theme), clipped to the content's rounded corners: no actor of ours to
// keep in step with the menu's animations, and no picture drawn as a
// rectangle behind rounded corners. The content's own background is made
// transparent (class xeeonos-glass, stylesheet.css), and its opaque cards
// and buttons translucent; behind them we paint either the glass or
// GNOME's own colour, read from the theme before our class is added.
const MENU_VEIL = [0, 0, 0, 0.70];
// The live blur: GNOME's blur radius, in logical pixels; the copy reaches
// this far beyond the menu, so its edges blur what is around the menu and
// not the transparent outside.
const MENU_BLUR = 30;

// Veil, rounded corners and edge on what the live blur made (premultiplied
// colours): `size` and `radius` in logical pixels, the texture's
// coordinates span the menu.
const GLASS_DECLARATIONS = `
uniform vec2 size;
uniform float radius;
uniform float veil;
`;
const GLASS_CODE = `
vec2 p = cogl_tex_coord_in[0].xy * size;
vec2 half_size = size * 0.5;
vec2 d = abs(p - half_size) - (half_size - vec2(radius));
float sdf = length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - radius;
float inside = clamp(0.5 - sdf, 0.0, 1.0);
float edge = clamp(1.0 - abs(sdf + 0.5), 0.0, 1.0);
cogl_color_out.rgb = cogl_color_out.rgb * (1.0 - veil) + vec3(0.08 * edge);
cogl_color_out *= inside;
`;

const GlassMask = GObject.registerClass(
class GlassMask extends Clutter.ShaderEffect {
    vfunc_get_static_snippet() {
        return Cogl.Snippet.new(Cogl.SnippetHook.FRAGMENT,
            GLASS_DECLARATIONS, GLASS_CODE);
    }

    shape(width, height, radius) {
        this.set_uniform_float('size', 2, [width, height]);
        this.set_uniform_float('radius', 1, [radius]);
        this.set_uniform_float('veil', 1, [MENU_VEIL[3]]);
    }
});

class MenuGlass {
    constructor(wallpaper) {
        this._wallpaper = wallpaper;
        this._menus = new Set();
        this._cache = new Map(); // monitor index -> {key, surface}
        this._injections = new InjectionManager();
        const glass = this;
        this._injections.overrideMethod(PopupMenu.prototype, 'open', open => function (...args) {
            const result = open.call(this, ...args);
            try {
                glass._attach(this);
            } catch (e) {
                console.warn(`XeeonOS Shell: menu glass: ${e.message}`);
            }
            return result;
        });
    }

    _attach(menu) {
        const border = menu._boxPointer?._border;
        if (!border || !menu.box)
            return;
        if (!this._menus.has(menu)) {
            this._menus.add(menu);
            const node = menu.box.get_theme_node();
            menu._xeeonosSolid = node.get_background_color();
            menu._xeeonosEdge = node.get_border_color(St.Side.TOP);
            menu.box.add_style_class_name('xeeonos-glass');
            border.connectObject('repaint', () => this._paint(menu, border), this);
            menu.connectObject('destroy', () => this._forget(menu), this);
            try {
                this._makeLive(menu, border);
            } catch (e) {
                console.warn(`XeeonOS Shell: menu live blur: ${e.message}`);
            }
        }
        // What is under the menu is looked at once per opening, at its
        // first paint (the menu has its place only then).
        menu._xeeonosBare = null;
        border.queue_repaint();
        menu._xeeonosLive?.place.queue();
    }

    // The glass of a whole monitor, made once per wallpaper and monitor:
    // the stretched wallpaper with the veil already on it, at half size (it
    // is a strong blur, half size loses nothing). Painting a menu is then one
    // copy of a piece of it, also while a menu grows (quick settings
    // submenus), never the wallpaper and the veil again.
    _glassFor(monitor) {
        const key = `${this._wallpaper.path}|${monitor.x},${monitor.y},${monitor.width}x${monitor.height}`;
        let entry = this._cache.get(monitor.index);
        if (entry?.key === key)
            return entry.surface;
        entry?.surface?.finish();
        const surface = new Cairo.ImageSurface(Cairo.Format.RGB24,
            Math.ceil(monitor.width / 2), Math.ceil(monitor.height / 2));
        const cr = new Cairo.Context(surface);
        cr.scale(0.5, 0.5);
        const painted = this._wallpaper.paint(cr, monitor, monitor.x, monitor.y);
        cr.setSourceRGBA(...MENU_VEIL);
        cr.paint();
        cr.$dispose();
        entry = {key, surface: painted ? surface : null};
        this._cache.set(monitor.index, entry);
        console.log(`XeeonOS Shell: menu glass made for monitor ${monitor.index}` +
            ` (${monitor.width}x${monitor.height}${painted ? '' : ', no wallpaper'})`);
        return entry.surface;
    }

    // The live blur of `menu`, inside the border area (above GNOME's and
    // our drawing on it, below the menu's content). The border area (an
    // St.DrawingArea) does not allocate children: `glass` is allocated
    // here, its own children by its fixed layout. `glass` (clipped to
    // the menu, GlassMask) holds `blur` (the menu and MENU_BLUR around it,
    // Shell.BlurEffect), which holds the copy of the windows' layer.
    _makeLive(menu, border) {
        const glass = new Clutter.Actor({
            name: 'xeeonosMenuGlass', reactive: false, clip_to_allocation: true,
        });
        const mask = new GlassMask();
        glass.add_effect(mask);
        const blur = new Clutter.Actor({reactive: false, clip_to_allocation: true});
        blur.add_effect(new Shell.BlurEffect({
            mode: Shell.BlurMode.ACTOR, radius: MENU_BLUR, brightness: 1,
        }));
        const copy = new Clutter.Clone({source: global.window_group});
        blur.add_child(copy);
        glass.add_child(blur);
        border.add_child(glass);
        glass.hide();
        menu._xeeonosLive = {glass, mask, blur, copy, place: new IdleOnce(() => this._placeLive(menu))};
        // Placed again whenever the menu's content gets a new place or size.
        menu.box.connectObject('notify::allocation', () => menu._xeeonosLive?.place.queue(), this);
    }

    // Where the menu is now (from the allocations, as the static glass):
    // run when idle, after the border area was drawn (moving actors while
    // drawing is not allowed; a later for the next frame would wait for a
    // frame that a still menu never asks for: the quick settings stayed
    // without glass in CI).
    _placeLive(menu) {
        const live = menu._xeeonosLive;
        const box = menu.box;
        const boxPointer = menu._boxPointer;
        if (!live || !boxPointer)
            return;
        // Its last allocation: between frames the quick settings' content
        // is often waiting for a new one (has_allocation() false), and the
        // glass never got placed.
        if (!box?.get_parent()) {
            this._notPlaced(menu, 'content not in the menu');
            return;
        }
        const [bx, by] = this._offset(box, boxPointer);
        const [ox, oy] = this._offset(boxPointer._border, boxPointer);
        const [sx, sy] = this._offset(box, global.stage);
        const [w, h] = box.get_allocation_box().get_size();
        if (w <= 0 || h <= 0) {
            this._notPlaced(menu, `content ${w}x${h}`);
            return;
        }
        const r = box.get_theme_node().get_border_radius(St.Corner.TOPLEFT);
        const x = bx - ox, y = by - oy;
        live.glass.set_position(x, y);
        live.glass.set_size(w, h);
        live.mask.shape(w, h, r);
        live.blur.set_position(-MENU_BLUR, -MENU_BLUR);
        live.blur.set_size(w + 2 * MENU_BLUR, h + 2 * MENU_BLUR);
        // global.window_group has no size of its own (its children paint
        // where they are): the copy is as big as the stage, at scale 1.
        live.copy.set_position(-(sx - MENU_BLUR), -(sy - MENU_BLUR));
        live.copy.set_size(global.stage.width, global.stage.height);
        live.glass.show();
        live.glass.allocate(Clutter.ActorBox.new(x, y, x + w, y + h));
        if (!menu._xeeonosLiveLogged) {
            menu._xeeonosLiveLogged = true;
            console.log(`XeeonOS Shell: menu live blur (${box.style_class})`);
        }
    }

    // Once per menu and reason, for the journal.
    _notPlaced(menu, reason) {
        if (menu._xeeonosNotPlaced === reason)
            return;
        menu._xeeonosNotPlaced = reason;
        console.log(`XeeonOS Shell: menu live blur not placed yet (${menu.box?.style_class}): ${reason}`);
    }

    _forget(menu) {
        menu.box?.disconnectObject(this);
        if (menu._xeeonosLive) {
            menu._xeeonosLive.place.cancel();
            menu._xeeonosLive.glass.destroy();
            delete menu._xeeonosLive;
        }
        menu._boxPointer?._border?.disconnectObject(this);
        menu.disconnectObject(this);
        menu.box?.remove_style_class_name('xeeonos-glass');
        delete menu._xeeonosSolid;
        this._menus.delete(menu);
    }

    // Position of `actor` inside `ancestor`, from the allocations only: the
    // menu's opening animation (translation, scale) does not move the glass.
    _offset(actor, ancestor) {
        let x = 0, y = 0;
        for (let a = actor; a && a !== ancestor; a = a.get_parent()) {
            const box = a.get_allocation_box();
            x += box.x1;
            y += box.y1;
        }
        return [x, y];
    }

    // True when nothing but the wallpaper is under the rectangle.
    _bare(x, y, w, h) {
        if (Main.overview.visible || Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return false;
        const workspace = global.workspace_manager.get_active_workspace();
        return !workspace.list_windows().some(win => {
            if (!win.showing_on_its_workspace() || win.minimized ||
                win.get_window_type() === Meta.WindowType.DESKTOP)
                return false;
            const r = win.get_frame_rect();
            return r.x < x + w && r.x + r.width > x && r.y < y + h && r.y + r.height > y;
        });
    }

    _paint(menu, border) {
        const cr = border.get_context();
        try {
            const box = menu.box;
            const W = border.width, H = border.height;
            const [width] = border.get_surface_size();
            if (W <= 0 || H <= 0 || !box.has_allocation())
                return;
            // GNOME's own drawing left its translation and its path (the
            // box outline, square in GNOME's theme): start over, or the
            // clip below would be their union and the glass square.
            cr.identityMatrix();
            cr.newPath();
            cr.scale(width / W, width / W);
            const boxPointer = menu._boxPointer;
            const [bx, by] = this._offset(box, boxPointer);
            const [ox, oy] = this._offset(border, boxPointer);
            const [sx, sy] = this._offset(box, global.stage);
            const x = bx - ox, y = by - oy, w = box.width, h = box.height;
            const r = box.get_theme_node().get_border_radius(St.Corner.TOPLEFT);
            const monitor = Main.layoutManager.monitors.find(m =>
                sx + w / 2 >= m.x && sx + w / 2 < m.x + m.width &&
                sy + h / 2 >= m.y && sy + h / 2 < m.y + m.height) ??
                Main.layoutManager.primaryMonitor;
            if (menu._xeeonosBare === null)
                menu._xeeonosBare = this._bare(sx, sy, w, h);
            const surface = menu._xeeonosBare && monitor ? this._glassFor(monitor) : null;
            cr.save();
            roundedPath(cr, x, y, w, h, r);
            cr.clip();
            const glass = Boolean(surface);
            if (glass) {
                // The border area's origin is at stage (sx - x, sy - y).
                cr.translate(monitor.x - (sx - x), monitor.y - (sy - y));
                cr.scale(2, 2);
                cr.setSourceSurface(surface, 0, 0);
                cr.getSource().setFilter(Cairo.Filter.BILINEAR);
                cr.paint();
            } else {
                const c = menu._xeeonosSolid;
                cr.setSourceRGBA(c.red / 255, c.green / 255, c.blue / 255, c.alpha / 255);
                cr.paint();
            }
            cr.restore();
            // The 1-pixel edge, ours too: St fills the corners of a
            // transparent box with its border colour (light squares in the
            // calendar's corners in CI), so the box's border is clear
            // (stylesheet.css). Over the glass a faint light edge like the
            // dock's, over GNOME's colour GNOME's own.
            const f = St.ThemeContext.get_for_stage(global.stage).scale_factor;
            const e = menu._xeeonosEdge;
            if (glass)
                cr.setSourceRGBA(1, 1, 1, 0.08);
            else
                cr.setSourceRGBA(e.red / 255, e.green / 255, e.blue / 255, e.alpha / 255);
            cr.setLineWidth(f);
            roundedPath(cr, x + f / 2, y + f / 2, w - f, h - f, r - f / 2);
            cr.stroke();
            const state = glass ? 'glass' : 'solid';
            if (menu._xeeonosState !== state) {
                menu._xeeonosState = state;
                console.log(`XeeonOS Shell: menu ${state} (${box.style_class})`);
            }
            menu._xeeonosLive?.place.queue();
        } finally {
            cr.$dispose();
        }
    }

    wallpaperChanged() {
        this._dropCache();
        for (const menu of this._menus)
            menu._boxPointer?._border?.queue_repaint();
    }

    _dropCache() {
        for (const entry of this._cache.values())
            entry.surface?.finish();
        this._cache.clear();
    }

    destroy() {
        this._dropCache();
        this._injections.clear();
        for (const menu of [...this._menus])
            this._forget(menu);
    }
}

// --- Overview and app grid: over the blurred, darkened wallpaper -----------

// GNOME paints the overview (window picker and app grid) on a flat dark
// grey (#overviewGroup). XeeonOS shows there the wallpaper blurred under a
// dark veil: on each monitor the 64-pixel copy of the wallpaper as an St
// background picture ("cover", like the wallpaper), which the GPU stretches
// (the same blur the bar and the dock draw), and over it the veil as a
// plain colour. Nothing is drawn by the CPU, and nothing again while the
// overview is in use. The overview covers the whole screen, so nothing
// else would show through it anyway, and it has no rounded corners (St
// draws a background picture as a rectangle).
const OVERVIEW_VEIL = 'rgba(0, 0, 0, 0.75)';

class OverviewGlass {
    constructor(wallpaper) {
        this._wallpaper = wallpaper;
        this._actor = new St.Widget({name: 'xeeonosOverviewGlass', reactive: false});
        const group = Main.layoutManager.overviewGroup;
        group.insert_child_at_index(this._actor, 0);
        group.add_style_class_name('xeeonos-glass');
        Main.layoutManager.connectObject('monitors-changed', () => this._build(), this);
        this._build();
    }

    _build() {
        this._actor.destroy_all_children();
        const path = this._wallpaper.path;
        const file = path ? Gio.File.new_for_path(path).get_uri() : null;
        for (const m of Main.layoutManager.monitors) {
            const monitor = new St.Widget({
                x: m.x, y: m.y, width: m.width, height: m.height,
                clip_to_allocation: true,
                // No wallpaper: GNOME's own colour.
                style: file
                    ? `background-image: url("${file}"); background-size: cover; background-position: center;`
                    : 'background-color: #222226;',
            });
            if (file) {
                monitor.add_child(new St.Widget({
                    width: m.width, height: m.height,
                    style: `background-color: ${OVERVIEW_VEIL};`,
                }));
            }
            this._actor.add_child(monitor);
        }
        console.log(`XeeonOS Shell: overview glass on ${Main.layoutManager.monitors.length} monitors` +
            `${file ? '' : ' (no wallpaper)'}`);
    }

    wallpaperChanged() {
        this._build();
    }

    destroy() {
        Main.layoutManager.disconnectObject(this);
        Main.layoutManager.overviewGroup.remove_style_class_name('xeeonos-glass');
        this._actor.destroy();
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
            this._bar?.update(true);
            this._glasses?.wallpaperChanged();
            this._menus?.wallpaperChanged();
            this._overview?.wallpaperChanged();
        });
        this._bar = new TopBar(this._wallpaper);
        this._glasses = new DockGlasses(this._wallpaper);
        this._menus = new MenuGlass(this._wallpaper);
        this._overview = new OverviewGlass(this._wallpaper);
        this._login = new LoginOverview();
        this._updates = new UpdateIndicator();
        Main.panel.statusArea.quickSettings.addExternalIndicator(this._updates);
    }

    disable() {
        this._updates?.destroy();
        this._login?.destroy();
        this._overview?.destroy();
        this._menus?.destroy();
        this._glasses?.destroy();
        this._bar?.destroy();
        this._wallpaper?.destroy();
        this._updates = this._login = this._overview = this._menus = this._glasses = this._bar =
            this._wallpaper = null;
    }
}
