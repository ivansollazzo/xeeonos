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
import {GLib} from '../dependencies/gi.js';
import {GridContent, AllocatedActorLayer} from '../dependencies/localFiles.js';

export {ExplicitGridContent, AllocatedGridContent};

// External geometry remains authoritative for the existing desktop modes.
// Keep their minimum-size requests out of the shared content implementation.
class ExplicitGridContent extends GridContent {
    constructor({width, height}) {
        super();
        this.actorLayer.set_size_request(width, height);
        this.iconContainer.set_size_request(width, height);
        this.overlay.set_size_request(width, height);
    }

    applyGeometry(geometry) {
        const {windowWidth, windowHeight, gridWidth, gridHeight} = geometry;
        // The overlay retains its initial request, matching existing behavior.
        this.iconContainer.set_size_request(windowWidth, windowHeight);
        this.actorLayer.set_size_request(windowWidth, windowHeight);

        if (this._drawingLayer)
            this._drawingLayer.set_size_request(windowWidth, windowHeight);

        if (this.widgetContainer)
            this.widgetContainer.set_size_request(gridWidth, gridHeight);

        if (this.topWidgetContainer)
            this.topWidgetContainer.set_size_request(gridWidth, gridHeight);

        super.applyGeometry(geometry);
    }

    addDrawingLayer(layer, geometry) {
        layer.set_size_request(geometry.windowWidth, geometry.windowHeight);
        super.addDrawingLayer(layer, geometry);
    }
}

// Observes the actual allocation of its custom actor root. Explicit content
// retains the existing Gtk.Fixed root and has no allocation subscription.
class AllocatedGridContent extends GridContent {
    constructor({onGeometryChanged} = {}) {
        super(new AllocatedActorLayer());
        this._onGeometryChanged = onGeometryChanged;
        this._geometryIdle = 0;
        this._destroyed = false;
        this._allocation = null;
        this._reportedAllocation = null;

        this._allocationSignal = this.actorLayer.connect(
            'allocation-changed',
            (_layer, width, height) => this._recordAllocation(width, height)
        );
    }

    get allocation() {
        return this._allocation;
    }

    _recordAllocation(width, height) {
        if (this._destroyed || width <= 0 || height <= 0)
            return;
        if (this._allocation?.width === width &&
            this._allocation?.height === height)
            return;

        this._allocation = Object.freeze({width, height});
        if (this._geometryIdle)
            return;

        // Icon placement must not run inside GTK's allocation callback.
        this._geometryIdle = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._geometryIdle = 0;
            const allocation = this._allocation;
            if (this._reportedAllocation?.width !== allocation.width ||
                this._reportedAllocation?.height !== allocation.height) {
                this._reportedAllocation = allocation;
                this._onGeometryChanged?.(allocation);
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    destroy() {
        this._destroyed = true;
        if (this._geometryIdle) {
            GLib.source_remove(this._geometryIdle);
            this._geometryIdle = 0;
        }
        if (this._allocationSignal) {
            this.actorLayer.disconnect(this._allocationSignal);
            this._allocationSignal = 0;
        }
        this._onGeometryChanged = null;
        this.actorLayer.releaseLayers();
    }
}
