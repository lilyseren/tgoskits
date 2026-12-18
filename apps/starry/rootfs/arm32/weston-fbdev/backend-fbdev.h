#ifndef WESTON_BACKEND_FBDEV_H
#define WESTON_BACKEND_FBDEV_H
#include <libweston/libweston.h>
#define WESTON_FBDEV_BACKEND_CONFIG_VERSION 1
struct weston_fbdev_backend_config {
	struct weston_backend_config base;
	enum weston_renderer_type renderer;
	const char *device;
};
#endif
