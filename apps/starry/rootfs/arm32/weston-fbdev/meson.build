if not get_option('backend-fbdev')
	subdir_done()
endif
config_h.set('BUILD_FBDEV_COMPOSITOR', '1')
plugin_fbdev = shared_library(
	'fbdev-backend',
	['fbdev.c', presentation_time_server_protocol_h],
	include_directories: common_inc,
	dependencies: [dep_libweston_private, dep_libdrm_headers],
	name_prefix: '',
	install: true,
	install_dir: dir_module_libweston,
)
env_modmap += 'fbdev-backend.so=@0@;'.format(plugin_fbdev.full_path())
