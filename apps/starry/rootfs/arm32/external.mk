include $(sort $(wildcard $(BR2_EXTERNAL_STARRY_ARM32_PATH)/package/*/*.mk))

# glibc 2.44's recursive install can concurrently rewrite linkobj/libc_pic.a.
# Keep compilation parallel, but serialize installation of the staging libc.
GLIBC_INSTALL_STAGING_OPTS += -j1

# Reintroduce only the userspace framebuffer backend, retaining Weston 16 core.
WESTON_CONF_OPTS += -Dbackend-fbdev=true
define STARRY_WESTON_FBDEV_INTEGRATE
	python3 $(BR2_EXTERNAL_STARRY_ARM32_PATH)/weston-fbdev/integrate.py $(@D)
endef
WESTON_POST_PATCH_HOOKS += STARRY_WESTON_FBDEV_INTEGRATE
