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
import {Gtk, Gtk4LayerShell} from '../dependencies/gi.js';
import {_} from '../dependencies/gettext.js';

export {WindowHost, TestWindowHost, LayerShellWindowHost};

// Ordinary GTK window lifecycle shared by production and test windows.
class WindowHost {
    constructor({
        application, title, width, height, onClose,
        monitorManager, monitorIndex,
    }) {
        this._destroying = false;
        this._title = title;
        this.monitor = monitorManager.getMonitor(monitorIndex);
        this.window = new Gtk.ApplicationWindow({application, title});
        if (width > 0 && height > 0)
            this.window.set_default_size(width, height);
        this.window.update_property(
            [Gtk.AccessibleProperty.LABEL],
            [_('Desktop Icons')]
        );
        this.window.set_css_classes(['background']);
        this.window.connect('notify::css_classes', () => {
            this.window.set_css_classes(['background']);
        });
        this.window.connect('close-request', () => {
            if (this._destroying)
                return false;
            onClose();
            return false;
        });
    }

    ensureMapped(hidden) {
        // Preserve the existing immediate return after presenting the window.
        this.window.set_visible(!hidden);
        this.window.present();
    }

    resize({width, height}) {
        // External requests suggest a size without imposing a minimum.
        this.window.set_default_size(width, height);
    }

    setErrorState() {
        this._nameBeforeError ??= this.window.get_name();
        this.window.set_name('errorstate');
    }

    unsetErrorState() {
        if (this._nameBeforeError != null) {
            this.window.set_name(this._nameBeforeError);
            this._nameBeforeError = null;
        }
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

// Test appearance only; lifecycle and geometry requests use WindowHost.
class TestWindowHost extends WindowHost {
    constructor(options) {
        super(options);
        this.window.set_name('testwindow');
    }
}

class LayerShellWindowHost extends WindowHost {
    constructor(options) {
        super(options);

        if (!this.monitor) {
            this.destroy();
            throw new Error(`No monitor at index ${options.monitorIndex}`);
        }

        const {Edge, KeyboardMode, Layer} = Gtk4LayerShell;
        this.window.set_name('desktopwindow');
        Gtk4LayerShell.init_for_window(this.window);
        Gtk4LayerShell.set_monitor(this.window, this.monitor);

        switch (options.application.environment?.desktop) {
        case 'cosmic':
        case 'sway':
            Gtk4LayerShell.set_layer(this.window, Layer.BOTTOM);
            break;
        case 'hyprland':
            if (options.application.environment.isOmarchy) {
                Gtk4LayerShell.set_layer(this.window, Layer.BOTTOM);
                break;
            }
            // Fall through
        default:
            Gtk4LayerShell.set_layer(this.window, Layer.BACKGROUND);
        }

        Gtk4LayerShell.set_keyboard_mode(this.window, KeyboardMode.ON_DEMAND);

        for (const edge of [Edge.TOP, Edge.BOTTOM, Edge.LEFT, Edge.RIGHT])
            Gtk4LayerShell.set_anchor(this.window, edge, true);
    }
}
