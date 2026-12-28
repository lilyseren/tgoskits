/*
 * Copyright © 2010-2011 Benjamin Franzke
 * Copyright © 2012 Intel Corporation
 * Copyright © 2013 Jason Ekstrand
 * Copyright 2022 Collabora, Ltd.
 *
 * Permission is hereby granted, free of charge, to any person obtaining
 * a copy of this software and associated documentation files (the
 * "Software"), to deal in the Software without restriction, including
 * without limitation the rights to use, copy, modify, merge, publish,
 * distribute, sublicense, and/or sell copies of the Software, and to
 * permit persons to whom the Software is furnished to do so, subject to
 * the following conditions:
 *
 * The above copyright notice and this permission notice (including the
 * next paragraph) shall be included in all copies or substantial
 * portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
 * EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
 * MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
 * NONINFRINGEMENT.  IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS
 * BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN
 * ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
 * CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

/* Uses libweston's existing Pixman output lifecycle. */
#include "config.h"
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <linux/fb.h>
#include <linux/input-event-codes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/mman.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>
#include <libweston/libweston.h>
#include <libweston/backend-fbdev.h>
#include "backend.h"
#include "libweston-internal.h"
#include "pixman-renderer.h"
#include "pixel-formats.h"
#include "shared/helpers.h"
#include "shared/weston-drm-fourcc.h"
#include "presentation-time-server-protocol.h"
struct fbdev_backend {
	struct weston_backend base;
	struct weston_compositor *compositor;
	struct weston_head head;
	struct weston_seat seat;
	struct wl_event_source *input, *escape_timer;
	struct weston_binding *quit_binding;
	struct termios saved_termios;
	int tty_fd, fd, pointer_fd;
    struct wl_event_source *pointer_source;
    unsigned pointer_buttons;
    bool pointer_bound, motion_seen;
    unsigned button_transitions;
	bool seat_ready, keyboard_ready, tty_ready, head_ready;
	void *pixels;
	size_t size;
	struct fb_var_screeninfo var;
	struct fb_fix_screeninfo fix;
	const struct pixel_format_info *format;
	unsigned char escape[32];
	size_t escape_len;
};
struct fbdev_output {
	struct weston_output base;
	struct fbdev_backend *backend;
	struct weston_mode mode;
	struct wl_event_source *timer;
	weston_renderbuffer_t renderbuffer;
};
static void fbdev_shutdown(struct weston_backend *base)
{
	struct fbdev_backend *b=container_of(base,struct fbdev_backend,base);
	/* Core frees all bindings before backend destroy; release our reference first. */
	if (b->quit_binding) { weston_binding_destroy(b->quit_binding); b->quit_binding=NULL; }
}
static void fbdev_destroy(struct weston_backend *base);
static struct fbdev_output *to_output(struct weston_output *base)
{
	return container_of(base, struct fbdev_output, base);
}
static void key_event(struct fbdev_backend *b, unsigned code, bool down)
{
	struct weston_key_event event = {
		.base.seat = &b->seat, .key = code,
		.key_state = down ? WL_KEYBOARD_KEY_STATE_PRESSED : WL_KEYBOARD_KEY_STATE_RELEASED,
		.key_update_state = STATE_UPDATE_AUTOMATIC,
	};
	if (clock_gettime(CLOCK_MONOTONIC, &event.base.ts) == 0) notify_key(&event);
}
static void send_key(struct fbdev_backend *b, unsigned code, bool shift, bool ctrl, bool alt)
{
	if (shift) key_event(b, KEY_LEFTSHIFT, true);
	if (ctrl) key_event(b, KEY_LEFTCTRL, true);
	if (alt) key_event(b, KEY_LEFTALT, true);
	key_event(b, code, true); key_event(b, code, false);
	if (alt) key_event(b, KEY_LEFTALT, false);
	if (ctrl) key_event(b, KEY_LEFTCTRL, false);
	if (shift) key_event(b, KEY_LEFTSHIFT, false);
}
static void send_ascii(struct fbdev_backend *b, unsigned char c, bool alt)
{
	static const unsigned letters[] = {
		KEY_A,KEY_B,KEY_C,KEY_D,KEY_E,KEY_F,KEY_G,KEY_H,KEY_I,KEY_J,KEY_K,KEY_L,KEY_M,
		KEY_N,KEY_O,KEY_P,KEY_Q,KEY_R,KEY_S,KEY_T,KEY_U,KEY_V,KEY_W,KEY_X,KEY_Y,KEY_Z
	};
	static const char plain[] = "1234567890-=[]\\;',./\x60";
	static const char upper[] = "!@#$%^&*()_+{}|:\"<>?~";
	static const unsigned codes[] = {
		KEY_1,KEY_2,KEY_3,KEY_4,KEY_5,KEY_6,KEY_7,KEY_8,KEY_9,KEY_0,KEY_MINUS,KEY_EQUAL,
		KEY_LEFTBRACE,KEY_RIGHTBRACE,KEY_BACKSLASH,KEY_SEMICOLON,KEY_APOSTROPHE,
		KEY_COMMA,KEY_DOT,KEY_SLASH,KEY_GRAVE
	};
	unsigned code = 0;
	if (c == '\r' || c == '\n') code = KEY_ENTER;
	else if (c == '\t') code = KEY_TAB;
	else if (c == 8 || c == 127) code = KEY_BACKSPACE;
	else if (c == 27) code = KEY_ESC;
	else if (c == ' ') code = KEY_SPACE;
	if (code) { send_key(b, code, false, false, alt); return; }
	if (c >= 'a' && c <= 'z') { send_key(b, letters[c-'a'], false, false, alt); return; }
	if (c >= 'A' && c <= 'Z') { send_key(b, letters[c-'A'], true, false, alt); return; }
	if (c >= 1 && c <= 26) { send_key(b, letters[c-1], false, true, alt); return; }
	for (size_t i = 0; i < ARRAY_LENGTH(codes); i++)
		if (c == (unsigned char)plain[i] || c == (unsigned char)upper[i]) {
			send_key(b, codes[i], c == (unsigned char)upper[i], false, alt); return;
		}
}
static int escape_timeout(void *data)
{
	struct fbdev_backend *b = data;
	for (size_t i = 0; i < b->escape_len; i++) send_ascii(b, b->escape[i], false);
	b->escape_len = 0; return 0;
}
static void input_byte(struct fbdev_backend *b, unsigned char c)
{
	if (!b->escape_len) {
		if (c != 27) { send_ascii(b, c, false); return; }
		b->escape[b->escape_len++] = c;
		wl_event_source_timer_update(b->escape_timer, 40); return;
	}
	if (b->escape_len == 1 && c != '[' && c != 'O') {
		b->escape_len = 0; wl_event_source_timer_update(b->escape_timer, 0);
		send_ascii(b, c, true); return;
	}
	if (b->escape_len >= sizeof(b->escape)-1) escape_timeout(b);
	if (!b->escape_len) { input_byte(b, c); return; }
	b->escape[b->escape_len++] = c;
	if (b->escape_len < 3 || c < 0x40 || c > 0x7e) return;
	unsigned code = 0;
	switch (c) {
	case 'A': code=KEY_UP; break; case 'B': code=KEY_DOWN; break;
	case 'C': code=KEY_RIGHT; break; case 'D': code=KEY_LEFT; break;
	case 'H': code=KEY_HOME; break; case 'F': code=KEY_END; break;
	case 'P': code=KEY_F1; break; case 'Q': code=KEY_F2; break;
	case 'R': code=KEY_F3; break; case 'S': code=KEY_F4; break;
	case '~': {
		b->escape[b->escape_len-1] = 0;
		int number=atoi((char *)&b->escape[2]);
		static const unsigned fn_codes[]={KEY_F5,KEY_F6,KEY_F7,KEY_F8,KEY_F9,KEY_F10,KEY_F11,KEY_F12};
		static const int fn_numbers[]={15,17,18,19,20,21,23,24};
		switch (number) {
		case 1: case 7: code=KEY_HOME; break; case 2: code=KEY_INSERT; break;
		case 3: code=KEY_DELETE; break; case 4: case 8: code=KEY_END; break;
		case 5: code=KEY_PAGEUP; break; case 6: code=KEY_PAGEDOWN; break;
		default: for (size_t i=0;i<ARRAY_LENGTH(fn_codes);i++)
			if (number==fn_numbers[i]) code=fn_codes[i];
		}
		b->escape[b->escape_len-1]='~'; break;
	}
	default: break;
	}
	if (code) {
		b->escape_len=0; wl_event_source_timer_update(b->escape_timer,0);
		send_key(b,code,false,false,false);
	} else escape_timeout(b);
}
static int stdin_event(int fd, uint32_t mask, void *data)
{
	struct fbdev_backend *b=data;
	if (mask & (WL_EVENT_HANGUP|WL_EVENT_ERROR)) {
		wl_display_terminate(b->compositor->wl_display); return 0;
	}
	unsigned char buffer[128]; ssize_t n=read(fd,buffer,sizeof(buffer));
	if (n==0 || (n<0 && errno!=EAGAIN && errno!=EINTR))
		wl_display_terminate(b->compositor->wl_display);
	for (ssize_t i=0;i<n;i++) input_byte(b,buffer[i]);
	return 0;
}
static void quit_desktop(struct weston_keyboard *keyboard, const struct timespec *time,
			 uint32_t key, void *data)
{
	struct fbdev_backend *b=data;
	(void)keyboard; (void)time; (void)key;
	wl_display_terminate(b->compositor->wl_display);
}
static const struct sockaddr_un pointer_address = {
    .sun_family = AF_UNIX, .sun_path = "/tmp/weston-runtime/pointer"
};

static int pointer_event(int fd, uint32_t mask, void *data)
{
    struct fbdev_backend *b = data;
    (void)mask;
    for (unsigned i = 0; i < 16; ++i) {
        uint8_t packet[5];
        ssize_t n = read(fd, packet, sizeof packet);
        if (n < 0) break;
        if (n != 4 || packet[0] != 1 || packet[3] > 3) continue;
        struct timespec ts;
        if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) continue;
        if (packet[1] || packet[2]) {
            struct weston_coord d = weston_coord((int8_t)packet[1], (int8_t)packet[2]);
            struct weston_pointer_motion_event ev;
            weston_pointer_motion_event_init(&ev, &ts, &b->seat,
                WESTON_POINTER_MOTION_REL | WESTON_POINTER_MOTION_REL_UNACCEL,
                NULL, &d, &d);
            notify_motion(&ev);
            if (!b->motion_seen) weston_log("fbdev: first pointer motion\n");
            b->motion_seen = true;
        }
        for (unsigned bit = 1; bit <= 2; bit <<= 1) {
            if (!((b->pointer_buttons ^ packet[3]) & bit)) continue;
            struct weston_pointer_button_event ev;
            weston_pointer_button_event_init(&ev, &ts, &b->seat,
                bit == 1 ? BTN_LEFT : BTN_RIGHT, (packet[3] & bit) ?
                WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED);
            notify_button(&ev);
            if (b->button_transitions < 4) {
                weston_log("fbdev: button %u state %u\n", bit, !!(packet[3] & bit));
                b->button_transitions++;
            }
        }
        b->pointer_buttons = packet[3];
        notify_pointer_frame(&b->seat);
    }
    return 0;
}

static int pointer_init(struct fbdev_backend *b, struct wl_event_loop *loop)
{
    b->pointer_fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (b->pointer_fd < 0) return -1;
    if (bind(b->pointer_fd, (const struct sockaddr *)&pointer_address,
             sizeof pointer_address) < 0) return -1;
    b->pointer_bound = true;
    if (weston_seat_init_pointer(&b->seat) < 0) return -1;
    b->pointer_source = wl_event_loop_add_fd(loop, b->pointer_fd,
        WL_EVENT_READABLE, pointer_event, b);
    if (!b->pointer_source) return -1;
    weston_log("fbdev: relative pointer ready\n");
    return 0;
}

static int input_init(struct fbdev_backend *b)
{
	struct wl_event_loop *loop=wl_display_get_event_loop(b->compositor->wl_display);
	/* A new open file description keeps O_NONBLOCK out of the parent shell. */
	b->tty_fd=open("/dev/tty",O_RDWR|O_NONBLOCK|O_CLOEXEC);
	if (b->tty_fd<0 || tcgetattr(b->tty_fd,&b->saved_termios)<0) return -1;
	struct termios raw=b->saved_termios; cfmakeraw(&raw);
	if (tcsetattr(b->tty_fd,TCSANOW,&raw)<0) return -1;
	b->tty_ready=true;
	weston_seat_init(&b->seat,b->compositor,"tty-input"); b->seat_ready=true;
	if (weston_seat_init_keyboard(&b->seat,NULL)<0) return -1;
	b->keyboard_ready=true;
    if (pointer_init(b, loop) < 0) {
        weston_log("fbdev: pointer initialization failed: %s\n", strerror(errno));
        return -1;
    }
	struct wl_array keys; wl_array_init(&keys);
	notify_keyboard_focus_in(&b->seat,&keys,STATE_UPDATE_AUTOMATIC); wl_array_release(&keys);
	b->escape_timer=wl_event_loop_add_timer(loop,escape_timeout,b);
	if (!b->escape_timer) return -1;
	b->input=wl_event_loop_add_fd(loop,b->tty_fd,WL_EVENT_READABLE,stdin_event,b);
	return b->input ? 0 : -1;
}
static int finish_frame(void *data)
{
	weston_output_finish_frame_from_timer(&to_output(data)->base); return 1;
}
static int start_repaint(struct weston_output *output)
{
	struct timespec ts; weston_compositor_read_presentation_clock(output->compositor,&ts);
	weston_output_finish_frame(output,&ts,WP_PRESENTATION_FEEDBACK_INVALID); return 0;
}
static int repaint(struct weston_output *base)
{
    static bool first = true;
    /* Keep the text console visible while clients load. Suspend it before
     * the first pixel is written, then let the launcher restore it. */
    if (first && getenv("STARRY_DEFER_CONSOLE")) {
        int fd = open("/sys/class/vtconsole/vtcon1/bind", O_WRONLY | O_CLOEXEC);
        if (fd < 0 || write(fd, "0\n", 2) != 2) {
            if (fd >= 0) close(fd);
            weston_log("fbdev: cannot release console\n");
            weston_compositor_exit_with_code(base->compositor, EXIT_FAILURE);
            return -1;
        }
        close(fd);
    }
	struct fbdev_output *out=to_output(base); pixman_region32_t damage;
	pixman_region32_init(&damage); weston_output_flush_damage_for_primary_plane(base,&damage);
	base->compositor->renderer->repaint_output(base,&damage,out->renderbuffer);
    if (first) { weston_log("fbdev: first repaint complete\n"); first = false; }
	pixman_region32_fini(&damage); weston_output_arm_frame_timer(base,out->timer); return 0;
}
static int output_disable(struct weston_output *base)
{
	struct fbdev_output *out=to_output(base);
	if (out->timer) { wl_event_source_remove(out->timer); out->timer=NULL; }
	if (out->renderbuffer) {
		base->compositor->renderer->destroy_renderbuffer(out->renderbuffer);
		out->renderbuffer=NULL; base->compositor->renderer->pixman->output_destroy(base);
	}
	return 0;
}
static int output_enable(struct weston_output *base)
{
	struct fbdev_output *out=to_output(base); struct fbdev_backend *b=out->backend;
	struct weston_renderer *renderer=base->compositor->renderer;
	const struct pixman_renderer_output_options options={
		.use_shadow=true,.fb_size={.width=b->var.xres,.height=b->var.yres},.format=b->format
	};
	if (renderer->pixman->output_create(base,&options)<0) return -1;
	out->renderbuffer=renderer->create_renderbuffer(base,b->format,b->pixels,b->fix.line_length,NULL,NULL);
	if (!out->renderbuffer) { renderer->pixman->output_destroy(base); return -1; }
	out->timer=wl_event_loop_add_timer(wl_display_get_event_loop(b->compositor->wl_display),finish_frame,base);
	if (!out->timer) { output_disable(base); return -1; }
	return 0;
}
static void output_destroy(struct weston_output *base)
{
	struct fbdev_output *out=to_output(base); output_disable(base);
	weston_output_release(base); free(out);
}
static struct weston_output *output_create(struct weston_backend *backend,const char *name)
{
	struct fbdev_backend *b=container_of(backend,struct fbdev_backend,base);
	struct fbdev_output *out=calloc(1,sizeof(*out)); if (!out) return NULL;
	out->backend=b; weston_output_init(&out->base,b->compositor,name);
	out->mode.flags=WL_OUTPUT_MODE_CURRENT|WL_OUTPUT_MODE_PREFERRED;
	out->mode.width=b->var.xres; out->mode.height=b->var.yres; out->mode.refresh=60000;
	wl_list_insert(&out->base.mode_list,&out->mode.link); out->base.current_mode=&out->mode;
	out->base.destroy=output_destroy; out->base.enable=output_enable; out->base.disable=output_disable;
	out->base.start_repaint_loop=start_repaint; out->base.repaint=repaint;
	out->base.fb_alpha_encoding=WESTON_OUTPUT_FB_ALPHA_PREMULT;
	weston_compositor_add_pending_output(&out->base,b->compositor); return &out->base;
}
static int framebuffer_init(struct fbdev_backend *b,const char *device)
{
	b->fd=open(device,O_RDWR|O_CLOEXEC); if (b->fd<0) return -1;
	if (ioctl(b->fd,FBIOGET_VSCREENINFO,&b->var)<0 || ioctl(b->fd,FBIOGET_FSCREENINFO,&b->fix)<0) return -1;
	if (b->fix.type!=FB_TYPE_PACKED_PIXELS || b->fix.visual!=FB_VISUAL_TRUECOLOR ||
	    !b->var.xres || !b->var.yres || b->var.xres>INT_MAX || b->var.yres>INT_MAX ||
	    b->var.xoffset || b->var.yoffset || b->var.grayscale || b->var.nonstd ||
	    b->var.red.msb_right || b->var.green.msb_right || b->var.blue.msb_right) return -1;
	uint32_t format=0;
	if (b->var.green.length==8 && b->var.green.offset==8 &&
	    b->var.red.length==8 && b->var.blue.length==8 && b->var.transp.length==0) {
		if (b->var.red.offset==16 && b->var.blue.offset==0)
			format=b->var.bits_per_pixel==24 ? DRM_FORMAT_RGB888 :
				b->var.bits_per_pixel==32 ? DRM_FORMAT_XRGB8888 : 0;
		else if (b->var.red.offset==0 && b->var.blue.offset==16)
			format=b->var.bits_per_pixel==24 ? DRM_FORMAT_BGR888 :
				b->var.bits_per_pixel==32 ? DRM_FORMAT_XBGR8888 : 0;
	}
	if (!format) return -1;
	b->format=pixel_format_get_info(format);
	if (!b->format) { errno=ENOTSUP; return -1; }
	if (!pixman_format_supported_destination(b->format->pixman_format)) {
		errno=ENOTSUP; return -1;
	}
	uint64_t row=(uint64_t)b->var.xres*(b->var.bits_per_pixel/8);
	uint64_t size=(uint64_t)b->fix.line_length*b->var.yres;
	if (row>b->fix.line_length || b->fix.line_length>INT_MAX ||
	    !size || size>b->fix.smem_len || size>SIZE_MAX) return -1;
	b->size=size; b->pixels=mmap(NULL,b->size,PROT_READ|PROT_WRITE,MAP_SHARED,b->fd,0);
	return b->pixels==MAP_FAILED ? -1 : 0;
}
static void fbdev_destroy(struct weston_backend *base)
{
	struct fbdev_backend *b=container_of(base,struct fbdev_backend,base);
	fbdev_shutdown(base);
	if (b->pointer_source) wl_event_source_remove(b->pointer_source);
    if (b->pointer_fd >= 0) close(b->pointer_fd);
    if (b->pointer_bound) unlink(pointer_address.sun_path);
    if (b->input) wl_event_source_remove(b->input);
	if (b->escape_timer) wl_event_source_remove(b->escape_timer);
	if (b->keyboard_ready) notify_keyboard_focus_out(&b->seat);
	if (b->seat_ready) weston_seat_release(&b->seat);
	if (b->tty_ready) {
		tcsetattr(b->tty_fd,TCSANOW,&b->saved_termios);
	}
	if (b->tty_fd>=0) close(b->tty_fd);
	if (b->head_ready) weston_head_release(&b->head);
	if (b->pixels && b->pixels!=MAP_FAILED) munmap(b->pixels,b->size);
	if (b->fd>=0) close(b->fd);
	wl_list_remove(&b->base.link); free(b);
}
WL_EXPORT int weston_backend_init(struct weston_compositor *compositor,struct weston_backend_config *base)
{
	if (!base || base->struct_version!=WESTON_FBDEV_BACKEND_CONFIG_VERSION ||
	    base->struct_size!=sizeof(struct weston_fbdev_backend_config)) return -1;
	struct weston_fbdev_backend_config *config=(void *)base;
	if (compositor->renderer || config->renderer!=WESTON_RENDERER_PIXMAN) return -1;
	struct fbdev_backend *b=calloc(1,sizeof(*b)); if (!b) return -1;
	b->fd=-1; b->tty_fd=-1; b->pointer_fd=-1; b->compositor=compositor; b->base.destroy=fbdev_destroy; b->base.shutdown=fbdev_shutdown; b->base.create_output=output_create;
	b->base.supported_presentation_clocks=WESTON_PRESENTATION_CLOCKS_SOFTWARE;
	wl_list_insert(&compositor->backend_list,&b->base.link);
	if (framebuffer_init(b,config->device ? config->device : "/dev/fb0")<0 ||
	    weston_compositor_init_renderer(compositor,WESTON_RENDERER_PIXMAN,NULL)<0 || input_init(b)<0) {
		weston_log("fbdev initialization failed: %s\n",strerror(errno));
		fbdev_destroy(&b->base); return -1;
	}
	weston_head_init(&b->head,"fbdev"); b->head.backend=&b->base; b->head_ready=true;
	weston_head_set_connection_status(&b->head,true);
	weston_head_set_monitor_strings(&b->head,"fbdev","fixed framebuffer",NULL);
	weston_head_set_supported_eotf_mask(&b->head,WESTON_EOTF_MODE_SDR);
	weston_head_set_supported_colorimetry_mask(&b->head,WESTON_COLORIMETRY_MODE_DEFAULT);
	weston_compositor_add_head(compositor,&b->head);
	b->quit_binding=weston_compositor_add_key_binding(compositor,KEY_Q,
		MODIFIER_CTRL|MODIFIER_ALT,quit_desktop,b);
	weston_log("fbdev: %ux%u stride %u, direct mmap, TTY keyboard input\n",
		b->var.xres,b->var.yres,b->fix.line_length);
	if (!b->quit_binding) { fbdev_destroy(&b->base); return -1; }
	return 0;
}
