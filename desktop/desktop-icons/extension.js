import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {DingManager} from './dingManager.js';
import {VisibleArea} from './visibleArea.js';

// XeeonOS: the switch "Desktop icons" of Settings (key show-icons) starts and
// stops the icons while the extension stays enabled; when it is off nothing
// runs, not even the desktop program.
// The usable area (the margins that XeeonOS Dock and other extensions send,
// see visibleArea.js) is one object for the whole life of the extension:
// the dock sends its margins only when an extension is enabled, so a new
// object at every start of the icons would forget them.
export default class DesktopIconsExtension extends Extension {
    constructor(metadata) {
        super(metadata);
        this.dingManager = null;
        this.DesktopIconsUsableArea = null;
        this._settings = null;
        this._showId = 0;
    }

    enable() {
        this.DesktopIconsUsableArea = new VisibleArea();
        this._settings = this.getSettings();
        this._showId = this._settings.connect('changed::show-icons',
            () => this._sync());
        this._sync();
    }

    _sync() {
        if (this._settings.get_boolean('show-icons')) {
            if (!this.dingManager) {
                this.dingManager = new DingManager(this);
                this.dingManager.DesktopIconsUsableArea =
                    this.DesktopIconsUsableArea;
                this.dingManager.visibleArea = this.DesktopIconsUsableArea;
            }
            this.dingManager.enable();
        } else {
            this._stop();
        }
    }

    _stop() {
        this.dingManager?.disable();
        this.dingManager = null;
    }

    // This extension uses the 'unlock-dialog' session mode so it keeps the
    // desktop process alive while the screen is locked. disable() is the real
    // extension shutdown path and must explicitly tear everything down.
    disable() {
        if (this._showId)
            this._settings.disconnect(this._showId);
        this._showId = 0;
        this._settings = null;
        this._stop();
        this.DesktopIconsUsableArea = null;
    }
}
