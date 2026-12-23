/* DING: Desktop Icons New Generation for GNOME Shell
 *
 * Copyright (C) 2022 - 2026 Sundeep Mediratta (smedius@gmail.com)
 * Copyright (C) 2019 Sergio Costas (rastersoft@gmail.com)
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
import {Gtk} from '../dependencies/gi.js';
import {_} from '../dependencies/gettext.js';

export {GnomeDesktopHost};

// Owns the extension-managed GTK window. Grid geometry and content remain
// with DesktopGrid; this host only applies the requested window geometry.
class GnomeDesktopHost {
    constructor({application, x, y, width, height}) {
        this._destroying = false;
        this.window = new Gtk.ApplicationWindow({
            application,
            title: this._windowTitle(x, y),
        });
        this.window.update_property(
            [Gtk.AccessibleProperty.LABEL],
            [_('Desktop Icons')]
        );
        this.window.set_decorated(false);
        this.window.set_deletable(false);
        this.window.set_resizable(false);
        this.window.set_name('desktopwindow');
        this.window.set_default_size(width, height);
        this.window.set_size_request(width, height);

        this._mappedPromise =
            new Promise(resolve => (this._resolveMapped = resolve));

        // Preserve the initial maximize/unmaximize workaround for Wayland
        // compositors on high-resolution displays.
        this.window.maximize();
        this.window.connect('map', () => {
            if (!this._resolveMapped)
                return;
            this._resolveMapped(true);
            this._resolveMapped = null;
            this.window.unmaximize();
        });

        this.window.set_css_classes(['background']);
        this.window.connect('notify::css_classes', () => {
            this.window.set_css_classes(['background']);
        });
        this.window.connect('close-request', () => !this._destroying);
    }

    ensureMapped(hidden) {
        // Present only after DesktopGrid has finished attaching its content.
        this.window.set_visible(!hidden);
        this.window.present();
        return this._mappedPromise;
    }

    _windowTitle(x, y) {
        // The extension reads placement and window flags from this title.
        return `@!${x},${y};BDHF`;
    }

    resize({x, y, width, height}) {
        this.window.set_title(this._windowTitle(x, y));
        this.window.set_default_size(width, height);
        this.window.set_size_request(width, height);
    }

    setErrorState() {
        this.window.set_name('errorstate');
    }

    unsetErrorState() {
        this.window.set_name('desktopwindow');
    }

    hide() {
        this.window.hide();
    }

    show() {
        this.window.present();
    }

    destroy() {
        this._destroying = true;
        this.window.destroy();
    }
}
