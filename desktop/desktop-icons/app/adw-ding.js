#!/usr/bin/env -S gjs -m

/* ADW-DING: Desktop Icons New Generation for GNOME Shell
 *
 * Copyright (C) 2025, 2026 Sundeep Mediratta
 * Based on code original (C) Carlos Soriano (C) Sergio Costas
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

import {Gio, GLib, Adw, GObject, Gdk} from '../dependencies/gi.js';
import * as Gettext from 'gettext';
import {
    Preferences,
    Enums,
    DBusUtils,
    DesktopIconsUtil,
    DesktopManager,
    getDesktopBackend,
    Thumbnails
} from '../dependencies/localFiles.js';

import * as FileUtils from '../utils/fileUtils.js';
import * as System from 'system';

function restorePreloadEnvironment() {
    const layerShellPreload = GLib.getenv('DING_LAYER_SHELL_PRELOAD');
    if (!layerShellPreload)
        return;

    GLib.unsetenv('DING_LAYER_SHELL_PRELOAD');
    const preload = GLib.getenv('LD_PRELOAD');
    if (preload === layerShellPreload)
        GLib.unsetenv('LD_PRELOAD');
    else if (preload?.startsWith(`${layerShellPreload}:`))
        GLib.setenv('LD_PRELOAD', preload.slice(layerShellPreload.length + 1), true);
}

// The linker has already loaded GTK4 Layer Shell into DING. Restore the
// caller's preloads before startup can launch any GTK3 apps, which can
// crash if they inherit the launcher's GTK4 preload.
restorePreloadEnvironment();

Gio._promisify(Gio.AppInfo, 'launch_default_for_uri_async');
Gio._promisify(Gio.DBusConnection.prototype, 'call', 'call_finish');
Gio._promisify(Gio.FileEnumerator.prototype, 'close_async');
Gio._promisify(Gio.FileEnumerator.prototype, 'next_files_async');
Gio._promisify(Gio.Subprocess.prototype, 'wait_check_async');
Gio._promisify(Gio.DataInputStream.prototype, 'read_line_async', 'read_line_finish');
Gio._promisify(Gio.BufferedInputStream.prototype, 'fill_async');
Gio._promisify(Gio.InputStream.prototype, 'read_bytes_async');
Gio._promisify(Gio.InputStream.prototype, 'close_async');
Gio._promisify(Gio.OutputStream.prototype, 'write_bytes_async');
Gio._promisify(Gio.OutputStream.prototype, 'close_async');
Gio._promisify(Gdk.Drop.prototype, 'read_async');
Gio._promisify(Gdk.Drop.prototype, 'read_value_async');
Gio._promisify(Gdk.Clipboard.prototype, 'read_async');
Gio._promisify(Gdk.Clipboard.prototype, 'read_value_async');

const fileProto = imports.system.version >= 17200
    ? Gio.File.prototype : Gio._LocalFilePrototype;

Gio._promisify(fileProto, 'delete_async');
Gio._promisify(fileProto, 'enumerate_children_async');
Gio._promisify(fileProto, 'load_bytes_async');
Gio._promisify(fileProto, 'make_directory_async');
Gio._promisify(fileProto, 'query_info_async');
Gio._promisify(fileProto, 'set_attributes_async');
Gio._promisify(fileProto, 'replace_contents_async');
Gio._promisify(fileProto, 'load_contents_async');
Gio._promisify(fileProto, 'create_async');
Gio._promisify(fileProto, 'replace_contents_bytes_async', 'replace_contents_finish');

const getTextDomain = 'xeeonos-desktop-icons';
const appID = 'io.github.xeeonos.DesktopIcons';
const testAppID = `${appID}test`;

const adWDingApp = GObject.registerClass(
    class adwDingApp extends Adw.Application {
        constructor(backend) {
            super({
                application_id: backend.asDesktop ? appID : testAppID,
                resource_base_path: `/${appID.split('.').join('/')}`,
                flags: Gio.ApplicationFlags.HANDLES_COMMAND_LINE,
            });
            this.backend = backend;
            this.environment = backend.environment;

            // Connect application signals
            this.connect('startup', this._onStartup.bind(this));
            this.connect('command-line', this._onCommandLine.bind(this));
            this.connect('activate', this._onActivate.bind(this));
            this.connect('shutdown', this._onShutdown.bind(this));
        }

        _onStartup() {
            if (this.backend.checkSupport?.() === false) {
                this._startupFailed = true;
                this.quit();
                return;
            }

            this.codePath =
                GLib.path_get_dirname(System.programPath);

            this.systemInstall = this.codePath.startsWith('/usr');

            this.extensionDir = GLib.path_get_dirname(this.codePath);

            const localePath = GLib.build_filenamev(
                [this.extensionDir, 'locale']
            );

            if (Gio.File.new_for_path(localePath).query_exists(null))
                Gettext.bindtextdomain(getTextDomain, localePath);

            const resourcePath = GLib.build_filenamev(
                [this.codePath, `${appID}.data.gresource`]);

            const resource = Gio.Resource.load(resourcePath);
            resource._register();

            this._initializeOptions();

            if (!this.systemInstall) {
                console.log('Local install detected, updating icon cache...');
                this._updateIconCache().catch(e => logError(e));
                this._updateAppInfoCache().catch(e => logError(e));
            }
        }

        _onShutdown() {
            if (this.systemInstall)
                return;

            if (this.appIcon) {
                this._removeFile(this.appIcon);
                this._refreshIconCache(false).catch(e => logError(e));
            }
            if (this.appDesktopFile) {
                this._removeFile(this.appDesktopFile);
                this._refreshDesktopDatabase(false).catch(e => logError(e));
            }
        }

        _onCommandLine(app, commandLine) {
            const remote = commandLine.get_is_remote();
            let status = 1;
            try {
                status = this._handleLaunch(app, commandLine.get_arguments(), remote);
                return status;
            } finally {
                // Release the forwarding process without waiting for GJS GC.
                if (remote) {
                    commandLine.set_exit_status(status);
                    commandLine.done();
                }
            }
        }

        _handleLaunch(app, argv, remote) {
            if (this._startupFailed)
                return 0;

            this.showHelp = false;
            try {
                this._parseOptions(argv);
                // Startup defaults must never replace the live monitor layout.
                if (remote && !this.showHelp && !this.newdesktops.length)
                    return 0;

                this._initializeDesktopOptions();
            } catch (e) {
                console.log(`Error parsing options: ${e.message}`);
                this._printUsage();
                return 1;
            }

            if (this.showHelp) {
                this._printUsage();
                return 0;
            }

            if (remote) {
                this.desktops = this.newdesktops;
                const windowManager = this.desktopManager.windowManager;
                windowManager.updateGridWindows(
                    new GLib.Variant('av', [
                        new GLib.Variant('av', this.newDesktopsVariants),
                    ])
                ).catch(e => logError(e));
            } else {
                this._finishStartUp(app);
                app.activate();
            }
            return 0;
        }

        _getProgramVersion() {
            try {
                const path = GLib.build_filenamev([this.extensionDir, 'metadata.json']);
                const [, contents] = GLib.file_get_contents(path);
                const version = JSON.parse(new TextDecoder().decode(contents))['version-name'];
                if (typeof version === 'string' && version.trim())
                    return version;
            } catch (e) {
                logError(e);
            }
            return 'Testing';
        }

        _finishStartUp(app) {
            this.Data = {
                'codePath': this.codePath,
                'extensionPath': this.extensionDir,
                Enums,
                'gnomeversion': this.gnomeversion,
                'programversion': this._getProgramVersion(),
                'uuid': this.uuid,
                'mainApp': app,
            };
            app.getDialogParentWindow = () => app.get_active_window();
            this.Utils = {FileUtils};

            this.Utils.DBusUtils =
                new DBusUtils.DBusUtils(app);

            if (this.asDesktop)
                this.dingScopePromise = this.Utils.DBusUtils.moveDingToSlice();
            else
                this.dingScopePromise = Promise.resolve();

            this.Utils.ThumbnailLoader =
                new Thumbnails.ThumbnailLoader(this.Utils.FileUtils);

            this.Utils.Preferences =
                new Preferences.Preferences(this.Data);

            this.Utils.DesktopIconsUtil =
                new DesktopIconsUtil.DesktopIconsUtil(this.Data, this.Utils);
        }

        get asDesktop() {
            return this.backend.asDesktop;
        }

        _onActivate() {
            if (!this.desktopManager) {
                this.desktops = this.newdesktops;
                const component = this.backend.component;

                this.desktopManager = new DesktopManager.DesktopManager(
                    this.Data,
                    this.Utils,
                    this.desktops,
                    this.codePath,
                    this.asDesktop,
                    this.primaryIndex,
                    component
                );
            }
        }

        _parseOptions(args) {
            this.newdesktops = [];
            this.newDesktopsVariants = [];

            // modified for GJS to work like passing optioncontext
            args.forEach((arg, index, array) => {
                this.options.some(entry => {
                    const longname = arg === `--${entry.long_name}`;
                    const shortname = arg === `-${entry.short_name}`;

                    if (longname || shortname) {
                        const assignFunction = entry.arg_data;

                        if (entry.arg === GLib.OptionArg.NONE) {
                            assignFunction();
                            return true;
                        }

                        let value;

                        if (longname && entry.long_name.includes('='))
                            value = entry.split('=')[1];
                        else
                            value = array[index += 1] ?? null;

                        assignFunction(value);

                        return true;
                    }
                    return false;
                });
            });
        }

        _printUsage() {
            // OptionContext does not work in GJS, modifed version
            // const helptext = this.optionsContext.get_help(false, null);
            let helpMessage = 'Usage: adw-ding [OPTIONS]\n\n' +
                'DING starts in desktop mode on GNOME and Wayland ' +
                'compositors with layer shell.\n' +
                'Use --windowed to open a resizable test window.\n' +
                '\nOptions:\n';

            this.options.forEach(entry => {
                const shortOption = entry.short_name
                    ? `-${entry.short_name}, ` : '';

                const argDescription = entry.arg_description
                    ? ` ${entry.arg_description}` : '';

                helpMessage += `  ${shortOption}--${entry.long_name}` +
                    `${argDescription}\n`;

                if (this.showHelp)
                    helpMessage += `    ${entry.description}\n\n`;
            });
            print(helpMessage);
        }

        _initializeObjects() {
            this.showHelp = false;
            this.gnomeversion = 40;
            this.primaryIndex = 0;
            this.uuid = 'testing@xeeonos-desktop-icons';
            this.desktops = [];
            this.desktopVariants = [];
            this.Data = {};

            // Code for checking Dbus actions and remote controlling the app
            // via DBus - see commented code in commanline invocation.
            //
            // const dbusID = this.asDesktop ? appID : testAppID;
            // const dbusPath = `${dbusID}.actions`.split('.').join('/');
            // this.remoteDingActions = Gio.DBusActionGroup.get(
            //     Gio.DBus.session,
            //     dbusID,
            //     dbusPath
            // );
        }

        _initializeOptions() {
            this._initializeObjects();
            // Define options, similar to GLib.optionEntry for GJS
            this.options = [
                {
                    long_name: 'asdesktop',
                    short_name: 'E',
                    flags: 0,
                    arg: GLib.OptionArg.NONE,
                    // Backend selection happens before application creation.
                    arg_data: () => {},
                    description: 'Run in desktop mode (default).',
                },
                {
                    long_name: 'windowed',
                    short_name: 'W',
                    flags: 0,
                    arg: GLib.OptionArg.NONE,
                    arg_data: () => {},
                    description: 'Open a resizable test window.',
                },
                {
                    long_name: 'help',
                    short_name: 'h',
                    flags: 0,
                    arg: GLib.OptionArg.NONE,
                    arg_data: () => (this.showHelp = true),
                    description: 'Show this help.',
                },
                {
                    long_name: 'shellversion',
                    short_name: 'V',
                    flags: 0,
                    arg: GLib.OptionArg.STRING,
                    arg_data: value => (this.gnomeversion = value),
                    description:
                        'GNOME only. Set the GNOME Shell version.',
                    arg_description: 'VERSION',
                },
                {
                    long_name: 'extensionversion',
                    short_name: 'v',
                    flags: 0,
                    arg: GLib.OptionArg.STRING,
                    arg_data: () => {},
                    description: 'Ignored. Accepted for compatibility with the GNOME extension.',
                    arg_description: 'VERSION',
                },
                {
                    long_name: 'monitor',
                    short_name: 'M',
                    flags: 0,
                    arg: GLib.OptionArg.CALLBACK,
                    arg_data: value => (this.primaryIndex = parseInt(value)),
                    description: 'GNOME and test windows only. Select the ' +
                        'primary monitor by geometry list index.',
                    arg_description: 'INDEX',
                },
                {
                    long_name: 'uuid',
                    short_name: 'U',
                    flags: 0,
                    arg: GLib.OptionArg.STRING,
                    arg_data: value => (this.uuid = value),
                    description: 'GNOME only. Set the Shell extension UUID.',
                    arg_description: 'UUID',
                },
                {
                    long_name: 'desktop',
                    short_name: 'D',
                    flags: 0,
                    arg: GLib.OptionArg.CALLBACK,
                    arg_data: data => this._parseDesktopData(data),
                    description:
`Set the initial desktop geometry. Repeat for multiple windows.

        x: X coordinate
        y: Y coordinate
        w: width in pixels
        h: height in pixels
        z: zoom factor (at least 1)
        t: top margin in pixels
        b: bottom margin in pixels
        l: left margin in pixels
        r: right margin in pixels
        i: monitor index (starting at 0)

    With layer shell, i selects the output and the compositor sets the window size overriding the given size settings.`,
                    arg_description: 'x:y:w:h:z:t:b:l:r:i',
                },
            ];

            // This does not work in GJS - constructor cannot be called -
            // therefore alternative implementation for the following
            //
            // this.optionsContext =
            //      new GLib.OptionContext('Adw Desktop Icons Application');
            //
            // this.optionsContext.add_main_entries(options, getTextDomain);
        }

        _parseDesktopData(data) {
            data = data.split(':');

            if (data.length !== 10)
                throw new Error('Incorrect number of parameters for -D\n');

            if (parseFloat(data[4]) < 1.0)
                throw new Error('Error: ZOOM value can not be less than one\n');

            const dataObject = {
                x: parseInt(data[0]),
                y: parseInt(data[1]),
                width: parseInt(data[2]),
                height: parseInt(data[3]),
                zoom: parseFloat(data[4]),
                marginTop: parseInt(data[5]),
                marginBottom: parseInt(data[6]),
                marginLeft: parseInt(data[7]),
                marginRight: parseInt(data[8]),
                monitorIndex: parseInt(data[9]),
            };

            if (Object.values(dataObject).some(x => isNaN(x)))
                throw new Error('Incorrect non numeric value in -D data \n');

            this.newdesktops.push(dataObject);
        }

        _initializeDesktopOptions() {
            const {MonitorManager} = this.backend.component;
            this.newdesktops = MonitorManager.prepareDesktopList(
                this.newdesktops
            );
            this.newdesktops.forEach(d => {
                d.primaryMonitor = this.primaryIndex;
            });

            this.newDesktopsVariants = this.newdesktops.map(d => {
                return new GLib.Variant('a{sd}', {
                    x: d.x,
                    y: d.y,
                    width: d.width,
                    height: d.height,
                    zoom: d.zoom,
                    marginTop: d.marginTop,
                    marginBottom: d.marginBottom,
                    marginLeft: d.marginLeft,
                    marginRight: d.marginRight,
                    monitorIndex: d.monitorIndex,
                    primaryMonitor: d.primaryMonitor,
                });
            });
        }

        async _installFile(resourcePath, destinationPath) {
            const resourceFile = Gio.File.new_for_uri(resourcePath);
            const destinationFile = Gio.File.new_for_path(destinationPath);

            const [contents] =
                await resourceFile.load_contents_async(null);

            if (!contents)
                return false;

            if (destinationFile.query_exists(null)) {
                const [existingContents] =
                    await destinationFile.load_contents_async(null);

                const fileName = GLib.path_get_basename(destinationPath);

                if (this._memcmp(contents, existingContents))
                    console.log(`Already up-to-date: ${fileName}`);
                else
                    console.log(`User installed file ${fileName} exists`);

                return false;
            }

            try {
                await destinationFile.replace_contents_async(
                    contents,
                    null,
                    false,
                    Gio.FileCreateFlags.REPLACE_DESTINATION,
                    null
                );

                console.log(
                    `Updated: ${GLib.path_get_basename(destinationPath)}`
                );
            } catch (e) {
                if (e.matches(
                    Gio.IOErrorEnum,
                    Gio.IOErrorEnum.NOT_FOUND
                )) {
                    GLib.mkdir_with_parents(
                        GLib.path_get_dirname(destinationPath),
                        0o700
                    );
                    console.log(
                        'Created missing parent directories: ' +
                        `${GLib.path_get_dirname(destinationPath)}`
                    );

                    const retval = await this._installFile(
                        resourcePath,
                        destinationPath
                    );

                    return retval;
                }

                return false;
            }

            return true;
        }

        _removeFile(destinationPath) {
            const destinationFile = Gio.File.new_for_path(destinationPath);

            try {
                if (destinationFile.query_exists(null))
                    destinationFile.delete(null);

                console.log(
                    'Cleaning up, removed: ' +
                    `${GLib.path_get_basename(destinationPath)}`
                );
            } catch (e) {
                logError(e);
            }
        }

        async _updateIconCache() {
            const appPath = `/${appID.split('.').join('/')}`;
            const iconResourcePath = '/icons/scalable/apps';
            const iconPath = '/icons/hicolor/scalable/apps';
            const iconResrc =
                `resource://${appPath}${iconResourcePath}/${appID}.svg`;

            const appIcon = GLib.build_filenamev([
                GLib.get_user_data_dir(),
                `${iconPath}`,
                `${appID}.svg`,
            ]);

            const written = await this._installFile(iconResrc, appIcon);

            if (written) {
                this.appIcon = appIcon;
                await this._refreshIconCache();
            }
        }

        async _refreshIconCache(logUpdate = true) {
            const iconCachePath = GLib.build_filenamev([
                GLib.get_user_data_dir(),
                'icons',
                'hicolor',
            ]);

            const updated = await GLib.spawn_command_line_async(
                'gtk-update-icon-cache ' +
                '-q -t -f ' +
                `${iconCachePath}`
            );

            if (updated && logUpdate)
                console.log('Updated icon cache');
        }

        async _updateAppInfoCache() {
            const appPath = `/${appID.split('.').join('/')}`;
            const appResource = `resource://${appPath}/${appID}.desktop`;

            const appDesktopFile = GLib.build_filenamev([
                GLib.get_user_data_dir(),
                'applications',
                `${appID}.desktop`,
            ]);

            const written =
                await this._installFile(appResource, appDesktopFile);

            if (written) {
                this.appDesktopFile = appDesktopFile;

                // Gnome will update the app info cache automatically
                // However it takes a long time to update the cache
                // and we need to do it manually for the app to be
                // available sooner
                await this._refreshDesktopDatabase();
            }
        }

        async _refreshDesktopDatabase(logUpdate = true) {
            const applicationsPath = GLib.build_filenamev([
                GLib.get_user_data_dir(),
                'applications',
            ]);

            const updated = await GLib.spawn_command_line_async(
                'update-desktop-database -q ' +
                `${applicationsPath}`
            );

            if (updated && logUpdate)
                console.log('Updated desktop database');
        }

        _memcmp(a, b) {
            if (a.length !== b.length)
                return false;

            if (a.some((x, i) => x !== b[i]))
                return false;

            return true;
        }
    }
);

let backend;
try {
    backend = await getDesktopBackend(ARGV);
} catch (error) {
    console.error(error);
    System.exit(1);
}

// Leave the application ID free for the process launched by the extension.
if (!backend)
    System.exit(0);

const app = new adWDingApp(backend);
System.exit(await app.runAsync(ARGV));
