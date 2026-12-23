/* XeeonOS Desktop Icons
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, version 3 of the License.
 *
 * XeeonOS removed the desktop widgets of Gtk4 DING (the widget engine,
 * WebKit hosts and pinned widget windows). The layout code still treats
 * widgets as a second layer next to the icons; this object stands in for
 * the old WidgetManager and keeps that layer empty, so the layout code
 * runs unchanged with icons only.
 */

export class NoWidgets {
    startWidgetDisplay() {
        return Promise.resolve();
    }

    stopWidgetDisplay() {}

    applyLayoutChange() {
        return Promise.resolve();
    }

    loadState() {
        return Promise.resolve();
    }

    clearFromGrids() {}

    exportPlacements() {
        return {};
    }

    restorePlacements() {}

    resolveSurfaceWindowFromActiveWindow(window = null) {
        return window;
    }

    getInstance() {
        return null;
    }

    getInstanceFrame() {
        return null;
    }

    setInstanceFrame() {}

    getSelectedInstanceId() {
        return null;
    }

    selectInstance() {}

    clearSelectedInstance() {}

    hideSelectionChromeDuringDrag() {}

    updateSelectionChromePositionFor() {}

    handleWidgetContainerLayerChange() {}

    refreshPinnedWindowStacking() {}

    onThemeChanged() {}

    onAnimationChanged() {}
}
