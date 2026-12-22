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
import {Gtk, GLib} from '../dependencies/gi.js';
import {DesktopActorLayer} from '../dependencies/localFiles.js';

export {GridContent};

// Shared GTK content tree. Geometry calculations and placement stay with
// DesktopGrid; window configuration and presentation stay with the host.
class GridContent {
    constructor(actorLayer = new DesktopActorLayer()) {
        this.actorLayer = actorLayer;

        this.iconContainer = new Gtk.Fixed();
        this.iconContext = this.iconContainer.get_style_context();
        this.iconContext.add_class('unhighlightdroptarget');
        this.actorLayer.addLayer(this.iconContainer);

        this.overlay = new Gtk.Overlay();
        this.overlay.set_hexpand(true);
        this.overlay.set_vexpand(true);
        this.overlay.set_child(this.actorLayer);
    }

    applyGeometry({margins}) {
        this.setMargins(this.iconContainer, margins);
        if (this._drawingLayer)
            this.setMargins(this._drawingLayer, margins);
        if (this.widgetContainer)
            this.setMargins(this.widgetContainer, margins);
        if (this.topWidgetContainer)
            this.setMargins(this.topWidgetContainer, margins);
    }

    addDrawingLayer(layer, {margins}) {
        this._drawingLayer = layer;
        this.setMargins(layer, margins);
        this.overlay.add_overlay(layer);
        layer.set_can_target(false);
        layer.set_visible(true);
    }

    createWidgetLayer() {
        this.widgetContainer = new Gtk.Fixed();
        this.actorLayer.addLayer(this.widgetContainer);
        this.widgetContainer.set_name('widget-container');
        this.widgetContainer.set_focusable(true);
        return this.widgetContainer;
    }

    setWidgetLayerOnTop(onTop) {
        // Reorder siblings without unparenting either layer.
        if (onTop) {
            this.widgetContainer.insert_after(this.actorLayer, this.iconContainer);
            this.widgetContainer.add_css_class('widgets-on-top');
        } else {
            this.iconContainer.insert_after(this.actorLayer, this.widgetContainer);
            this.widgetContainer.remove_css_class('widgets-on-top');
        }

        this.iconContainer.opacity = onTop ? 0.05 : 1.0;
        this.iconContainer.set_can_target(!onTop);
        this.widgetContainer.set_can_target(onTop);
    }

    setMargins(widget, {top, bottom, left, right}) {
        widget.margin_top = top;
        widget.margin_bottom = bottom;
        const leftToRight = widget.get_direction() === Gtk.TextDirection.LTR;
        if (leftToRight) {
            widget.margin_start = left;
            widget.margin_end = right;
        } else {
            widget.margin_start = right;
            widget.margin_end = left;
        }
    }

    ensureAllocationComplete() {
        if (this._allocPromise)
            return this._allocPromise;

        const container = this.iconContainer;
        const overlay = this.overlay;

        this._allocPromise = new Promise(resolve => {
            let tickId = 0;
            let stableFrames = 0;

            const cleanup = () => {
                if (tickId)
                    container.remove_tick_callback(tickId);
                this._allocPromise = null;
            };

            const isAllocated = widget => {
                const aw = widget.get_allocated_width();
                const ah = widget.get_allocated_height();
                return aw > 0 && ah > 0;
            };

            const isLayoutReady = () => {
                return isAllocated(container) && isAllocated(overlay);
            };

            if (isLayoutReady()) {
                this.overlay.queue_draw();
                resolve();
                cleanup();
                return;
            }

            tickId = container.add_tick_callback(() => {
                if (isLayoutReady())
                    stableFrames++;
                else
                    stableFrames = 0;

                if (stableFrames >= 2) {
                    cleanup();
                    this.overlay.queue_draw();
                    resolve();
                    return GLib.SOURCE_REMOVE;
                }

                return GLib.SOURCE_CONTINUE;
            });
        });

        return this._allocPromise;
    }

    queue_draw() {
        this.iconContainer.queue_draw();
        this.overlay.queue_draw();
    }
}
