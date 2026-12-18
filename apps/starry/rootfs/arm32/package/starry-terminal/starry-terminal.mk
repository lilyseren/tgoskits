STARRY_TERMINAL_VERSION = 1
STARRY_TERMINAL_SITE = $(BR2_EXTERNAL_STARRY_ARM32_PATH)/../../qemu/armv6k-musl
STARRY_TERMINAL_SITE_METHOD = local
STARRY_TERMINAL_LICENSE = Apache-2.0, Bitstream-Vera
STARRY_TERMINAL_LICENSE_FILES = LICENSE keyboard-font-LICENSE.txt

define STARRY_TERMINAL_COPY_LICENSE
	cp $(BR2_EXTERNAL_STARRY_ARM32_PATH)/../../../../LICENSE $(@D)/LICENSE
endef
STARRY_TERMINAL_POST_RSYNC_HOOKS += STARRY_TERMINAL_COPY_LICENSE

define STARRY_TERMINAL_BUILD_CMDS
	$(TARGET_CC) $(TARGET_CFLAGS) -O2 -Wall -Wextra -Werror \
		$(@D)/terminal.c -o $(@D)/starry-terminal $(TARGET_LDFLAGS)
endef

define STARRY_TERMINAL_INSTALL_TARGET_CMDS
	$(INSTALL) -D -m 0755 $(@D)/starry-terminal $(TARGET_DIR)/usr/bin/starry-terminal
	ln -sf usr/bin/starry-terminal $(TARGET_DIR)/init
endef

$(eval $(generic-package))
