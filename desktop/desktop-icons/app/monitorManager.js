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
import {Gdk, Gio, GLib} from '../dependencies/gi.js';

export {MonitorManager, GnomeMonitorManager, GtkWindowMonitorManager};

// Supplies initial descriptions and external updates. WindowManager owns
// windows, allocation reports, and the shared geometry-update queue.
class MonitorManager {
    constructor({application, desktopList, onGeometryChanged}) {
        this.mainApp = application;
        this.desktopList = desktopList;
        this._onGeometryChanged = onGeometryChanged;
    }

    start() {
        const updateGridWindows = new Gio.SimpleAction({
            name: 'updateGridWindows',
            parameter_type: new GLib.VariantType('av'),
        });

        updateGridWindows.connect('activate', (action, parameter) => {
            this._onGeometryChanged(parameter).catch(e => logError(e));
        });

        this.mainApp.add_action(updateGridWindows);
    }

    stop() {
        this.mainApp.remove_action('updateGridWindows');
    }

    static prepareDesktopList(desktopList) {
        return desktopList;
    }

    requestRefresh() {
        // Sources without an external geometry provider need no refresh.
    }
}

class GnomeMonitorManager extends MonitorManager {
    start() {
        super.start();
        const busObjectPath = this.mainApp.get_dbus_object_path();
        const busName = this.mainApp.get_application_id();
        const connection = Gio.DBus.session;
        const signalName = 'updategeometry';

        const signalXml = `
                <node>
                  <interface name="${busName}">
                    <signal name="${signalName}">
                      <arg name="type" type="s"/>
                      <arg name="value" type="b"/>
                    </signal>
                  </interface>
                </node>`;

        this._dbusGeometryIface =
                Gio.DBusExportedObject.wrapJSObject(signalXml, this);

        this._dbusGeometryIface.export(
            connection,
            busObjectPath
        );
    }

    stop() {
        this._dbusGeometryIface?.unexport();
        this._dbusGeometryIface = null;
        super.stop();
    }

    requestRefresh() {
        const variant = new GLib.Variant('(sb)', ['updategeometry', true]);
        const busObjectPath = this.mainApp.get_dbus_object_path();
        const busName = this.mainApp.get_application_id();
        const connection = Gio.DBus.session;
        const signalName = 'updategeometry';

        connection.emit_signal(
            null,
            busObjectPath,
            busName,
            signalName,
            variant
        );
    }
}

class GtkWindowMonitorManager extends MonitorManager {
    constructor(options) {
        super(options);
        this._monitors = [];
        this._geometrySignals = new Map();
    }

    start() {
        const display = Gdk.Display.get_default();

        if (!display || display.is_closed()) {
            throw new Error(
                'GtkWindowMonitorManager requires an open GDK display'
            );
        }

        super.start();
        // An empty model emits items-changed when a monitor is plugged in.
        this._monitorModelGList = display.get_monitors();
        this._readMonitors();

        this._monitorSignal = this._monitorModelGList.connect(
            'items-changed', () => {
                const previous = this._monitors;
                this._readMonitors();

                if (previous.length !== this._monitors.length ||
                    previous.some((monitor, index) =>
                        monitor !== this._monitors[index]))
                    this._publishMonitors().catch(error => logError(error));
            }
        );
    }

    stop() {
        if (this._monitorSignal)
            this._monitorModelGList.disconnect(this._monitorSignal);
        this._monitorSignal = 0;
        this._monitorModelGList = null;
        this._disconnectGeometrySignals();
        this._monitors = [];
        super.stop();
    }

    static prepareDesktopList(desktopList) {
        const descriptions = desktopList.length ? desktopList : [{
            x: 0, y: 0, width: 1280, height: 720, zoom: 1,
            marginTop: 0, marginBottom: 0, marginLeft: 0, marginRight: 0,
            monitorIndex: 0,
        }];

        return descriptions.map(description => ({
            ...description,
            mutterLayoutMode: description.mutterLayoutMode ?? 1,
        }));
    }

    requestRefresh() {
        return this._publishMonitors();
    }

    _disconnectGeometrySignals() {
        for (const [monitor, id] of this._geometrySignals)
            monitor.disconnect(id);
        this._geometrySignals.clear();
    }

    _readMonitors() {
        this._disconnectGeometrySignals();
        this._monitors = Array.from(
            {length: this._monitorModelGList.get_n_items()},
            (_unused, index) => this._monitorModelGList.get_item(index)
        );

        // Moving an output can change its origin without changing the
        // monitor list or the allocation of its layer-shell window.
        if (this.mainApp.asDesktop) {
            for (const monitor of this._monitors) {
                const id = monitor.connect('notify::geometry', () => {
                    this._publishMonitors().catch(error => logError(error));
                });
                this._geometrySignals.set(monitor, id);
            }
        }
    }

    _publishMonitors() {
        const entries = this._monitors.map((monitor, index) => [index, [{
            connector: new GLib.Variant('s', monitor.get_connector() ?? ''),
            vendor: new GLib.Variant('s', monitor.get_manufacturer() ?? ''),
            product: new GLib.Variant('s', monitor.get_model() ?? ''),
        }]]);

        const payload = new GLib.Variant('av', [
            new GLib.Variant('av', []),
            new GLib.Variant('a{iaa{sv}}', Object.fromEntries(entries)),
        ]);

        return this._onGeometryChanged(payload, {
            requestWindowResize: false,
        });
    }

    getMonitor(index) {
        return this._monitors[index] ?? null;
    }
}
