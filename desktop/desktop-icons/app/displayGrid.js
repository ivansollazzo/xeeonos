/* DING: Desktop Icons New Generation for GNOME Shell
 *
 * Gtk4 Port Copyright (C) 2022 - 2026 Sundeep Mediratta (smedius@gmail.com)
 * Copyright (C) 2019 Sergio Costas (rastersoft@gmail.com)
 * Based on code original (C) Carlos Soriano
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
import {Gtk, Gdk, Graphene} from '../dependencies/gi.js';

export {DisplayGrid};

class DisplayGrid {
    constructor(params) {
        const {
            desktopManager,
            desktopName,
            desktopDescription,
            component,
            onGeometryChanged,
            hidden = false,
            desktopIndex = 0,
        } = params;
        this._destroying = false;
        this._desktopManager = desktopManager;
        this._mainapp = desktopManager.mainApp;
        this._dragManager = desktopManager.dragManager;
        this._dropOperations = desktopManager.dropOperations;
        this.Prefs = this._desktopManager.Prefs;
        this.DesktopIconsUtil = this._desktopManager.DesktopIconsUtil;
        this.DBusUtils = this._desktopManager.DBusUtils;
        this.Enums = this._desktopManager.Enums;
        this.elementSpacing = this.Enums.GRID_ELEMENT_SPACING;
        this.gridPadding = this.Enums.GRID_PADDING;
        this._desktopName = desktopName;
        this._desktopIndex = desktopIndex;
        this._desktopDescription = desktopDescription;
        this._hidden = hidden;
        this.directoryOpenTimer = null;
        this.windowGlobalRectangle = new Gdk.Rectangle();
        this._updateWindowGeometry();
        this._updateUnscaledHeightWidthMargins();
        this._createGrids();

        const {Host, Content} = component;

        this._host = new Host({
            application: desktopManager.mainApp,
            title: desktopName,
            x: this._x,
            y: this._y,
            width: this._windowWidth,
            height: this._windowHeight,
            monitorManager: desktopManager.monitorManager,
            monitorIndex: desktopDescription.monitorIndex,
            onClose: () => desktopManager.terminateProgram(),
        });

        this._window = this._host.window;
        this._content = new Content({
            width: this._windowWidth,
            height: this._windowHeight,
            onGeometryChanged: allocation => {
                if (!this._destroying)
                    onGeometryChanged?.(this, allocation);
            },
        });
        this._window.set_child(this._content.overlay);

        this.gridGlobalRectangle = new Gdk.Rectangle();
        this._selectedList = null;
        this._setGridStatus();

        this._updateGridRectangle();
    }

    ensureMapped() {
        return this._host.ensureMapped(this._hidden);
    }

    ensureAllocationComplete() {
        return this._content.ensureAllocationComplete();
    }

    setErrorState() {
        this._host.setErrorState();
    }

    unsetErrorState() {
        this._host.unsetErrorState();
    }

    hide() {
        this._host.hide();
        this._hidden = true;
    }

    show() {
        this._host.show();
        this._hidden = false;
    }

    get iconContainer() {
        return this._content.iconContainer;
    }

    getWindow() {
        return this._window;
    }

    queue_draw() {
        this._content.queue_draw();
        this._window.queue_draw();
    }

    // Establish and update window geometry, establish and update
    // grid for the desktop icons

    updateGridDescription(desktopDescription) {
        this._desktopDescription = desktopDescription;
    }

    _updateWindowGeometry() {
        this._zoom = this._desktopDescription.zoom;
        this._x = this._desktopDescription.x;
        this._y = this._desktopDescription.y;
        this._monitor = this._desktopDescription.monitorIndex;

        // Mutter layout mode 1 reports dimensions already divided by zoom.
        const coordinatesAreLogical =
            this._desktopDescription.mutterLayoutMode === 1;

        this._sizer = coordinatesAreLogical ? 1 : this._desktopDescription.zoom;

        this._windowWidth =
            Math.floor(this._desktopDescription.width / this._sizer);
        this._windowHeight =
            Math.floor(this._desktopDescription.height / this._sizer);
        this.windowGlobalRectangle.x = this._x;
        this.windowGlobalRectangle.y = this._y;
        this.windowGlobalRectangle.width = this._windowWidth;
        this.windowGlobalRectangle.height = this._windowHeight;
    }

    resizeWindow({requestWindowResize = true} = {}) {
        this._updateWindowGeometry();
        if (requestWindowResize) {
            this._host.resize({
                x: this._x,
                y: this._y,
                width: this._windowWidth,
                height: this._windowHeight,
            });
        }
        this.scale = this._window.get_scale_factor();
    }

    _updateUnscaledHeightWidthMargins() {
        this._marginLeftHiddenObject = false;
        this._marginRightHiddenObject = false;
        this._marginTopHiddenObject = false;
        this._marginBottomHiddenObject = false;

        this._marginTop = this._desktopDescription.marginTop + this.gridPadding;

        if (this._marginTop > 1000) {
            this._marginTopHiddenObject = true;
            this._marginTop -= 1000;
        }

        this._marginBottom =
            this._desktopDescription.marginBottom + this.gridPadding;

        if (this._marginBottom > 1000) {
            this._marginBottomHiddenObject = true;
            this._marginBottom -= 1000;
        }

        this._marginLeft =
            this._desktopDescription.marginLeft + this.gridPadding;

        if (this._marginLeft > 1000) {
            this._marginLeftHiddenObject = true;
            this._marginLeft -= 1000;
        }

        this._marginRight =
            this._desktopDescription.marginRight + this.gridPadding;

        if (this._marginRight > 1000) {
            this._marginRightHiddenObject = true;
            this._marginRight -= 1000;
        }

        this._width =
            this._desktopDescription.width -
            this._marginLeft -
            this._marginRight;

        this._height =
            this._desktopDescription.height -
            this._marginTop -
            this._marginBottom;
    }

    _createGrids() {
        this._desktopManager.layoutManager.updateGridGeometry(
            this._desktopIndex, {
                width: this._width,
                height: this._height,
                scaleDivisor: this._sizer,
                marginTop: this._marginTop,
                marginBottom: this._marginBottom,
                marginLeft: this._marginLeft,
                marginRight: this._marginRight,
                desiredCellWidth: this.Prefs.DesiredWidth,
                desiredCellHeight: this.Prefs.DesiredHeight,
                spacing: this.elementSpacing,
            }
        );

        const gridDimensions = this._gridGeometry;

        this._width = gridDimensions.width;
        this._height = gridDimensions.height;
        this._marginTop = gridDimensions.marginTop;
        this._marginBottom = gridDimensions.marginBottom;
        this._marginLeft = gridDimensions.marginLeft;
        this._marginRight = gridDimensions.marginRight;
    }

    _updateGridRectangle() {
        this.gridGlobalRectangle.x = this._x + this._marginLeft;
        this.gridGlobalRectangle.y = this._y + this._marginTop;
        this.gridGlobalRectangle.width = this._width;
        this.gridGlobalRectangle.height = this._height;
    }

    _getGridMargins() {
        return {
            top: this._marginTop,
            bottom: this._marginBottom,
            left: this._marginLeft,
            right: this._marginRight,
        };
    }

    _setGridStatus() {
        this._fileItems = new Map();
        this._desktopManager.layoutManager.resetGridOccupancy(
            this._desktopIndex
        );
    }

    resizeGrid() {
        this._updateUnscaledHeightWidthMargins();
        this._createGrids();
        this._content.applyGeometry({
            windowWidth: this._windowWidth,
            windowHeight: this._windowHeight,
            gridWidth: this._width,
            gridHeight: this._height,
            margins: this._getGridMargins(),
        });

        this._updateGridRectangle();
        this._setGridStatus();
    }

    destroy() {
        this._destroying = true;
        this._content.destroy?.();
        this._host.destroy();
        this._desktopManager.layoutManager
            .removeGridGeometry(this._desktopIndex);
    }

    // Compute correct position for pop up menus relative to
    // margins to prevent going under/over margins

    getIntelligentPosition(gdkRectangle) {
        if (!this._marginLeftHiddenObject &&
            !this._marginRightHiddenObject &&
            !this._marginTopHiddenObject &&
            !this._marginBottomHiddenObject)
            return null;

        var clickLocation = 'center';

        if (this._marginLeft > 0 &&
            (gdkRectangle.x < (this._marginLeft * 2))
        )
            clickLocation = 'left';

        if (this._marginRight > 0 &&
            (
                gdkRectangle.x + gdkRectangle.width >
                (this._windowWidth - this._marginRight * 2.5)
            )
        )
            clickLocation = 'right';

        if (this._marginBottom > 0 &&
            (
                gdkRectangle.y + gdkRectangle.height >
                (this._windowHeight - this._marginBottom * 2)
            )
        ) {
            switch (clickLocation) {
            case 'left':
                clickLocation = 'bottomLeft';
                break;
            case 'right':
                clickLocation = 'bottomRight';
                break;
            default:
                clickLocation = 'bottom';
            }
        }

        if (this._marginTop > 0 &&
            (
                gdkRectangle.y < (this._marginTop * 2)
            )
        ) {
            switch (clickLocation) {
            case 'left':
                clickLocation = 'topLeft';
                break;
            case 'right':
                clickLocation = 'topRight';
                break;
            default:
                clickLocation = 'top';
            }
        }

        var returnvalue;

        switch (clickLocation) {
        case 'left':
            if (this._marginLeftHiddenObject)
                returnvalue = Gtk.PositionType.RIGHT;
            else
                returnvalue = null;

            break;

        case 'right':
            if (this._marginRightHiddenObject)
                returnvalue = Gtk.PositionType.LEFT;
            else
                returnvalue = null;

            break;

        case 'top':
            if (this._marginTopHiddenObject)
                returnvalue = Gtk.PositionType.BOTTOM;
            else
                returnvalue = null;

            break;

        case 'bottom':
            if (this._marginBottomHiddenObject)
                returnvalue = Gtk.PositionType.TOP;
            else
                returnvalue = null;

            break;

        case 'center':
            returnvalue = null;
            break;

        case 'bottomRight':
            if (this._marginBottomHiddenObject &&
                this._marginRightHiddenObject) {
                returnvalue = Gtk.PositionType.LEFT;
                break;
            }

            if (this._marginBottomHiddenObject) {
                returnvalue = Gtk.PositionType.TOP;
                break;
            }

            if (this._marginRightHiddenObject) {
                returnvalue = Gtk.PositionType.LEFT;
                break;
            }

            break;

        case 'bottomLeft':
            if (this._marginBottomHiddenObject &&
                this._marginLeftHiddenObject) {
                returnvalue = Gtk.PositionType.RIGHT;
                break;
            }

            if (this._marginBottomHiddenObject) {
                returnvalue = Gtk.PositionType.TOP;
                break;
            }

            if (this._marginLeftHiddenObject) {
                returnvalue = Gtk.PositionType.RIGHT;
                break;
            }

            break;

        case 'topRight':
            if (this._marginTopHiddenObject && this._marginRightHiddenObject) {
                returnvalue = Gtk.PositionType.LEFT;
                break;
            }

            if (this._marginTopHiddenObject) {
                returnvalue = Gtk.PositionType.BOTTOM;
                break;
            }

            if (this._marginRightHiddenObject) {
                returnvalue = Gtk.PositionType.LEFT;
                break;
            }

            break;

        case 'topLeft':
            if (this._marginTopHiddenObject && this._marginLeftHiddenObject) {
                returnvalue = Gtk.PositionType.RIGHT;
                break;
            }
            if (this._marginTopHiddenObject) {
                returnvalue = Gtk.PositionType.BOTTOM;
                break;
            }
            if (this._marginLeftHiddenObject) {
                returnvalue = Gtk.PositionType.RIGHT;
                break;
            }
            break;

        default:
            returnvalue = null;
        }

        return returnvalue;
    }

    // Functions for computing postion/Geometry

    _getColumnRowFromLocal(x, y) {
        return this._desktopManager.layoutManager.getCellAtPosition(
            this._desktopIndex, x, y
        );
    }

    _getGridLocalCoordinates(x, y) {
        // Returns the local grid coordinates of top left rectangle
        // vertex of the grid that has local x,y
        const [column, row] = this._getColumnRowFromLocal(x, y);

        return this._getLocalCoordinatesForGrid(column, row);
    }

    _getLocalCoordinatesForGrid(column, row) {
        return this._desktopManager.layoutManager.getCellLocalPosition(
            this._desktopIndex, column, row
        );
    }

    coordinatesGlobalToLocal(X, Y, widget = null) {
        const [windowX, windowY] = this._coordinatesGlobalToWindow(X, Y);
        const sourcePoint = new Graphene.Point({x: windowX, y: windowY});

        if (!widget)
            widget = this.iconContainer;

        const [found, targetPoint] =
            this._window.compute_point(widget, sourcePoint);

        if (!found)
            return [0, 0];

        return [targetPoint.x, targetPoint.y];
    }

    _coordinatesGlobalToWindow(X, Y) {
        X -= this._x;
        Y -= this._y;
        return [X, Y];
    }

    _coordinatesWidgetToWidget(x, y, widget1, widget2) {
        const sourcePoint = new Graphene.Point({x, y});
        const [found, targetPoint] =
            widget1.compute_point(widget2, sourcePoint);

        if (!found)
            return [0, 0];

        return [targetPoint.x, targetPoint.y];
    }

    coordinatesLocalToWindow(x, y, widget = null) {
        if (!widget)
            widget = this.iconContainer;

        const sourcePoint = new Graphene.Point({x, y});
        const [found, targetPoint] =
            widget.compute_point(this._window, sourcePoint);

        if (!found)
            return [0, 0];

        return [targetPoint.x, targetPoint.y];
    }

    coordinatesLocalToGlobal(x, y, widget = null) {
        const [X, Y] = this.coordinatesLocalToWindow(x, y, widget);

        return [X + this._x, Y + this._y];
    }

    coordinatesBelongToThisGrid(X, Y) {
        const checkRectangle =
            new Gdk.Rectangle(
                {
                    x: X,
                    y: Y,
                    width: 1,
                    height: 1,
                }
            );

        return this.gridGlobalRectangle.intersect(checkRectangle)[0];
    }

    coordinatesBelongToThisGridWindow(X, Y) {
        const checkRectangle =
            new Gdk.Rectangle(
                {
                    x: X,
                    y: Y,
                    width: 1,
                    height: 1,
                }
            );

        return this.windowGlobalRectangle.intersect(checkRectangle)[0];
    }

    getGlobaltoLocalRectangle(gdkRectangle) {
        const [X, Y] =
            this.coordinatesGlobalToLocal(gdkRectangle.x, gdkRectangle.y);

        return new Gdk.Rectangle(
            {
                x: X,
                y: Y,
                width: gdkRectangle.width,
                height: gdkRectangle.height,
            }
        );
    }

    getCoordinatesOfGridContaining(X, Y, globalCoordinates = false) {
        // returns the local or global coordinates if requested,
        // of the local grid rectangle top left vertex that contains x, y

        if (this.coordinatesBelongToThisGrid(X, Y)) {
            const [x, y] = this.coordinatesGlobalToLocal(X, Y);
            const [localX, localY] = this._getGridLocalCoordinates(x, y);

            return globalCoordinates
                ? this.coordinatesLocalToGlobal(localX, localY)
                : [localX, localY];
        } else {
            return null;
        }
    }

    // Functions to query and set grid use by Icons and files

    _fileAtColumnRow(column, row) {
        if (this.Prefs.freePositionIcons)
            return null;

        return this._desktopManager.layoutManager.getItemAtCell(
            this._desktopIndex, column, row
        );
    }

    _fileAt(x, y) {
        if (!this.Prefs.freePositionIcons) {
            const [column, row] = this._getColumnRowFromLocal(x, y);

            return this._fileAtColumnRow(column, row);
        }

        const widgetAtPointer =
            this.iconContainer.pick(x, y, Gtk.PickFlags.GTK_PICK_DEFAULT);

        if (widgetAtPointer === this.iconContainer)
            return null;

        let fileItemFound = null;
        for (const fileItem of this._fileItems.keys()) {
            const [widgetX, widgetY] =
                this._coordinatesWidgetToWidget(
                    x, y,
                    this.iconContainer,
                    fileItem.container
                );

            if (widgetX === 0 && widgetY === 0)
                continue;

            const localWidget =
                fileItem.container.pick(
                    widgetX,
                    widgetY,
                    Gtk.PickFlags.GTK_PICK_DEFAULT
                );

            if (localWidget === widgetAtPointer) {
                fileItemFound = fileItem;

                break;
            }
        }

        return fileItemFound;
    }

    _isEmptyAt(column, row) {
        return this._desktopManager.layoutManager.isCellEmpty(
            this._desktopIndex, column, row
        );
    }

    _gridInUse(x, y) {
        // returns if the local grid containing local coordinates
        // x, y has a file assigned.
        const [placeX, placeY] = this._getColumnRowFromLocal(x, y);

        return !this._isEmptyAt(placeX, placeY);
    }

    // Apply calculated frames and track rendered actors. LayoutManager owns
    // placement decisions and cell reservations.
    // placement contains local/global coordinates, dimensions, spacing and
    // an optional cell annotation; no actors or placement preferences.
    // Return whether the frame was applied, so only accepted frames reserve
    // cells. Destruction remains this grid's responsibility.
    applyIconPlacement(fileItem, placement) {
        if (this._destroying)
            return false;

        const {
            localX, localY, globalX, globalY, width, height, spacing,
            cell,
        } = placement;

        fileItem.setCoordinates(
            globalX, globalY, width, height, spacing, this
        );
        this.iconContainer.put(fileItem.container, localX, localY);
        this._fileItems.set(fileItem, [localX, localY]);

        fileItem.column = cell?.column ?? null;
        fileItem.row = cell?.row ?? null;
        const [normalizedX, normalizedY] =
            this.getNormalizedCoordinates(localX, localY);

        fileItem.savedCoordinates = [
            globalX, globalY, normalizedX, normalizedY, this._monitor,
        ];

        return true;
    }

    removeItem(fileItem) {
        if (this._fileItems.has(fileItem))
            this._fileItems.delete(fileItem);

        this._desktopManager.layoutManager.removeItemFromGrid(
            this._desktopIndex, fileItem
        );

        this.iconContainer.remove(fileItem.container);
    }

    exportIconPlacements(originalPositions = null) {
        const placements = {};

        if (originalPositions) {
            for (const position of originalPositions) {
                const coordinates = position.savedCoordinates;

                if (!coordinates)
                    continue;

                const belongs = position.monitorIndex != null
                    ? position.monitorIndex === this.monitorIndex
                    : this.coordinatesBelongToThisGridWindow(...coordinates);

                if (!belongs)
                    continue;

                const [x, y] = this.coordinatesGlobalToLocal(...coordinates);
                placements[position.uri] = {x, y};
            }

            return placements;
        }

        for (const [fileItem, [x, y]] of this._fileItems) {
            if (fileItem.isStackMarker)
                continue;

            placements[fileItem.uri] = {x, y};
        }

        return placements;
    }

    makeTopLayerOnGrid(fileItem) {
        if (!this.Prefs.freePositionIcons)
            return;

        const [x, y] = this._fileItems.get(fileItem);

        this.iconContainer.remove(fileItem.container);
        this.iconContainer.put(fileItem.container, x, y);
    }

    getNormalizedCoordinates(x, y) {
        return [x / this.normalizedWidth, y / this.normalizedHeight];
    }

    setNormalizedCoordinates(x, y) {
        const newGlobalX = x * this.normalizedWidth;
        const newGlobalY = y * this.normalizedHeight;

        return [newGlobalX, newGlobalY];
    }

    // Temporary compatibility getters while occupancy/placement migrates.
    get _gridGeometry() {
        return this._desktopManager.layoutManager
            .getGridGeometry(this._desktopIndex);
    }

    get _maxColumns() {
        return this._gridGeometry.columnCount;
    }

    get _maxRows() {
        return this._gridGeometry.rowCount;
    }

    get _elementWidth() {
        return this._gridGeometry.cellWidth;
    }

    get _elementHeight() {
        return this._gridGeometry.cellHeight;
    }

    // Scale used to convert window dimensions to desktop geometry units.
    get geometryScale() {
        return this._sizer;
    }

    get normalizedWidth() {
        return this._width;
    }

    get normalizedHeight() {
        return this._height;
    }

    get monitorIndex() {
        return this._monitor;
    }

    get index() {
        return this._desktopIndex;
    }

    get name() {
        return this._desktopName;
    }
}

