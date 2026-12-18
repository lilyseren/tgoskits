
static int
fbdev_backend_output_configure(struct weston_output *output)
{
	struct wet_compositor *wet = to_wet_compositor(output->compositor);
	struct weston_config_section *section;
	char *transform = NULL;
	uint32_t parsed_transform = WL_OUTPUT_TRANSFORM_NORMAL;
	int scale = 1;
	section = weston_config_get_section(wet->config, "output", "name", output->name);
	weston_config_section_get_int(section, "scale", &scale, 1);
	if (scale != 1) {
		weston_log("fbdev supports only the fixed framebuffer at scale 1\n");
		return -1;
	}
	weston_config_section_get_string(section, "transform", &transform, "normal");
	if (weston_parse_transform(transform, &parsed_transform) < 0) {
		free(transform); return -1;
	}
	free(transform);
	weston_output_set_scale(output, 1);
	weston_output_set_transform(output, parsed_transform);
	if (wet_output_set_eotf_mode(output, section, wet->use_color_manager) < 0 ||
	    wet_output_set_colorimetry_mode(output, section, wet->use_color_manager) < 0)
		return -1;
	return 0;
}
static int
load_fbdev_backend(struct weston_compositor *compositor, int *argc, char **argv,
		   struct weston_config *wc, enum weston_renderer_type renderer)
{
	struct weston_fbdev_backend_config config = {{0}};
	struct wet_backend *backend;
	char *device = NULL;
	const struct weston_option options[] = {
		{ WESTON_OPTION_STRING, "device", 0, &device },
	};
	(void)wc;
	parse_options(options, ARRAY_LENGTH(options), argc, argv);
	if (renderer != WESTON_RENDERER_AUTO && renderer != WESTON_RENDERER_PIXMAN) {
		weston_log("fbdev requires the Pixman renderer\n");
		free(device); return -1;
	}
	config.base.struct_version = WESTON_FBDEV_BACKEND_CONFIG_VERSION;
	config.base.struct_size = sizeof(config);
	config.renderer = WESTON_RENDERER_PIXMAN;
	config.device = device;
	backend = wet_compositor_load_backend(compositor, WESTON_BACKEND_FBDEV,
		&config.base, simple_heads_changed, fbdev_backend_output_configure);
	free(device);
	return backend ? 0 : -1;
}

