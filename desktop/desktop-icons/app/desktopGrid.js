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
import {GObject, Gtk, Gdk, GLib, Gio, Graphene, Gsk, Adw} from '../dependencies/gi.js';
import {_} from '../dependencies/gettext.js';

import {DisplayGrid, GridOverlay} from '../dependencies/localFiles.js';

export {DesktopGrid};

class DrawGrid extends DisplayGrid {
    constructor(params) {
        super(params);

        this._drawArea = new GridOverlay(this);
        this._content.addDrawingLayer(this._drawArea, {
            windowWidth: this._windowWidth,
            windowHeight: this._windowHeight,
            margins: this._getGridMargins(),
        });
    }

    // Functions for drawing on the grid

    highLightGridAt(x, y) {
        const globalCoordinates = false;
        const selected = this
            .getCoordinatesOfGridContaining(x, y, globalCoordinates);
        this._selectedList = [selected];
        this.updateOverlay();
    }

    unHighLightGrids() {
        this._selectedList = null;
        this.updateOverlay();
    }

    updateOverlay() {
        this._drawArea.queue_draw();
    }

    _overlayHasContent() {
        const hasRubberBand =
            this._dragManager.rubberBand &&
            this._dragManager.selectionRectangle;
        const hasDropRects = (this._selectedList?.length ?? 0) > 0;
        return hasRubberBand || hasDropRects;
    }

    _doDrawOnGrid(snapshot) {
        this._doDrawRubberBand(snapshot);
        this._doDrawDropRectangles(snapshot);
    }

    _doDrawRubberBand(snapshot) {
        if (!this._dragManager.rubberBand ||
            !this._dragManager.selectionRectangle ||
            !this.gridGlobalRectangle
            .intersect(this._dragManager.selectionRectangle)[0]
        )
            return;

        const [xInit, yInit] =
            this.coordinatesGlobalToLocal(
                this._dragManager.x1,
                this._dragManager.y1
            );

        const [xFin, yFin] =
            this.coordinatesGlobalToLocal(
                this._dragManager.x2,
                this._dragManager.y2
            );

        const width = xFin - xInit;
        const height = yFin - yInit;

        const fillColor = new Gdk.RGBA({
            red: this.Prefs.selectColor.red,
            green: this.Prefs.selectColor.green,
            blue: this.Prefs.selectColor.blue,
            alpha: 0.15,
        });

        const outlineColor = new Gdk.RGBA({
            red: this.Prefs.selectColor.red,
            green: this.Prefs.selectColor.green,
            blue: this.Prefs.selectColor.blue,
            alpha: 1.0,
        });

        this._roundedRectangleDraw(
            xInit,
            yInit,
            width,
            height,
            snapshot,
            fillColor,
            outlineColor
        );
    }

    _doDrawDropRectangles(snapshot) {
        if (!this.Prefs.showDropPlace || this._selectedList === null)
            return;

        const fillColor = new Gdk.RGBA({
            red: 1.0 - this.Prefs.selectColor.red,
            green: 1.0 - this.Prefs.selectColor.green,
            blue: 1.0 - this.Prefs.selectColor.blue,
            alpha: 0.4,
        });

        const outlineColor = new Gdk.RGBA({
            red: 1.0 - this.Prefs.selectColor.red,
            green: 1.0 - this.Prefs.selectColor.green,
            blue: 1.0 - this.Prefs.selectColor.blue,
            alpha: 1.0,
        });

        for (const [x, y] of this._selectedList) {
            this._rectangleDraw(
                x, y,
                this._elementWidth,
                this._elementHeight,
                snapshot,
                fillColor,
                outlineColor
            );
        }
    }

    _rectangleDraw(x, y, width, height, snapshot, fillColor, outlineColor) {
        const rect = new Graphene.Rect();
        rect.init(x + 0.5, y + 0.5, width, height);

        snapshot.append_color(fillColor, rect);

        const rr = new Gsk.RoundedRect();
        const zero = new Graphene.Size();
        zero.init(0, 0);
        rr.init(rect, zero, zero, zero, zero);

        snapshot.append_border(
            rr,
            [0.5, 0.5, 0.5, 0.5],
            [outlineColor, outlineColor, outlineColor, outlineColor]
        );
    }

    _roundedRectangleDraw(x, y, width, height, snapshot, fillColor, outlineColor) {
        const cornerRadius = 5;

        const isSquare = width === height;
        const tooLarge = cornerRadius * 2 > Math.min(width, height);

        const useSquareCorners = cornerRadius <= 0 || isSquare || tooLarge;

        const radius =
            useSquareCorners
                ? 0
                : Math.min(cornerRadius, width / 2, height / 2);

        const rect = new Graphene.Rect();
        rect.init(x, y, width, height);

        const size = new Graphene.Size();
        size.init(radius, radius);

        const rr = new Gsk.RoundedRect();
        rr.init(rect, size, size, size, size);

        if (radius > 0) {
            snapshot.push_rounded_clip(rr);
            snapshot.append_color(fillColor, rect);
            snapshot.pop();
        } else {
            snapshot.append_color(fillColor, rect);
        }

        snapshot.append_border(
            rr,
            [1.0, 1.0, 1.0, 1.0],
            [outlineColor, outlineColor, outlineColor, outlineColor]
        );
    }
}


class ControlGrid extends DrawGrid {
    constructor(params) {
        super(params);
        this.dragIsOverGrid = false;
        this._addDragControllers();
    }

    destroy() {
        this.stopDragHandling();
        super.destroy();
    }

    stopDragHandling() {
        this._stopSpringLoadedTimer();
        this.dragIsOverGrid = false;

        if (this._dragPrepareId) {
            this.gridDragController.disconnect(this._dragPrepareId);
            this.gridDragController.disconnect(this._dragBeginId);
            this.gridDragController.disconnect(this._dragCancelId);
            this.gridDragController.disconnect(this._dragEndId);
            this._dragPrepareId = 0;
            this._dragBeginId = 0;
            this._dragCancelId = 0;
            this._dragEndId = 0;
        }
        if (this._dropAcceptId) {
            this.gridDropController.disconnect(this._dropAcceptId);
            this.gridDropController.disconnect(this._dropEnterId);
            this.gridDropController.disconnect(this._dropMotionId);
            this.gridDropController.disconnect(this._dropLeaveId);
            this.gridDropController.disconnect(this._dropId);
            this._dropAcceptId = 0;
            this._dropEnterId = 0;
            this._dropMotionId = 0;
            this._dropLeaveId = 0;
            this._dropId = 0;
        }
        if (this._dropControllerMotionId) {
            this.gridDropControllerMotion.disconnect(this._dropControllerMotionId);
            this._dropControllerMotionId = 0;
        }

        this._dropSession?.destroy();
        this._dropSession = null;
    }

    receiveLeave() {
        this._stopSpringLoadedTimer();
        this._window.queue_draw();
        this._dragManager.onDragLeave();
    }

    receiveMotion(x, y, global) {
        let X;
        let Y;

        if (!global) {
            [x, y] = this._desktopManager.layoutManager.snapDragPosition(
                this._desktopIndex, x, y
            );

            [X, Y] = this.coordinatesLocalToGlobal(x, y);
        }

        this._dragManager.onDragMotion(X, Y);
    }

    refreshDrag(selectedList, ox, oy) {
        if (!this.Prefs.showDropPlace)
            return;

        if (selectedList === null) {
            this._selectedList = null;
            this.updateOverlay();

            return;
        }

        let newSelectedList = [];

        for (let [x, y] of selectedList) {
            x += this._elementWidth / 2;
            y += this._elementHeight / 2;
            x += ox;
            y += oy;

            const r = this.getCoordinatesOfGridContaining(x, y);

            if (r &&
                !isNaN(r[0]) &&
                !isNaN(r[1]) &&
                (!this._gridInUse(r[0], r[1]) ||
                this._fileAt(r[0], r[1])?.isSelected)
            )
                newSelectedList.push(r);
        }

        if (newSelectedList.length === 0) {
            if (this._selectedList !== null) {
                this._selectedList = null;
                this.updateOverlay();
            }

            return;
        }

        if (this._selectedList !== null) {
            if ((newSelectedList[0][0] === this._selectedList[0][0]) &&
                (newSelectedList[0][1] === this._selectedList[0][1])
            )
                return;
        }

        this._selectedList = newSelectedList;
        this.updateOverlay();
    }

    // Private methods

    _addDragControllers() {
        // Bubble-phase controller: delivers key events to DesktopManager for actions
        this._eventKey = Gtk.EventControllerKey.new();
        this._eventKey.set_propagation_phase(Gtk.PropagationPhase.BUBBLE);
        this._window.add_controller(this._eventKey);

        // Capture-phase controller: only caches modifier state, does not invoke actions
        this._eventKeyState = Gtk.EventControllerKey.new();
        this._eventKeyState.set_propagation_phase(Gtk.PropagationPhase.CAPTURE);
        this._window.add_controller(this._eventKeyState);

        this._eventKey.connect(
            'key-pressed',
            this._onKeyPress.bind(this)
        );

        this._eventKeyState.connect(
            'key-pressed',
            this._onModifierUpdate.bind(this)
        );

        this._eventKeyState.connect(
            'key-released',
            this._onModifierClear.bind(this)
        );

        this._eventMotion = Gtk.EventControllerMotion.new();
        this._eventMotion.set_propagation_phase(Gtk.PropagationPhase.BUBBLE);
        this.iconContainer.add_controller(this._eventMotion);

        this._eventMotion.connect(
            'motion',
            (actor, x, y) => {
                if (!this._dragManager.rubberBand)
                    return false;

                const [X, Y] = this.coordinatesLocalToGlobal(x, y);
                this._dragManager.onMotion(X, Y);
                return false;
            }
        );

        this._buttonClick = new Gtk.GestureClick({button: 0});
        this._buttonClick.set_propagation_phase(Gtk.PropagationPhase.BUBBLE);
        this.iconContainer.add_controller(this._buttonClick);
        this._buttonLongClick = new Gtk.GestureLongPress({button: 0});
        this._buttonLongClick.set_propagation_phase(Gtk.PropagationPhase.BUBBLE);
        this.iconContainer.add_controller(this._buttonLongClick);

        this._buttonClick.set_exclusive(true);
        this._buttonLongClick.set_exclusive(true);
        this._buttonClick.group(this._buttonLongClick);
        this._longHandled = false;

        this._buttonLongClick.connect('pressed', (actor, x, y) => {
            this._longHandled = true;
            this._doGestureLongPress(actor, x, y);
        });

        this._buttonLongClick.connect('cancelled', _actor => {
            this._longHandled = false;
        });

        this._buttonClick.connect('pressed', (actor, nPress, x, y) => {
            this._doGesturePress(actor, nPress, x, y);
        });

        this._buttonClick.connect('released', (actor, nPress, x, y) => {
            if (this._longHandled)
                this._longHandled = false;

            this._doGestureRelease(actor, nPress, x, y);
        });

        this._setDropDestination(this.iconContainer);
        this._setDragSource(this.iconContainer);
    }

    _onKeyPress(actor, keyval, keycode, state)  {
        this._desktopManager.onKeyPress(
            keyval,
            keycode,
            state,
            this
        );
    }

    _onModifierUpdate(_actor, _keyval, _keycode, state) {
        this._desktopManager.updateModifierState(state);
    }

    _onModifierClear() {
        this._desktopManager.clearModifierState();
    }

    _doGestureLongPress(actor, x, y) {
        const button = actor.get_current_button();
        const state = this._buttonClick.get_current_event_state();
        const isCtrl = (state & Gdk.ModifierType.CONTROL_MASK) !== 0;
        const isShift = (state & Gdk.ModifierType.SHIFT_MASK) !== 0;
        const [X, Y] = this.coordinatesLocalToGlobal(x, y);

        const clickItem = this._fileAt(x, y);
        const clickItemClickable = this._clickItemClickable(clickItem, X, Y);

        if (clickItemClickable) {
            clickItem
            ._onLongPressButton(actor, X, Y, x, y, isShift, isCtrl);
            return;
        }

        this._desktopManager
            .onLongPressButton(X, Y, x, y, button, isShift, isCtrl, this);
    }

    _clickItemClickable(clickedItem, X, Y) {
        if (!clickedItem)
            return false;

        const clickRectangle =
            new Gdk.Rectangle({x: X, y: Y, width: 1, height: 1});

        return clickRectangle.intersect(clickedItem.iconRectangle)[0] ||
            clickRectangle.intersect(clickedItem.labelRectangle)[0];
    }

    _doGesturePress(actor, nPress, x, y) {
        if (this._desktopManager.closePopUps())
            return;

        const button = actor.get_current_button();
        const timestamp = actor.get_current_event_time();
        const state = this._buttonClick.get_current_event_state();
        const isCtrl = (state & Gdk.ModifierType.CONTROL_MASK) !== 0;
        const isShift = (state & Gdk.ModifierType.SHIFT_MASK) !== 0;
        const [X, Y] = this.coordinatesLocalToGlobal(x, y);

        const clickItem = this._fileAt(x, y);

        if (clickItem && this._clickItemClickable(clickItem, X, Y)) {
            clickItem
                ._onPressButton(
                    actor,
                    nPress,
                    X, Y,
                    x, y,
                    isShift,
                    isCtrl,
                    timestamp
                );
            return;
        }

        this._desktopManager
            .onPressButton(X, Y, x, y, button, isShift, isCtrl, this, timestamp);
    }

    async _doGestureRelease(actor, nPress, x, y) {
        const button = actor.get_current_button();
        const state = this._buttonClick.get_current_event_state();
        const isCtrl = (state & Gdk.ModifierType.CONTROL_MASK) !== 0;
        const isShift = (state & Gdk.ModifierType.SHIFT_MASK) !== 0;
        const [X, Y] = this.coordinatesLocalToGlobal(x, y);

        const clickItem = this._fileAt(x, y);
        const clickItemClickable = this._clickItemClickable(clickItem, X, Y);

        if (clickItemClickable && !this._dragManager.rubberBand) {
            clickItem._onReleaseButton(
                actor, nPress, X, Y, x, y, isShift, isCtrl);
            return;
        }

        this._dragManager.onReleaseButton();

        await this._desktopManager
            .onReleaseButton(X, Y, x, y, button, isShift, isCtrl, this)
            .catch(logError);
    }

    _setDropDestination(widget) {
        this.gridDropController = new Gtk.DropTargetAsync();
        this._dropSession = new this._desktopManager.DropSession(
            this.gridDropController,
            this._desktopManager
        );
        this.gridDropController.set_actions(
            this._dropSession.supportedDropActions
        );

        // Parameterized MIME names cannot be enumerated ahead of time.
        // The accept handler filters all offers, including exact
        // source-supplied filename tokens.
        this.gridDropController.set_formats(null);

        this._dropAcceptId = this.gridDropController.connect(
            'accept',
            (_actor, drop) => this._dropSession.accept(drop)
        );

        this._dropEnterId = this.gridDropController.connect(
            'drag-enter',
            (_actor, drop) => this._beginDropHover(drop)
        );

        this._dropMotionId = this.gridDropController.connect(
            'drag-motion',
            (_actor, drop, x, y) => this._updateDropHover(drop, x, y)
        );

        this._dropLeaveId = this.gridDropController.connect(
            'drag-leave',
            (_actor, drop) => this._endDropHover(drop)
        );

        this._dropId = this.gridDropController.connect(
            'drop',
            (_actor, drop, x, y) => this._routeDroppedData(drop, x, y)
        );

        widget.add_controller(this.gridDropController);

        this.gridDropControllerMotion = new Gtk.DropControllerMotion();

        this._dropControllerMotionId = this.gridDropControllerMotion.connect(
            'motion',
            (actor, x, y) => {
                if (!this.gridDropControllerMotion.is_pointer) {
                    const fileItem = this._fileAt(x, y);

                    if (fileItem && fileItem.dropCapable) {
                        this._dragManager.clearDropTargetHighlight();
                        fileItem.highLightDropTarget();
                    }

                    if (fileItem && (fileItem.isDirectory || fileItem.isDrive))
                        this._startSpringLoadedTimer(fileItem);
                } else {
                    this._dragManager.clearDropTargetHighlight();
                    this._stopSpringLoadedTimer();
                }
            }
        );

        widget.add_controller(this.gridDropControllerMotion);
    }

    _beginDropHover(drop) {
        this.dragIsOverGrid = true;
        return this._dropSession.enter(drop);
    }

    _updateDropHover(drop, x, y) {
        const destination = this._findDropDestination(x, y);

        this.receiveMotion(x, y, false);
        return this._dropSession.motion(drop, destination);
    }

    _findDropDestination(x, y) {
        const fileItem = this._fileAt(x, y);
        const globalCoordinates = this.coordinatesLocalToGlobal(x, y);

        return {
            fileItem,
            localPosition: [x, y],
            globalPosition: globalCoordinates,
        };
    }

    _endDropHover(drop) {
        this._dropSession.leave(drop);
        this.dragIsOverGrid = false;
        this.receiveLeave();
    }

    _routeDroppedData(drop, x, y) {
        const session = this._dropSession;
        const pointerDestination = this._findDropDestination(x, y);
        const effectiveDestination = session.resolveEffectiveDestination(
            drop,
            pointerDestination
        );

        if (!session.canDropOn(effectiveDestination)) {
            this._dropSession.release(drop);
            return false;
        }

        const selectedAction = session.selectedAction;
        if (session.route ===
            this.Enums.DndOfferRoute.INTERNAL_DESKTOP_ITEMS &&
            !effectiveDestination.fileItem &&
            selectedAction === Gdk.DragAction.MOVE) {
            return this._moveDroppedDesktopIcons(
                drop,
                effectiveDestination,
                selectedAction
            );
        }

        const dropContext = session.dropContext;

        // Start the asynchronous read → selected action → native finish chain.
        // `void` explicitly discards the returned Promise; the GTK handler
        // returns without awaiting its completion.
        void this._completeAcceptedDrop(dropContext);

        // True means that we accepted responsibility for finishing the drop;
        // it does not mean that the asynchronous operation has finished yet.
        return true;
    }

    _moveDroppedDesktopIcons(drop, destination, selectedAction) {
        const [xOrigin, yOrigin] =
            this._dragManager.dragItem.getCoordinates().slice(0, 3);
        const [X, Y] = this._dropOperations.desktopPositionForDrop(
            destination.globalPosition
        );

        this._dragManager.doMoveWithDragAndDrop(xOrigin, yOrigin, X, Y);
        this._dropSession.completeDrop(drop, selectedAction);
        this.receiveLeave();
        return true;
    }

    async _completeAcceptedDrop(dropContext) {
        const session = this._dropSession;
        const noAction = Gdk.DragAction.NONE ?? 0;
        let performedAction = noAction;
        try {
            const dropContents = await session.readDropContents(dropContext);
            performedAction = await this._performSelectedDropAction(
                dropContext,
                dropContents
            ) ?? noAction;
        } catch (e) {
            session.reportDropError(dropContext, e);
        } finally {
            const ownsDropFeedback = !session.drop ||
                session.drop === dropContext.drop;
            try {
                session.completeDrop(dropContext.drop, performedAction);
            } finally {
                if (ownsDropFeedback && this._dropSession === session)
                    this._clearDropFeedback();
            }
        }
    }

    _performSelectedDropAction(dropContext, dropContents) {
        if (dropContext.cancellable.is_cancelled())
            return Gdk.DragAction.NONE ?? 0;

        const {drop, effectiveDestination, selectedAction} = dropContext;

        if (dropContents.type ===
            this.Enums.DropContentsType.FILE_REFERENCES) {
            return this._routeFileReferences(
                drop,
                dropContents,
                effectiveDestination,
                selectedAction
            );
        }

        return this._dropOperations.createDroppedContent(
            dropContents,
            effectiveDestination
        );
    }

    _routeFileReferences(drop, fileReferences, destination, selectedAction) {
        const {fileItem, localPosition, globalPosition} = destination;
        const [x, y] = localPosition;
        const [X, Y] = globalPosition;
        const event = {
            parentWindow: this._window,
            timestamp: Gdk.CURRENT_TIME,
        };
        const isInAppDrag = drop.get_drag() !== null;
        const sharedArguments = [
            fileReferences.references,
            fileReferences.format,
            selectedAction,
            isInAppDrag,
            event,
            this._dragManager.dragItem,
        ];

        if (fileItem) {
            return fileItem.receiveDrop(
                X,
                Y,
                x,
                y,
                ...sharedArguments
            ).catch(e => console.error(e));
        }

        return this._receiveDrop(
            x,
            y,
            ...sharedArguments
        ).catch(e => console.error(e));
    }

    async _receiveDrop(
        x, y,
        fileReferences,
        referenceFormat,
        gdkDropAction,
        isInAppDrag,
        event,
        dragItem
    ) {
        const [X, Y] = this.coordinatesLocalToGlobal(x, y);
        this._dragManager.onDragLeave();

        if (referenceFormat === this.Enums.DndTargetInfo.DING_ICON_LIST &&
            gdkDropAction === Gdk.DragAction.MOVE) {
            const [originX, originY] = dragItem.getCoordinates().slice(0, 3);
            const [dropX, dropY] =
                this._dropOperations.desktopPositionForDrop([X, Y]);
            this._dragManager.doMoveWithDragAndDrop(
                originX,
                originY,
                dropX,
                dropY
            );
            return Gdk.DragAction.MOVE;
        }

        const returnAction =
            await this._dropOperations
                .handleFileDrop(
                    [X, Y],
                    fileReferences,
                    referenceFormat,
                    gdkDropAction,
                    isInAppDrag,
                    event
                )
                .catch(e => console.error(e));
        return returnAction;
    }

    _clearDropFeedback() {
        this.receiveLeave();
    }

    _startSpringLoadedTimer(fileItem) {
        if (!this.Prefs.openFolderOnDndHover || this.directoryOpenTimer)
            return;

        if (this._dragManager.dragItem?.uri === fileItem.uri)
            return;

        this.directoryOpenTimer =
            GLib.timeout_add(
                GLib.PRIORITY_DEFAULT,
                this.Enums.DND_HOVER_TIMEOUT,
                () => {
                    const context =
                        Gdk.Display.get_default()
                        .get_app_launch_context();

                    context.set_timestamp(Gdk.CURRENT_TIME);

                    try {
                        Gio.AppInfo.launch_default_for_uri(
                            fileItem.uri,
                            context
                        );
                    } catch (e) {
                        console.error(e, `Error opening ${fileItem.uri}` +
                            ` in GNOME Files: ${e.message}`);
                    }

                    this.directoryOpenTimer = 0;
                    return GLib.SOURCE_REMOVE;
                }
            );
    }

    _stopSpringLoadedTimer() {
        if (this.directoryOpenTimer)
            GLib.Source.remove(this.directoryOpenTimer);

        this.directoryOpenTimer = 0;
    }

    _setDragSource(widget) {
        const widgetDragController = Gtk.DragSource.new();
        this.gridDragController = widgetDragController;
        let clickItem;

        this._dragPrepareId = widgetDragController.connect(
            'prepare',
            (_actor, x, y) => {
                clickItem = this._fileAt(x, y);
                if (!clickItem)
                    return null;

                const hotspot = this._coordinatesWidgetToWidget(
                    x, y,
                    this.iconContainer,
                    clickItem._icon
                ).map(f => Math.floor(Math.max(f)));

                return this._dragManager.prepareDrag(
                    widgetDragController, clickItem, hotspot
                );
            }
        );

        this._dragBeginId = widgetDragController.connect(
            'drag-begin',
            () => this._dragManager.onDragBegin(clickItem)
        );

        this._dragCancelId = widgetDragController.connect(
            'drag-cancel',
            (_actor, _drag, reason) => this._dragManager.onDragCancel(reason)
        );

        this._dragEndId = widgetDragController.connect(
            'drag-end',
            () => this._dragManager.onDragEnd(clickItem)
        );

        widget.add_controller(widgetDragController);
    }
}

/* A Picture that can translate itself at paint time (render-only) */
const OffsetPicture = GObject.registerClass({
    Properties: {
        'tx': GObject.ParamSpec.double('tx', 'tx', 'translate x',
            GObject.ParamFlags.READWRITE | GObject.ParamFlags.EXPLICIT_NOTIFY,
            -1e6, 1e6, 0.0),
        'ty': GObject.ParamSpec.double('ty', 'ty', 'translate y',
            GObject.ParamFlags.READWRITE | GObject.ParamFlags.EXPLICIT_NOTIFY,
            -1e6, 1e6, 0.0),
        'scale':  GObject.ParamSpec.double('scale', '', '',
            GObject.ParamFlags.READWRITE, 0.5, 2.0, 1.0),
        'pivot-x': GObject.ParamSpec.double('pivot-x', '', '',
            GObject.ParamFlags.READWRITE, -1e6, 1e6, 0),
        'pivot-y': GObject.ParamSpec.double('pivot-y', '', '',
            GObject.ParamFlags.READWRITE, -1e6, 1e6, 0),
    },
}, class OffsetPicture extends Gtk.Picture {
    constructor(props = {}) {
        super(
            Object.assign({
                hexpand: false,
                vexpand: false,
                halign: Gtk.Align.START,
                valign: Gtk.Align.START,
                can_target: false,
            },
            props)
        );
        this._tx = 0.0;
        this._ty = 0.0;
        this._scale = 1.0;
        this._pivot_x = 0.0;
        this._pivot_y = 0.0;
    }

    get tx() {
        return this._tx;
    }

    set tx(v) {
        v = Number(v);
        if (v !== this._tx) {
            this._tx = v;
            this.notify('tx');
            this.queue_draw();
        }
    }

    get ty() {
        return this._ty;
    }

    set ty(v) {
        v = Number(v);
        if (v !== this._ty) {
            this._ty = v;
            this.notify('ty');
            this.queue_draw();
        }
    }

    get scale() {
        return this._scale;
    }

    set scale(v) {
        v = Number(v);
        if (v !== this._scale) {
            this._scale = v;
            this.notify('scale');
            this.queue_draw();
        }
    }

    get pivot_x() {
        return this._pivot_x;
    }

    set pivot_x(v) {
        v = Number(v);
        if (v !== this._pivot_x) {
            this._pivot_x = v;
            this.notify('pivot-x');
            this.queue_draw();
        }
    }

    get pivot_y() {
        return this._pivot_y;
    }

    set pivot_y(v) {
        v = Number(v);
        if (v !== this._pivot_y) {
            this._pivot_y = v;
            this.notify('pivot-y');
            this.queue_draw();
        }
    }

    vfunc_snapshot(snapshot) {
        const a = this.get_allocation();
        if (a.width <= 0 || a.height <= 0)
            return;

        snapshot.save();
        try {
            const rect = new Graphene.Rect();
            rect.init(0, 0, a.width, a.height);
            snapshot.push_clip(rect);
            try {
                snapshot.translate(
                    new Graphene.Point({x: this._tx, y: this._ty}));
                snapshot.translate(
                    new Graphene.Point({x: this.pivot_x, y: this.pivot_y}));
                snapshot.scale(this.scale, this.scale);
                snapshot.translate(
                    new Graphene.Point({x: -this.pivot_x, y: -this.pivot_y}));

                super.vfunc_snapshot(snapshot);
            } finally {
                snapshot.pop();
            }
        } finally {
            snapshot.restore();
        }
    }
});

// A full-size layer that only participates in hit testing where a widget is
// present. Empty areas continue to receive desktop/icon input underneath it.
const TopWidgetContainer = GObject.registerClass(
    class TopWidgetContainer extends Gtk.Fixed {
        vfunc_contains(x, y) {
            let child = this.get_first_child();
            while (child) {
                const [found, point] = this.compute_point(
                    child,
                    new Graphene.Point({x, y})
                );
                if (found && child.contains(point.x, point.y)) {
                    this.topLayerWidgetHit(child);
                    return true;
                }

                child = child.get_next_sibling();
            }

            this.topLayerWidgetHit(null);
            return false;
        }
    }
);

// Adds an auxiliary fixed layer that can sit above/below the icon grid.
class WidgetGrid extends ControlGrid {
    constructor(params) {
        super(params);
        this._selectedWidget = null;   // instanceId
        this._draggedWidget = null;    // instanceId
        this._topLayerDeselectSource = 0;
        this._topLayerSelectSource = 0;
        this._topLayerPendingInstanceId = null;
        this._widgetContainerControllers = [];
        // Pending only until the pointer moves far enough to count as a drag.
        this._pendingChromeDrag = null;
        // Small pointer jitter should not steal clicks from draggable chrome.
        this._chromeDragThreshold = 5;
        this.widgetGridEnabled = false;
        this._gridSize = this.Enums.WIDGET_GRID_SIZE;

        this._content.createWidgetLayer();
        this._content.topWidgetContainer = new TopWidgetContainer();
        this.topWidgetContainer.topLayerWidgetHit =
            this._topLayerWidgetHit.bind(this);
        const topWidgetMotion = new Gtk.EventControllerMotion({
            propagation_phase: Gtk.PropagationPhase.CAPTURE,
        });
        this.topWidgetContainer.add_controller(topWidgetMotion);
        const motionId = topWidgetMotion.connect('motion',
            (_controller, x, y) => {
                const widget = this._findWidgetAt(
                    x,
                    y,
                    this.topWidgetContainer
                );
                this._topLayerWidgetHit(widget);
            });
        const leaveId = topWidgetMotion.connect('leave', () =>
            this._topLayerWidgetHit(null));
        this._widgetContainerControllers.push({
            container: this.topWidgetContainer,
            controller: topWidgetMotion,
            signalIds: [motionId, leaveId],
        });
        this.topWidgetContainer.set_name('top-widget-container');
        this._content.actorLayer.addLayer(this.topWidgetContainer);
        this.resizeGrid();
        this._widgetContainerOnTop = true;
        this.lowerWidgetContainer();

        this._addWidgetContainerControllers(this.widgetContainer);
        this._addWidgetContainerControllers(this.topWidgetContainer);
    }

    _addWidgetContainerControllers(container) {
        const drag = new Gtk.GestureDrag({button: 1});
        drag.set_propagation_phase(Gtk.PropagationPhase.CAPTURE);
        container.add_controller(drag);

        const click = new Gtk.GestureClick({button: 0});
        click.set_propagation_phase(Gtk.PropagationPhase.CAPTURE);
        container.add_controller(click);

        const contextClick = new Gtk.GestureClick({button: 3});
        contextClick.set_propagation_phase(Gtk.PropagationPhase.CAPTURE);
        container.add_controller(contextClick);

        click.set_exclusive(true);
        drag.set_exclusive(true);
        click.group(drag);

        const dragBeginId = drag.connect('drag-begin', (gesture, x, y) =>
            this._onWidgetMoveDragBegin(gesture, x, y, container));
        const dragUpdateId = drag.connect(
            'drag-update',
            this._onWidgetMoveDragUpdate.bind(this)
        );
        const dragEndId = drag.connect(
            'drag-end',
            this._onWidgetMoveDragEnd.bind(this)
        );
        const clickPressedId = click.connect(
            'pressed',
            (gesture, nPress, x, y) =>
                this._onClick(gesture, nPress, x, y, container));
        const clickReleasedId = click.connect(
            'released',
            this._onClickRelease.bind(this)
        );
        const contextPressedId = contextClick.connect(
            'pressed',
            (gesture, nPress, x, y) =>
                this._onWidgetContextMenu(gesture, nPress, x, y, container));

        this._widgetContainerControllers.push(
            {
                container,
                controller: drag,
                signalIds: [dragBeginId, dragUpdateId, dragEndId],
            },
            {
                container,
                controller: click,
                signalIds: [clickPressedId, clickReleasedId],
            },
            {
                container,
                controller: contextClick,
                signalIds: [contextPressedId],
            }
        );
    }

    get widgetContainer() {
        return this._content.widgetContainer;
    }

    get topWidgetContainer() {
        return this._content.topWidgetContainer;
    }

    _topLayerWidgetHit(widget) {
        if (widget && this._isWidgetChromeActor(widget)) {
            if (this._topLayerDeselectSource) {
                GLib.source_remove(this._topLayerDeselectSource);
                this._topLayerDeselectSource = 0;
            }
            if (this._topLayerSelectSource) {
                GLib.source_remove(this._topLayerSelectSource);
                this._topLayerSelectSource = 0;
                this._topLayerPendingInstanceId = null;
            }
            return;
        }

        if (!widget) {
            if (this._topLayerSelectSource) {
                GLib.source_remove(this._topLayerSelectSource);
                this._topLayerSelectSource = 0;
                this._topLayerPendingInstanceId = null;
            }
            if (this._topLayerDeselectSource)
                return;

            this._topLayerDeselectSource = GLib.timeout_add(
                GLib.PRIORITY_DEFAULT,
                500,
                () => {
                    this._topLayerDeselectSource = 0;
                    this._selectedWidget = null;
                    this._desktopManager.widgetManager
                        .clearSelectedInstance();
                    return GLib.SOURCE_REMOVE;
                }
            );
            return;
        }

        if (this._topLayerDeselectSource) {
            GLib.source_remove(this._topLayerDeselectSource);
            this._topLayerDeselectSource = 0;
        }

        const instanceId = widget.widgetInstanceId;

        const widgetManager = this._desktopManager.widgetManager;
        const selectedInstanceId = widgetManager.getSelectedInstanceId();

        if (!instanceId || instanceId === selectedInstanceId) {
            if (this._topLayerSelectSource) {
                GLib.source_remove(this._topLayerSelectSource);
                this._topLayerSelectSource = 0;
                this._topLayerPendingInstanceId = null;
            }
            return;
        }

        if (this._topLayerPendingInstanceId === instanceId)
            return;

        if (this._topLayerSelectSource)
            GLib.source_remove(this._topLayerSelectSource);

        this._topLayerPendingInstanceId = instanceId;
        this._topLayerSelectSource = GLib.timeout_add(
            GLib.PRIORITY_DEFAULT,
            500,
            () => {
                this._topLayerSelectSource = 0;
                this._topLayerPendingInstanceId = null;
                this._selectedWidget = instanceId;
                widgetManager.selectInstance(instanceId);
                return GLib.SOURCE_REMOVE;
            }
        );
    }

    isWidgetContainerOnTop() {
        return this._widgetContainerOnTop;
    }

    raiseWidgetContainer() {
        this._setWidgetContainerLayer(true);
    }

    lowerWidgetContainer() {
        this._setWidgetContainerLayer(false);
    }

    setWidgetContainerOnTop(onTop = true) {
        this._setWidgetContainerLayer(onTop);
    }

    toggleWidgetLayer() {
        this.setWidgetContainerOnTop(!this._widgetContainerOnTop);
    }

    restoreWidgetLayerFocus() {
        if (!this._widgetContainerOnTop)
            return;

        this._window.present();

        if (this.widgetContainer.grab_focus())
            return;

        this._window.grab_focus();
    }

    _setWidgetContainerLayer(onTop) {
        if (onTop === this._widgetContainerOnTop)
            return;

        this._widgetContainerOnTop = onTop;
        this._content.setWidgetLayerOnTop(onTop);

        this.topWidgetContainer.insert_after(
            this._content.actorLayer,
            this._content.iconContainer
        );
        this.topWidgetContainer.set_can_target(!onTop);
        if (onTop) {
            this.widgetContainer.insert_after(
                this._content.actorLayer,
                this.topWidgetContainer
            );
            this._window.add_css_class('widgets-on-top');
            this._desktopManager.unselectAll();
            this._desktopManager.closeFocusStealingWindows();
            this._mainapp.set_accels_for_action(
                'app.lowerWidgetLayer',
                ['Escape']
            );

            this.restoreWidgetLayerFocus();
        } else {
            this._window.remove_css_class('widgets-on-top');
            this._desktopManager.widgetManager?.clearSelectedInstance();
            this._mainapp.set_accels_for_action('app.lowerWidgetLayer', []);
        }

        this._desktopManager.widgetManager
            ?.handleWidgetContainerLayerChange(this.monitorIndex, this._widgetContainerOnTop);
    }

    _onWidgetContextMenu(gesture, _nPress, x, y, container) {
        if (!this._widgetContainerOnTop || container !== this.widgetContainer)
            return;

        if (this._findWidgetAt(x, y, container))
            return;

        gesture.set_state(Gtk.EventSequenceState.CLAIMED);

        const menu = new Gio.Menu();
        menu.append(_('Back to Desktop'), 'app.lowerWidgetLayer');
        menu.append(_('Toggle Widget Grid'), 'app.toggleWidgetGrid');
        menu.append(_('Add Widget...'), 'app.addWidget');

        const popover = Gtk.PopoverMenu.new_from_model(menu);
        popover.set_parent(container);
        popover.set_pointing_to(new Gdk.Rectangle({x, y, width: 1, height: 1}));
        popover.set_has_arrow(false);
        popover.popup();
        popover.connect('closed', () => {
            GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                popover.unparent();
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    _onKeyPress(actor, keyval, keycode, state)  {
        if (this._widgetContainerOnTop)
            return true;

        return super._onKeyPress(actor, keyval, keycode, state);
    }

    beginWidgetMove(instanceId, startX, startY, allowChrome = false) {
        this.restoreWidgetLayerFocus();
        this._dragStartX = startX;
        this._dragStartY = startY;
        this._selectedWidget = instanceId;

        this._draggedWidget = this._findWidgetByInstanceId(instanceId);

        this._dragPointerOffsetX = 0;
        this._dragPointerOffsetY = 0;

        if (!this._draggedWidget ||
            (!allowChrome && this._isWidgetChromeActor(this._draggedWidget)))
            return false;

        const frame =
            this._desktopManager.widgetManager.getInstanceFrame(instanceId);

        if (frame) {
            this._dragPointerOffsetX = startX - frame.x;
            this._dragPointerOffsetY = startY - frame.y;
        }

        if (this._selectedWidget === instanceId)
            this._desktopManager.widgetManager.hideSelectionChromeDuringDrag();

        this._setWidgetDraggingState(true);
        return true;
    }

    _onWidgetMoveDragBegin(gesture, startX, startY, container) {
        const target = this._findWidgetAt(startX, startY, container);
        if (!target)
            return;

        if (!this._isWidgetDraggableChromeActor(target))
            return;

        const instanceId = target.widgetInstanceId;
        if (!instanceId)
            return;

        // Record the chrome press; actual drag start waits for movement.
        this._pendingChromeDrag = {
            instanceId,
            startX,
            startY,
        };
    }

    _onWidgetMoveDragUpdate(gesture, offsetX, offsetY) {
        if (this._pendingChromeDrag) {
            // Ignore small jitter until the pointer has moved far enough
            // to count as a real drag. This will reliably deliver clicks
            // to the underlying chrome as we are using a grouped controllers
            const dist = offsetX * offsetX + offsetY * offsetY;
            const threshold =
                this._chromeDragThreshold * this._chromeDragThreshold;
            if (dist < threshold)
                return;

            const started = this.beginWidgetMove(
                this._pendingChromeDrag.instanceId,
                this._pendingChromeDrag.startX,
                this._pendingChromeDrag.startY,
                true
            );

            if (!started) {
                this._pendingChromeDrag = null;
                gesture.set_state(Gtk.EventSequenceState.DENIED);
                return;
            }

            gesture.set_state(Gtk.EventSequenceState.CLAIMED);
            this._pendingChromeDrag = null;
        }

        this.updateWidgetMove(offsetX, offsetY);
    }

    _onWidgetMoveDragEnd(_gesture, offsetX, offsetY) {
        this.endWidgetMove(offsetX, offsetY);
        if (this._draggedWidget &&
            this._isWidgetDraggableChromeActor(this._draggedWidget))
            this._desktopManager.widgetManager.clearSelectedInstance();

        this.click = null;
        this._pendingChromeDrag = null;
    }

    _findWidgetAt(lx, ly, container = null) {
        const targetContainer = container ?? this.widgetContainer;
        const picked =
            targetContainer.pick(lx, ly, Gtk.PickFlags.DEFAULT);

        return this._widgetFromPickedActor(picked, targetContainer);
    }

    _widgetFromPickedActor(picked, container = this.widgetContainer) {
        if (!picked)
            return null;

        // We only want to return a direct child in widgetContainer,
        let w = picked;
        while (w && w !== container) {
            if (w.get_parent() === container)
                return w;

            w = w.get_parent();
        }

        return null;
    }

    _findWidgetByInstanceId(instanceId) {
        if (!instanceId)
            return null;

        for (const container of [this.widgetContainer, this.topWidgetContainer]) {
            let child = container.get_first_child();
            while (child) {
                if (child.widgetInstanceId === instanceId)
                    return child;

                child = child.get_next_sibling();
            }
        }

        return null;
    }

    updateWidgetMove(offsetX, offsetY) {
        if (!this._draggedWidget)
            return;

        const lx = this._dragStartX + offsetX;
        const ly = this._dragStartY + offsetY;
        this._moveDraggedWidgetToPointer(lx, ly);
    }

    _getWidgetSnappedPosition(lx, ly) {
        let newLocalX = Math.round(lx / this._gridSize) * this._gridSize;
        let newLocalY = Math.round(ly / this._gridSize) * this._gridSize;
        newLocalX = Math.max(0, Math.min(newLocalX, this._width - this._gridSize));
        newLocalY = Math.max(0, Math.min(newLocalY, this._height - this._gridSize));
        return [newLocalX, newLocalY];
    }

    endWidgetMove(offsetX, offsetY) {
        if (!this._draggedWidget)
            return;

        const lx = this._dragStartX + offsetX;
        const ly = this._dragStartY + offsetY;
        this._finishDraggedWidgetAtPointer(lx, ly);
    }

    _moveDraggedWidgetToPointer(lx, ly) {
        if (!this._draggedWidget)
            return;

        const instanceId = this._draggedWidget.widgetInstanceId;
        const [offX, offY] = this._getWidgetOffsets(instanceId);
        let newLocalX = lx - offX;
        let newLocalY = ly - offY;

        if (this.widgetGridEnabled) {
            [newLocalX, newLocalY] =
                this._getWidgetSnappedPosition(newLocalX, newLocalY);
        }

        const parent = this._draggedWidget.get_parent?.();
        if (parent?.move)
            parent.move(this._draggedWidget, newLocalX, newLocalY);
    }

    _finishDraggedWidgetAtPointer(lx, ly) {
        if (!this._draggedWidget)
            return;

        const instanceId = this._draggedWidget.widgetInstanceId;
        const [offX, offY] = this._getWidgetOffsets(instanceId);
        let newLocalX = lx - offX;
        let newLocalY = ly - offY;

        if (this.widgetGridEnabled) {
            [newLocalX, newLocalY] =
                this._getWidgetSnappedPosition(newLocalX, newLocalY);
        }

        this._desktopManager.widgetManager.setInstanceFrame(instanceId, newLocalX, newLocalY);

        this._desktopManager.reconcileLayout([], [instanceId]);

        if (this._selectedWidget === instanceId) {
            this._desktopManager.widgetManager
                .updateSelectionChromePositionFor(instanceId);
        }

        this._setWidgetDraggingState(false);
        this._draggedWidget = null;
        this._dragPointerOffsetX = null;
        this._dragPointerOffsetY = null;
    }

    _setWidgetDraggingState(isDragging) {
        if (!this._draggedWidget)
            return;

        const ctx = this._draggedWidget.get_style_context();
        if (isDragging)
            ctx.add_class('dragging');
        else
            ctx.remove_class('dragging');
    }

    _getWidgetOffsets(instanceId) {
        const inst = this._desktopManager.widgetManager.getInstance(instanceId);
        const fallbackOffsetX = inst ? inst.width / 2 : 0;
        const fallbackOffsetY = inst ? inst.height / 2 : 0;

        const offsetX =
            typeof this._dragPointerOffsetX === 'number'
                ? this._dragPointerOffsetX
                : fallbackOffsetX;
        const offsetY =
            typeof this._dragPointerOffsetY === 'number'
                ? this._dragPointerOffsetY
                : fallbackOffsetY;

        return [offsetX, offsetY];
    }

    _onClick(gesture, nPress, x, y, container) {
        if (this._topLayerDeselectSource) {
            GLib.source_remove(this._topLayerDeselectSource);
            this._topLayerDeselectSource = 0;
        }
        if (this._topLayerSelectSource) {
            GLib.source_remove(this._topLayerSelectSource);
            this._topLayerSelectSource = 0;
            this._topLayerPendingInstanceId = null;
        }
        this.restoreWidgetLayerFocus();
        const widget = this._findWidgetAt(x, y, container);
        let instanceId = widget?.widgetInstanceId;
        this.click = null;

        if (!widget) {
            this._selectedWidget = null;
            this._desktopManager.widgetManager.selectInstance(null);
            return;
        }

        if (this._isWidgetMoveButtonActor(widget)) {
            instanceId = this._selectedWidget;
            if (!instanceId)
                return;

            this.beginWidgetMove(instanceId, x, y);
            gesture.set_state(Gtk.EventSequenceState.CLAIMED);
            this.click = null;
            return;
        }

        if (this._isWidgetChromeActor(widget)) {
            this.click = null;
            return;
        }

        if (this._isWidgetDraggableChromeActor(widget))
            return;

        if (!instanceId)
            return;

        this._selectedWidget = instanceId;
        this._desktopManager.widgetManager.selectInstance(instanceId);

        if (this._isWidgetHostDraggableAt(instanceId, x, y)) {
            this.beginWidgetMove(instanceId, x, y);
            gesture.set_state(Gtk.EventSequenceState.CLAIMED);
            this.click = null;
            return;
        }

        this.click = [x, y];
    }

    _onClickRelease(gesture, _nPress, x, y) {
        if (!this.click) {
            this.click = null;
            return;
        }

        if (!this._selectedWidget)
            return;

        // Reliable for the normal widget-content path: if the press stayed
        // within click radius and did not become a drag, we hand the click
        // back to the child actor here. Chrome drag handles use their own
        // thresholded path and do not depend on this fallback.
        const [clickX, clickY] = this.click ?? [x, y];
        const dx = x - clickX;
        const dy = y - clickY;
        const dist = dx * dx + dy * dy;
        // Keep a small click radius so tiny pointer jitter does not turn a
        // normal widget click into a drag-like sequence.
        const radius = 4 * 4;
        const isClick = dist <= radius;
        this.click = null;

        if (!isClick)
            return;

        // At this point we’ve done all our selection work in _onClick.
        // For a real click, we now DENY the sequence
        // so that the underlying actor (HTML WebView or Gtk.Button add
        // widget) sees a normal click.
        gesture.set_state(Gtk.EventSequenceState.DENIED);
    }

    _isWidgetChromeActor(actor) {
        const name = actor.get_name?.();
        if (typeof name !== 'string')
            return false;

        return (
            name === 'ding-widget-prefs-button' ||
            name === 'ding-widget-pin-button' ||
            name === 'ding-widget-move-button' ||
            name === 'ding-widget-close-button'
        );
    }

    _isWidgetMoveButtonActor(actor) {
        return actor && actor.get_name() === 'ding-widget-move-button';
    }

    _isWidgetDraggableChromeActor(actor) {
        const name = actor?.get_name?.();
        return name === 'ding-widget-add-button' ||
            name === 'ding-widget-grid-toggle-button';
    }

    _isWidgetHostDraggableAt(instanceId, localX, localY) {
        if (!instanceId)
            return false;

        const inst = this._desktopManager.widgetManager.getInstance(instanceId);
        if (!inst || inst.kind !== 'html' || !inst.host)
            return false;

        if (typeof inst.host.isDraggable !== 'function')
            return false;

        const frame = this._desktopManager.widgetManager.getInstanceFrame(instanceId);
        if (!frame)
            return false;

        const widgetLocalX = localX - frame.x;
        const widgetLocalY = localY - frame.y;
        return inst.host.isDraggable(widgetLocalX, widgetLocalY);
    }

    _doDrawOnGrid(snapshot) {
        super._doDrawOnGrid(snapshot);
        this._doDrawGridRectangles(snapshot);
    }

    _doDrawGridRectangles(snapshot) {
        const enabled = this.widgetGridEnabled;
        if (enabled) {
            const width = this._drawArea.get_allocated_width();
            const height = this._drawArea.get_allocated_height();
            const gridColor = new Gdk.RGBA({red: 0.3, green: 0.3, blue: 0.3, alpha: 0.18});

            for (let x = 0; x < width; x += this._gridSize) {
                const rect = new Graphene.Rect();
                rect.init(x + 0.5, 0, 1, height);
                snapshot.append_color(gridColor, rect);
            }

            for (let y = 0; y < height; y += this._gridSize) {
                const rect = new Graphene.Rect();
                rect.init(0, y + 0.5, width, 1);
                snapshot.append_color(gridColor, rect);
            }
        }
    }

    _cleanupWidgetContainerControllers() {
        if (this._topLayerDeselectSource) {
            GLib.source_remove(this._topLayerDeselectSource);
            this._topLayerDeselectSource = 0;
        }
        if (this._topLayerSelectSource) {
            GLib.source_remove(this._topLayerSelectSource);
            this._topLayerSelectSource = 0;
        }
        this._topLayerPendingInstanceId = null;

        for (const {container, controller, signalIds} of
            this._widgetContainerControllers) {
            for (const signalId of signalIds)
                controller.disconnect(signalId);

            container.remove_controller(controller);
        }

        this._widgetContainerControllers = [];
    }
}

const DesktopRelayoutOverlay = GObject.registerClass(
class DesktopRelayoutOverlay extends Gtk.Widget {
    constructor(startingItems, originX, originY) {
        super({can_target: false, hexpand: true, vexpand: true});
        this._originX = originX;
        this._originY = originY;
        this._glideProgress = 0;
        this._itemsToDraw = startingItems;
        this._lastDrawnItems = startingItems;
        this._lastDrawnGlideProgress = 0;
    }

    setItemsToDraw(items) {
        this._itemsToDraw = items;
        this.queue_draw();
    }

    setGlideProgress(progress) {
        this._glideProgress = progress;
        this.queue_draw();
    }

    captureDrawnSnapshots(layer) {
        const snapshots = new Map();

        for (const item of this._lastDrawnItems[layer]) {
            const {id, node, from, to, aboveIcons} = item;
            const position = this._getItemPosition(
                from, to, this._lastDrawnGlideProgress
            );

            snapshots.set(id, {
                node, aboveIcons, bounds: {...from, ...position},
                glideProgress: this._lastDrawnGlideProgress,
            });
        }

        return snapshots;
    }

    _getItemPosition(from, to, progress) {
        if (progress === 0)
            return from;

        return {
            x: from.x + (to.x - from.x) * progress,
            y: from.y + (to.y - from.y) * progress,
        };
    }

    vfunc_snapshot(snapshot) {
        const {widgets, icons} = this._itemsToDraw;
        this._drawItems(snapshot, widgets.filter(item => !item.aboveIcons));
        this._drawItems(snapshot, icons);
        this._drawItems(snapshot, widgets.filter(item => item.aboveIcons));

        // Progress can advance before GTK draws the next frame.
        this._lastDrawnItems = this._itemsToDraw;
        this._lastDrawnGlideProgress = this._glideProgress;
    }

    _drawItems(snapshot, items) {
        for (const {node, from, to} of items) {
            const {x, y} = this._getItemPosition(
                from, to, this._glideProgress
            );

            const offset = new Graphene.Point({
                x: x - this._originX,
                y: y - this._originY,
            });

            snapshot.save();
            snapshot.translate(offset);
            snapshot.append_node(node);
            snapshot.restore();
        }
    }
});

class DesktopGrid extends WidgetGrid {
    constructor(params) {
        super(params);
        this._snapshotPic = new OffsetPicture();
        this._oldMargins = null;
        this._animationInProgress = false;
        this._freezeDesktop = false;
        this._tweenDelta = null;
        this._setupAnimations();
    }

    destroy() {
        this.finishRelayoutGlide();
        this._cancelPendingWindowRelayout();
        this._stopDesktopFade();
        super.destroy();
    }

    resizeWindow(options) {
        this._cancelPendingWindowRelayout();
        super.resizeWindow(options);
    }

    _setWidgetContainerLayer(onTop) {
        if (onTop !== this.isWidgetContainerOnTop())
            this.finishRelayoutGlide();

        super._setWidgetContainerLayer(onTop);
    }

    showStartingSnapshots(snapshots) {
        if (!this._content.overlay.get_mapped() || this.isWidgetContainerOnTop())
            return;

        const overlay = new DesktopRelayoutOverlay(
            {
                icons: this._selectGlideItems(snapshots.icons),
                widgets: this._selectGlideItems(snapshots.widgets),
            }, this._x, this._y
        );

        this._relayoutOverlay = overlay;
        this._content.actorLayer.setDrawingSuppressed(true);

        this.iconContainer.set_can_target(false);

        overlay.connect('unmap', () => {
            if (this._relayoutOverlay === overlay)
                this.finishRelayoutGlide();
        });
        this._content.overlay.add_overlay(overlay);
        this._content.overlay.set_clip_overlay(overlay, true);
    }

    prepareRelayoutOverlay(preparedItems) {
        const overlay = this._relayoutOverlay;

        if (!overlay)
            return;

        const items = {
            icons: this._selectGlideItems(preparedItems.icons),
            widgets: this._selectGlideItems(preparedItems.widgets),
        };

        const anyItemMoves = items.icons.some(({moves}) => moves) ||
            items.widgets.some(({moves}) => moves);

        if (!anyItemMoves || !overlay.get_mapped()) {
            this.finishRelayoutGlide();
            return;
        }

        overlay.setItemsToDraw(items);
    }

    get hasRelayoutOverlay() {
        return Boolean(this._relayoutOverlay);
    }

    _selectGlideItems(items) {
        return items.filter(({from, to = from}) => {
            // Include items whose movement area overlaps this monitor.
            // Bounds include the icon's size, not just its top-left position.
            // Coordinates are global logical units
            // GTK will apply the window's rendering scale when drawing
            // its part of the animation.

            // Left edge of the rectangle enclosing the item's movement.
            const pathLeft = Math.min(from.x, to.x);

            // Top edge of the rectangle enclosing the item's movement.
            const pathTop = Math.min(from.y, to.y);

            // Right edge, including the item's width.
            const pathRight = Math.max(from.x, to.x) +
                Math.max(from.width, to.width);

            // Bottom edge, including the item's height.
            const pathBottom = Math.max(from.y, to.y) +
                Math.max(from.height, to.height);

            // The movement rectangle overlaps the monitor on the x-axis.
            const overlapsHorizontally =
                pathLeft < this._x + this._windowWidth &&
                pathRight > this._x;

            // The movement rectangle overlaps the monitor on the y-axis.
            const overlapsVertically =
                pathTop < this._y + this._windowHeight &&
                pathBottom > this._y;

            return overlapsHorizontally && overlapsVertically;
        });
    }

    setRelayoutGlideProgress(progress) {
        this._relayoutOverlay?.setGlideProgress(progress);
    }

    createRelayoutGlideAnimation(onProgress) {
        return new Adw.TimedAnimation({
            widget: this._relayoutOverlay,
            value_from: 0,
            value_to: 1,
            duration: 350,
            easing: Adw.Easing.EASE_OUT_CUBIC,
            target: Adw.CallbackAnimationTarget.new(onProgress),
        });
    }

    prepareRelayoutGlide(transitions) {
        const icons = this._collectGlideItems(transitions.icons);
        const widgets = this._collectGlideItems(transitions.widgets);

        return icons && widgets ? {icons, widgets} : null;
    }

    _collectGlideItems(transitions) {
        const items = [];

        for (const {id, actor, desktop, from, to, node, moves} of transitions) {
            if (!actor.get_mapped())
                return null;

            // Newly visible items use their live image for the glide.
            const renderNode = node ?? this._captureRenderNode(actor, to);

            if (!renderNode)
                return null;

            const aboveIcons = actor.get_parent() === this.topWidgetContainer;
            items.push({
                id, desktop, node: renderNode, from, to, moves, aboveIcons,
            });
        }

        return items;
    }

    finishRelayoutGlide() {
        const overlay = this._relayoutOverlay;

        if (!overlay)
            return;

        this._relayoutOverlay = null;
        this._content.actorLayer.setDrawingSuppressed(false);
        this.iconContainer.set_can_target(!this.isWidgetContainerOnTop());
        this._clearOverlay(overlay);
    }

    finishWindowRelayoutAnimation() {
        if (!this._freezeDesktop)
            return;

        this._cancelPendingWindowRelayout();
        this._offsetAnim.pause();
        this._springAnimation.pause();
        this._displayLive();
    }

    fadeOutForMonitorChange() {
        return this._fadeDesktopOpacityTo(
            0, this.Enums.DESKTOP_FADE_OUT_DURATION_MS
        );
    }

    hideDesktopWhilePlacingItems() {
        // Icons need their first snapshot even while the desktop is hidden.
        this._content.actorLayer.setDrawingSuppressed(true);
    }

    fadeInDesktop() {
        this._content.actorLayer.opacity = 0;
        this._content.actorLayer.setDrawingSuppressed(false);
        this._fadeDesktopOpacityTo(1, this.Enums.DESKTOP_FADE_IN_DURATION_MS);
    }

    restoreLiveDesktop() {
        this._stopDesktopFade();
        this._content.actorLayer.opacity = 1;
        this._content.actorLayer.setDrawingSuppressed(false);
    }

    _stopDesktopFade() {
        this._desktopFade?.pause();
        this._desktopFade = null;
    }

    _fadeDesktopOpacityTo(opacity, duration) {
        this._stopDesktopFade();

        if (!this._content.overlay.get_mapped()) {
            this._content.actorLayer.opacity = opacity;
            return Promise.resolve();
        }

        const animation = new Adw.TimedAnimation({
            widget: this._content.overlay,
            value_from: this._content.actorLayer.opacity,
            value_to: opacity,
            duration,
            easing: Adw.Easing.EASE_IN_OUT_SINE,
            target: Adw.CallbackAnimationTarget.new(value => {
                this._content.actorLayer.opacity = value;
            }),
        });

        this._desktopFade = animation;
        return new Promise(resolve => {
            animation.connect('done', () => {
                if (this._desktopFade === animation)
                    this._desktopFade = null;
                resolve();
            });
            animation.play();
        });
    }

    captureStartingSnapshots() {
        this._desktopFade?.skip();
        const options = {includeRenderNodes: true};

        return {
            desktop: this,
            icons: this._captureIconSnapshots(options),
            widgets: this._captureEmbeddedWidgetSnapshots(options),
        };
    }

    async captureEndingPositions() {
        const noPositions = {
            desktop: this,
            icons: new Map(),
            widgets: new Map(),
        };

        const hasItems = this._fileItems.size > 0 ||
            this._getEmbeddedWidgetActors().size > 0;

        if (!hasItems)
            return noPositions;

        const snapshotReady = await this._drawArea.waitForNextSnapshot();

        if (!snapshotReady)
            return noPositions;

        const icons = this._captureIconSnapshots();
        const widgets = this._captureEmbeddedWidgetSnapshots();

        if (!icons || !widgets)
            return noPositions;

        return {desktop: this, icons, widgets};
    }

    _captureIconSnapshots({includeRenderNodes = false} = {}) {
        return this._captureLayerSnapshots(
            'icons', this._getIconActors(), includeRenderNodes
        );
    }

    _getIconActors() {
        const actors = new Map();

        if (!this._fileItems.size)
            return actors;

        const urisByActor = new Map(
            Array.from(this._fileItems.keys(), ({uri, container}) => [
                container, uri,
            ])
        );

        // Capture icons back to front in GTK child order. Raising a
        // free-position icon changes that order without changing _fileItems.
        for (let actor = this.iconContainer.get_first_child(); actor;
            actor = actor.get_next_sibling()) {
            const uri = urisByActor.get(actor);

            if (uri)
                actors.set(uri, actor);
        }

        return actors;
    }

    _captureEmbeddedWidgetSnapshots({includeRenderNodes = false} = {}) {
        return this._captureLayerSnapshots(
            'widgets', this._getEmbeddedWidgetActors(), includeRenderNodes
        );
    }

    _captureLayerSnapshots(layer, actorsById, includeRenderNodes) {
        const snapshots = new Map();

        // The starting capture reuses the overlay's last drawn positions.
        // Ending positions come from the live GTK allocation.
        const overlaySnapshots = includeRenderNodes
            ? this._relayoutOverlay?.captureDrawnSnapshots(layer)
            : null;

        for (const [id, actor] of actorsById) {
            if (overlaySnapshots?.has(id))
                continue;

            const snapshot = this._captureActorSnapshot(
                actor, includeRenderNodes
            );

            if (!snapshot) {
                // Every mapped actor needs a destination when both layers
                // are hidden. Fall back to the live layers if one is missing.
                if (!includeRenderNodes && actor.get_mapped())
                    return null;

                continue;
            }

            if (includeRenderNodes && layer === 'widgets') {
                snapshot.aboveIcons =
                    actor.get_parent() === this.topWidgetContainer;
            }

            snapshots.set(id, includeRenderNodes
                ? snapshot
                : {bounds: snapshot.bounds, actor});
        }

        // Keep the outgoing overlay entries in their last drawn order.
        if (overlaySnapshots) {
            for (const [id, snapshot] of overlaySnapshots)
                snapshots.set(id, snapshot);
        }

        return snapshots;
    }

    _getEmbeddedWidgetActors() {
        const actors = new Map();

        if (!this.Prefs.showDesktopWidgets || this.isWidgetContainerOnTop())
            return actors;

        // Walk GTK children back to front to preserve widget stacking.
        for (const container of [
            this.widgetContainer,
            this.topWidgetContainer,
        ]) {
            for (let actor = container.get_first_child(); actor;
                actor = actor.get_next_sibling()) {
                if (actor.widgetInstanceId && actor.get_name() === 'ding-widget')
                    actors.set(actor.widgetInstanceId, actor);
            }
        }

        return actors;
    }

    _captureActorSnapshot(actor, includeRenderNodes) {
        if (!actor.get_mapped())
            return null;

        const [found, rectangle] = actor.compute_bounds(this._content.overlay);

        if (!found || rectangle.get_width() <= 0 ||
            rectangle.get_height() <= 0)
            return null;

        const bounds = {
            x: rectangle.get_x() + this._x,
            y: rectangle.get_y() + this._y,
            width: rectangle.get_width(),
            height: rectangle.get_height(),
        };

        const node = includeRenderNodes
            ? this._captureRenderNode(actor, bounds)
            : null;

        if (includeRenderNodes && !node)
            return null;

        return {bounds, node};
    }

    _captureWidgetImage(widget) {
        const paintable = Gtk.WidgetPaintable.new(widget);
        const image = paintable.get_current_image();

        paintable.set_widget(null);
        return image;
    }

    _captureRenderNode(actor, bounds) {
        const image = this._captureWidgetImage(actor);
        const snapshot = new Gtk.Snapshot();

        image.snapshot(snapshot, bounds.width, bounds.height);
        return snapshot.to_node();
    }

    _setupAnimations() {
        this._setupSpringAnimation();
        this._setupOffsetAnimation();
    }

    _captureSnapshotPaintable(widget) {
        return new Promise(resolve => {
            const capture = () => {
                const width = widget.get_width();
                const height = widget.get_height();
                if (width <= 0 || height <= 0)
                    return null;

                const size = new Graphene.Size({width, height});
                const snap = Gtk.Snapshot.new();
                widget.vfunc_snapshot(snap);
                return snap.to_paintable(size);
            };

            const retry = () => {
                try {
                    const paintable = capture();
                    if (paintable) {
                        resolve(paintable);
                        return GLib.SOURCE_REMOVE;
                    }
                } catch (e) {
                    logError(e);
                    resolve(this._captureWidgetImage(widget));
                    return GLib.SOURCE_REMOVE;
                }

                return GLib.SOURCE_CONTINUE;
            };

            if (retry() === GLib.SOURCE_REMOVE)
                return;

            GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, retry);
        });
    }

    async displaySnapshot() {
        this._desktopFade?.skip();
        if (this._freezeDesktop || !this._content.overlay.get_mapped())
            return;

        const snapshot = await this._captureSnapshotPaintable(
            this._content.actorLayer
        );

        this._freezeDesktop = true;
        this._resetSnapshotTransform();
        this._snapshotPic.set_paintable(snapshot);

        this._oldMargins = this._getCurrentMargins();
        this._snapshotDesktopDescription = this._desktopDescription;

        this._content.overlay.add_overlay(this._snapshotPic);

        this._snapshotPic.opacity = 1;
        this._content.overlay.queue_draw();
        // Newly built icons still need their first GTK snapshot to settle.
        this._content.actorLayer.setDrawingSuppressed(true);
    }

    _getCurrentMargins() {
        const margin = {
            left: this._marginLeft ?? 0,
            top:  this._marginTop  ?? 0,
            right: this._marginRight ?? 0,
            bottom: this._marginBottom ?? 0,
        };
        const contentRectangle = this._computeContentRectangle(margin);
        margin.contentRectangle = contentRectangle;
        return margin;
    }

    _computeContentRectangle(margins) {
        const contentRectangle = new Gdk.Rectangle({
            x: margins.left,
            y: margins.top,
            width: this._windowWidth - margins.left - margins.right,
            height: this._windowHeight - margins.top - margins.bottom,
        });
        return contentRectangle;
    }

    _setSnapshotOffset(dx, dy) {
        this._snapshotPic.tx = Math.round(dx);
        this._snapshotPic.ty = Math.round(dy);
    }

    _setSnapshotScale(scale, pivotx, pivoty) {
        this._snapshotPic.scale = Number(scale);
        this._snapshotPic.pivot_x = Math.round(pivotx);
        this._snapshotPic.pivot_y = Math.round(pivoty);
    }

    _resetSnapshotTransform() {
        this._setSnapshotOffset(0, 0);
        this._setSnapshotScale(1.0, 0, 0);
    }

    _clearOverlay(widget) {
        if (widget?.get_parent() === this._content.overlay)
            this._content.overlay.remove_overlay(widget);
    }

    _displayLive() {
        this._content.actorLayer.opacity = 1.0;
        this._content.actorLayer.setDrawingSuppressed(false);
        this._snapshotPic.opacity = 0;
        this._resetSnapshotTransform();
        this._clearOverlay(this._snapshotPic);
        this._snapshotPic.set_paintable(null);
        this._animationInProgress = false;
        this._freezeDesktop = false;
        this._snapshotDesktopDescription = null;
    }

    _computeTweenDelta(Old, New) {
        const sameShape =
            Old.contentRectangle.width === New.contentRectangle.width &&
            Old.contentRectangle.height === New.contentRectangle.height;

        if (sameShape) {
            // If the content rectangles are the same shape, we can just tween
            // the top left corner of the content rectangle as the anchor
            // for pixel perfect alignment of the content rectangle.
            const dx = Old.left - New.left;
            const dy = Old.top - New.top;
            const pivotx = Old.contentRectangle.x;
            const pivoty = Old.contentRectangle.y;

            return {sameShape, dx, dy, pivotx, pivoty};
        }

        // If either axis changes size, tween the center to account for the
        // change in the content rectangle's dimensions.
        const ocx = Old.contentRectangle.x + Old.contentRectangle.width  / 2;
        const ocy = Old.contentRectangle.y + Old.contentRectangle.height / 2;
        const ncx = New.contentRectangle.x + New.contentRectangle.width  / 2;
        const ncy = New.contentRectangle.y + New.contentRectangle.height / 2;
        const dx = ocx - ncx;
        const dy = ocy - ncy;
        const pivotx = ncx;
        const pivoty = ncy;

        return {sameShape, dx, dy, pivotx, pivoty};
    }

    requestAnimatedRelayout(iconSizeChanged = false) {
        if (!this._freezeDesktop)
            return;

        this._cancelPendingWindowRelayout();

        // Allow a mode switch to finish before the bounce. Other relayouts
        // keep the short wait that coalesces requests in the same burst.
        const resolutionChange = !iconSizeChanged && this.animationsEnabled &&
            this._snapshotResolutionChanged();

        const delay = resolutionChange
            ? this.Enums.DESKTOP_RESOLUTION_BOUNCE_DELAY_MS : 100;

        const targetMargins = this._getCurrentMargins();

        this._relayoutCoalesceSource = GLib.timeout_add(
            GLib.PRIORITY_DEFAULT, delay, () => {
                this._relayoutCoalesceSource = 0;
                this._playReprofileTransition(targetMargins, iconSizeChanged);
                return GLib.SOURCE_REMOVE;
            }
        );
    }

    _cancelPendingWindowRelayout() {
        if (this._relayoutCoalesceSource) {
            GLib.source_remove(this._relayoutCoalesceSource);
            this._relayoutCoalesceSource = 0;
        }
    }

    _snapshotResolutionChanged() {
        const previous = this._snapshotDesktopDescription;
        const current = this._desktopDescription;

        return previous && previous.zoom === current.zoom &&
            previous.scaleFactor === current.scaleFactor &&
            (previous.width !== current.width ||
                previous.height !== current.height);
    }

    _setupSpringAnimation() {
        const softness = this.Enums.DESKTOP_BOUNCE_SOFTNESS;

        // Below 1, the spring overshoots before settling.
        const dampingRatio = 0.70;
        // Higher stiffness pulls the snapshot back to normal scale faster.
        const stiffness = 250 + Math.round((1 - softness) * 350);
        // Higher mass adds inertia and slows the bounce.
        const mass = 1.0;

        const springParams =
            Adw.SpringParams.new(dampingRatio, mass, stiffness);

        const springTarget = Adw.CallbackAnimationTarget.new(v => {
            const s = Number(v); // animates around 1.0 due to initial_velocity

            this._setSnapshotScale(
                s, this._tweenDelta.pivotx, this._tweenDelta.pivoty
            );
        });

        this._springAnimation = new Adw.SpringAnimation({
            widget: this._content.overlay,
            value_from: 1.0,
            value_to:   1.0,
            spring_params: springParams,
            initial_velocity: -2.4, // Negative velocity makes it dip first.
            epsilon: 0.001,
            clamp: false,
            target: springTarget,
        });
    }

    _setupOffsetAnimation() {
        const target = Adw.CallbackAnimationTarget.new(value => {
            const t = Number(value); // 0.0 to 1.0

            this._setSnapshotOffset(
                -this._tweenDelta.dx * t, -this._tweenDelta.dy * t
            );

            // Fade in the live layers as the old snapshot fades out.
            this._snapshotPic.opacity = 1 - t;
            this._content.actorLayer.opacity = t;
        });

        this._offsetAnim = new Adw.TimedAnimation({
            widget: this._content.overlay,
            value_from: 0.0,
            value_to: 1.0,
            duration: this.Enums.DESKTOP_BOUNCE_DURATION_MS,
            easing: Adw.Easing.EASE_IN_OUT_SINE,
            target,
        });

        this._offsetAnim.connect('done', () => {
            // Stop the spring before restoring the scene at its normal scale.
            this._springAnimation.pause();
            this._displayLive();
        });
    }

    _playReprofileTransition(targetMargins, iconSizeChanged) {
        if (!this.animationsEnabled || !this._freezeDesktop) {
            this._displayLive();
            return;
        }

        if (this._animationInProgress) {
            this._offsetAnim.pause();
            this._springAnimation.pause();
        }

        this._animationInProgress = true;
        const tween = this._computeTweenDelta(this._oldMargins, targetMargins);
        this._tweenDelta = tween;

        const moves = tween.dx !== 0 || tween.dy !== 0;
        const playsSpring = iconSizeChanged || !tween.sameShape;

        if (!moves && !playsSpring) {
            // No visible change, so just end the animation
            this._displayLive();
            return;
        }

        if (iconSizeChanged && tween.sameShape) {
            const {x, y, width, height} = targetMargins.contentRectangle;

            tween.pivotx = x + width / 2;
            tween.pivoty = y + height / 2;
        }

        this._content.actorLayer.opacity = 0;
        this._content.actorLayer.setDrawingSuppressed(false);

        // Initialize transform for the OLD snapshot we are animating
        // - translation starts at the old position
        // - scale is 1.0 (no depth change yet)
        // - pivot is the center for size changes, otherwise the top left
        this._setSnapshotOffset(0, 0);
        this._setSnapshotScale(1.0, tween.pivotx, tween.pivoty);

        if (playsSpring)
            this._springAnimation.play();
        this._offsetAnim.play();
    }

    get animationsEnabled() {
        return this.Prefs.globalAnimations;
    }
}
