/* Adw.DING
 *
 * Copyright (C) 2022 - 2026 Sundeep Mediratta (smedius@gmail.com)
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
import {Gio, Gdk, GdkWayland, GLib, Gtk4LayerShell} from '../dependencies/gi.js';

import {
    DBusUtils,
    GnomeMonitorManager,
    GtkWindowMonitorManager,
    GnomeDesktopHost,
    LayerShellWindowHost,
    TestWindowHost,
    ExplicitGridContent,
    AllocatedGridContent
} from '../dependencies/localFiles.js';

export {
    GnomeDesktopBackend,
    LayerShellDesktopBackend,
    StandaloneWindowBackend,
    getDesktopBackend
};

const extensionUuid = 'desktop-icons@xeeonos.github.io';

const GnomeDesktopBackend = {
    name: 'gnome-desktop',
    asDesktop: true,
    get component() {
        return {
            MonitorManager: GnomeMonitorManager,
            Host: GnomeDesktopHost,
            Content: ExplicitGridContent,
        };
    },
};

const StandaloneWindowBackend = {
    name: 'standalone-window',
    asDesktop: false,
    get component() {
        return {
            MonitorManager: GtkWindowMonitorManager,
            Host: TestWindowHost,
            Content: AllocatedGridContent,
        };
    },
};

const LayerShellDesktopBackend = {
    name: 'layer-shell-desktop',
    asDesktop: true,
    checkSupport() {
        try {
            if (!Gtk4LayerShell)
                throw new Error('GTK4 Layer Shell is required');

            const display = Gdk.Display.get_default();
            if (!(display instanceof GdkWayland.WaylandDisplay))
                throw new Error('A Wayland display is required');

            if (!Gtk4LayerShell.get_protocol_version())
                throw new Error('The compositor does not support layer shell');

            if (!Gtk4LayerShell.is_supported())
                throw new Error('Use app/adw-ding to preload GTK4 Layer Shell');

            console.log('GTK4 Layer Shell is available');
            return true;
        } catch (error) {
            console.error(
                `Layer shell desktop mode is not available: ${error.message}`
            );

            return false;
        }
    },

    get component() {
        return {
            MonitorManager: GtkWindowMonitorManager,
            Host: LayerShellWindowHost,
            Content: AllocatedGridContent,
        };
    },
};

function detectDesktopEnvironment() {
    const desktopNames = (GLib.getenv('XDG_CURRENT_DESKTOP') ||
        GLib.getenv('XDG_SESSION_DESKTOP') ||
        GLib.getenv('DESKTOP_SESSION') || '').toLowerCase().split(':');

    let desktop = ['cosmic', 'sway', 'hyprland', 'gnome']
        .find(name => desktopNames.includes(name)) || desktopNames[0];

    if (!desktop) {
        if (GLib.getenv('HYPRLAND_INSTANCE_SIGNATURE'))
            desktop = 'hyprland';
        else
            desktop = GLib.getenv('SWAYSOCK') ? 'sway' : 'unknown';
    }

    const isOmarchy = desktop === 'hyprland' && Boolean(GLib.getenv('OMARCHY_PATH'));

    let sessionType = GLib.getenv('XDG_SESSION_TYPE')?.toLowerCase();
    if (!sessionType) {
        if (GLib.getenv('WAYLAND_DISPLAY'))
            sessionType = 'wayland';
        else
            sessionType = GLib.getenv('DISPLAY') ? 'x11' : 'unknown';
    }

    return Object.freeze({desktop, sessionType, isOmarchy});
}

/**
 * Select the desktop backend from startup arguments.
 *
 * @param {Array<string>} [argv] Command-line arguments passed to the app.
 * @returns {object} The selected backend and environment.
 */
function detectDesktopBackend(argv = []) {
    const environment = detectDesktopEnvironment();
    let backend = StandaloneWindowBackend;

    const helpRequested = argv.includes('-h') || argv.includes('--help');

    if (helpRequested)
        return backend;

    const windowed = argv.includes('-W') || argv.includes('--windowed');

    // GTK opens the display during startup, when checkSupport() runs.
    if (!windowed) {
        backend = environment.desktop === 'gnome'
            ? GnomeDesktopBackend : LayerShellDesktopBackend;
    }

    const desktop = environment.isOmarchy
        ? 'omarchy-hyprland'
        : environment.desktop;

    console.log(
        `Detected the ${desktop} desktop in a ` +
        `${environment.sessionType} session. ` +
        `Selected the ${backend.name} backend.`
    );

    return {...backend, environment};
}

// A null backend means the extension owns startup and this process should exit.
async function getDesktopBackend(argv) {
    const backend = detectDesktopBackend(argv);

    switch (backend.name) {
    case 'gnome-desktop': {
        const startedByExtension = argv.some((arg, index) =>
            (arg === '-U' || arg === '--uuid') &&
                argv[index + 1] === extensionUuid
        );

        if (startedByExtension)
            return backend;

        console.log('*** DING was not started by the GNOME Shell extension ***');

        const extensions = new DBusUtils.GnomeShellExtensions();
        const info = await extensions.getExtensionInfo(extensionUuid);

        if (!info) {
            const extensionBundle = Gio.File.new_for_uri(import.meta.url)
                .get_parent().get_parent().get_child('extension.zip');

            console.log('GNOME Shell does not report the DING extension; desktop mode requires it');

            if (extensionBundle.query_exists(null)) {
                const extensionDir = GLib.build_filenamev([
                    GLib.get_user_data_dir(), 'gnome-shell', 'extensions', extensionUuid,
                ]);

                console.log('Install the included skeleton extension with:');

                console.log(`mkdir -p ${GLib.shell_quote(extensionDir)} && ` +
                    `unzip ${GLib.shell_quote(extensionBundle.get_path())} ` +
                    `-d ${GLib.shell_quote(extensionDir)}`);

                console.log('Then log out and back in, and enable DING in the Extensions app');
            } else {
                console.log('Install the DING GNOME Shell extension to use desktop mode');
            }

            console.log('Starting in windowed mode');
            return {...StandaloneWindowBackend, environment: backend.environment};
        }

        const shellSettings = new Gio.Settings({schema_id: 'org.gnome.shell'});
        if (shellSettings.get_boolean('disable-user-extensions')) {
            console.log('GNOME extensions are disabled; please enable extensions to start in desktop mode');
            console.log('Starting in windowed mode');
            return {...StandaloneWindowBackend, environment: backend.environment};
        }

        if (info.state === 1) { // GNOME Shell's enabled state
            console.log('On Gnome, in desktop mode, this app is lauched by the DING extension');
            console.log('Only one instance of this app should be running in desktop mode');
            console.log('DING extension is already enabled and should be running this app in desktop mode; exiting this app');
            return null;
        }

        console.log('Trying to enable the DING extension to launch this app in desktop mode...');

        if (!await extensions.enableExtension(extensionUuid))
            throw new Error('Could not enable the DING extension');

        console.log('DING extension enabled; exiting this app');

        return null;
    }
    default:
        return backend;
    }
}
