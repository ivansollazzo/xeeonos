# The XeeonOS pages (desktop/gnome-control-center/README.md): one static
# library with the pages that our patches add to GNOME's panels, and the
# Dock panel, a panel of its own (sidebar row "Dock").
panels_list += 'dock'
panels_list += 'overview'

install_data(
  'gnome-dock-panel.desktop',
  'gnome-overview-panel.desktop',
  install_dir: control_center_desktopdir
)

sources = files(
  'cc-dock-panel.c',
  'cc-overview-panel.c',
  'xe-extensions.c',
  'xe-glass.c',
  'xe-hooks.c',
  'xe-maintenance.c',
  'xe-security.c',
  'xe-updates.c',
  'xe-util.c',
)

panels_libs += static_library(
  cappletname,
  sources: sources,
  include_directories: [ top_inc, shell_inc, common_inc ],
  dependencies: common_deps + [ json_glib_dep ],
  c_args: cflags
)
