import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {DingManager} from './dingManager.js';

// XeeonOS: the switch "Desktop icons" of Settings (key show-icons) starts and
// stops the icons while the extension stays enabled; when it is off nothing
// runs, not even the desktop program.
export default class DesktopIconsExtension extends Extension {
    constructor(metadata) {
        super(metadata);
        this.dingManager = null;
        this.DesktopIconsUsableArea = null;
        this._settings = null;
        this._showId = 0;
    }

    enable() {
        this._settings = this.getSettings();
        this._showId = this._settings.connect('changed::show-icons',
            () => this._sync());
        this._sync();
    }

    _sync() {
        if (this._settings.get_boolean('show-icons')) {
            if (!this.dingManager)
                this.dingManager = new DingManager(this);
            this.dingManager.enable();
            this.DesktopIconsUsableArea =
                this.dingManager.DesktopIconsUsableArea;
        } else {
            this._stop();
        }
    }

    _stop() {
        this.dingManager?.disable();
        this.dingManager = null;
        this.DesktopIconsUsableArea = null;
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
    }
}
