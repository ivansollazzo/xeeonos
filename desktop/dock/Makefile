# Basic Makefile (Dash to Dock's): `make _build` is what install.sh runs;
# `make mergepo` updates the translations from the code.

BASE_MODULES = extension.js \
               metadata.json \
               COPYING \
               $(NULL)

EXTRA_MODULES = \
                dash.js \
                docking.js \
                appIcons.js \
                appIconsDecorator.js \
                appIconIndicators.js \
                dockStruts.js \
                fileManager1API.js \
                imports.js \
                launcherAPI.js \
                locations.js \
                locationsWorker.js \
                notificationsMonitor.js \
                windowPreview.js \
                intellihide.js \
                theming.js \
                utils.js \
                dbusmenuUtils.js \
                desktopIconsIntegration.js \
                $(NULL)

MSGSRC = $(wildcard po/*.po)

# install.sh passes VERSION (the version in metadata.json); without it the
# current commit is written into the metadata.
ifndef VERSION
	VERSION = $(shell git rev-parse HEAD)
endif

all: extension

clean:
	rm -f ./schemas/gschemas.compiled
	rm -f stylesheet.css
	rm -rf _build

extension: ./schemas/gschemas.compiled ./stylesheet.css $(MSGSRC:.po=.mo)

./schemas/gschemas.compiled: ./schemas/org.gnome.shell.extensions.xeeonos-dock.gschema.xml
	glib-compile-schemas ./schemas/

potfile: ./po/xeeonos-dock.pot

mergepo: potfile
	for l in $(MSGSRC); do \
		msgmerge -U $$l ./po/xeeonos-dock.pot; \
	done;

POTFILES_IN = po/POTFILES.in
POTFILES = $(shell cat $(POTFILES_IN))

./po/xeeonos-dock.pot: $(POTFILES_IN) $(POTFILES)
	xgettext --keyword=__ --keyword=N__:1,2 --add-comments='TRANSLATORS:' -o po/xeeonos-dock.pot --package-name "XeeonOS Dock" --from-code=utf-8 --files-from=$<

./po/%.mo: ./po/%.po
	msgfmt -c $< -o $@

./stylesheet.css: ./_stylesheet.scss
ifeq ($(SASS), ruby)
	sass --sourcemap=none --no-cache --scss _stylesheet.scss stylesheet.css
else ifeq ($(SASS), dart)
	sass --no-source-map _stylesheet.scss stylesheet.css
else ifeq ($(SASS), sassc)
	sassc --omit-map-comment _stylesheet.scss stylesheet.css
else
	sassc --omit-map-comment _stylesheet.scss stylesheet.css
endif

_build: all
	-rm -fR ./_build
	mkdir -p _build
	cp $(BASE_MODULES) $(EXTRA_MODULES) _build
	cp -a dependencies _build
	cp stylesheet.css _build
	mkdir -p _build/schemas
	cp schemas/*.gschema.xml _build/schemas/
	mkdir -p _build/locale
	for l in $(MSGSRC:.po=.mo) ; do \
		lf=_build/locale/`basename $$l .mo`; \
		mkdir -p $$lf; \
		mkdir -p $$lf/LC_MESSAGES; \
		cp $$l $$lf/LC_MESSAGES/xeeonos-dock.mo; \
	done;
	sed -i 's/"version": -1/"version": "$(VERSION)"/'  _build/metadata.json;
