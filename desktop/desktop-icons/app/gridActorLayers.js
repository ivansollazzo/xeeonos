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
import {GObject, Gtk, Gdk, GLib, Graphene} from '../dependencies/gi.js';

export {DesktopActorLayer, AllocatedActorLayer, GridOverlay, SnapshotBox};

const DesktopActorLayer = GObject.registerClass(
class DesktopActorLayer extends Gtk.Fixed {
    addLayer(layer) {
        this.put(layer, 0, 0);
    }

    setDrawingSuppressed(suppressed) {
        this._drawingSuppressed = suppressed;
        this.queue_draw();
    }

    vfunc_snapshot(snapshot) {
        // Let GTK snapshot the live children without drawing them on screen.
        const target = this._drawingSuppressed ? new Gtk.Snapshot() : snapshot;

        super.vfunc_snapshot(target);
    }
});

// A viewport for positioned layers. Child extents never become its minimum
// size; GTK's allocation is the authoritative available content rectangle.
const AllocatedActorLayer = GObject.registerClass({
    Signals: {
        'allocation-changed': {
            param_types: [GObject.TYPE_INT, GObject.TYPE_INT],
        },
    },
}, class AllocatedActorLayer extends Gtk.Widget {
    constructor() {
        super();
        this.set_overflow(Gtk.Overflow.HIDDEN);
    }

    addLayer(layer) {
        layer.set_parent(this);
    }

    setDrawingSuppressed(suppressed) {
        this._drawingSuppressed = suppressed;
        this.queue_draw();
    }

    vfunc_measure() {
        const minimumSize = 0;
        const naturalSize = 0;
        const minimumBaseline = -1;
        const naturalBaseline = -1;
        return [minimumSize, naturalSize, minimumBaseline, naturalBaseline];
    }

    vfunc_size_allocate(width, height, baseline) {
        const unconstrainedSize = -1;
        for (let child = this.get_first_child(); child;
            child = child.get_next_sibling()) {
            if (!child.should_layout())
                continue;

            // Respect each child's minimum allocation. Large positioned
            // extents may overflow until relayout; this root clips them.

            const [minimumWidth] = child.measure(
                Gtk.Orientation.HORIZONTAL, unconstrainedSize
            );

            const childWidth = Math.max(width, minimumWidth);

            const [minimumHeight] = child.measure(
                Gtk.Orientation.VERTICAL, childWidth
            );

            const childHeight = Math.max(height, minimumHeight);
            child.allocate(childWidth, childHeight, baseline, null);
        }

        if (width !== this._allocatedWidth ||
            height !== this._allocatedHeight) {
            this._allocatedWidth = width;
            this._allocatedHeight = height;
            this.emit('allocation-changed', width, height);
        }
    }

    vfunc_snapshot(snapshot) {
        const target = this._drawingSuppressed ? new Gtk.Snapshot() : snapshot;
        for (let child = this.get_first_child(); child;
            child = child.get_next_sibling()) {
            if (child.get_visible())
                this.snapshot_child(child, target);
        }
    }

    releaseLayers() {
        // Explicit cleanup avoids invoking JS dispose code during GJS GC.
        let child;
        while ((child = this.get_first_child()))
            child.unparent();
    }
});

const GridOverlay = GObject.registerClass(
class GridOverlay extends Gtk.Widget {
    constructor(grid) {
        super({can_target: false});
        this._grid = grid;

        this.connect('unmap', () => {
            this._snapshotReadyPromiseResolve?.(false);
        });
    }

    waitForNextSnapshot() {
        if (!this.get_mapped())
            return Promise.resolve(false);

        if (this._snapshotReadyPromiseResolve)
            return this._snapshotReadyPromise;

        // A covered window may miss the frame. Let the relayout continue.
        const timeout = GLib.timeout_source_new(250);

        this._snapshotReadyPromise = new Promise(resolve => {
            this._snapshotReadyPromiseResolve = resolve;
        }).finally(() => {
            this._snapshotReadyPromiseResolve = null;
            timeout.destroy();
        });

        timeout.set_callback(() => {
            this._snapshotReadyPromiseResolve?.(false);
            return GLib.SOURCE_REMOVE;
        });

        timeout.attach(null);

        this.queue_draw();
        return this._snapshotReadyPromise;
    }

    vfunc_snapshot(snapshot) {
        const width = this.get_allocated_width();
        const height = this.get_allocated_height();

        if (width <= 0 || height <= 0)
            return;

        this._grid._doDrawOnGrid(snapshot);

        // Contribute a node so the frame overwrites stale content.
        const rect = new Graphene.Rect();
        rect.init(0, 0, 1, 1);

        snapshot.append_color(
            new Gdk.RGBA({red: 0, green: 0, blue: 0, alpha: 0.001}),
            rect
        );

        this._snapshotReadyPromiseResolve?.(true);
    }
});

const SnapshotBox = GObject.registerClass(
class SnapshotBox extends Gtk.Box {
    setDrawingSuppressed(suppressed) {
        this._drawingSuppressed = suppressed;
        this.queue_draw();
    }

    vfunc_snapshot(snapshot) {
        const target = this._drawingSuppressed ? new Gtk.Snapshot() : snapshot;

        super.vfunc_snapshot(target);

        if (!this._drawingSuppressed)
            return;

        // Give GTK a frame to replace the original window's last buffer.
        const rect = new Graphene.Rect();
        rect.init(0, 0, 1, 1);

        snapshot.append_color(
            new Gdk.RGBA({red: 0, green: 0, blue: 0, alpha: 0.001}),
            rect
        );
    }
});
