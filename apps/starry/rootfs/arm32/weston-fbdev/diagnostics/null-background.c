#define _GNU_SOURCE
#include <wayland-client.h>
#include "weston-desktop-shell-client-protocol.h"
#include <sys/mman.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <assert.h>
static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct wl_output *output;
static struct weston_desktop_shell *shell;
static void global(void *data, struct wl_registry *registry, uint32_t id,
                   const char *name, uint32_t version)
{
    (void)data; (void)version;
    if (!strcmp(name,"wl_compositor")) compositor=wl_registry_bind(registry,id,&wl_compositor_interface,1);
    if (!strcmp(name,"wl_shm")) shm=wl_registry_bind(registry,id,&wl_shm_interface,1);
    if (!strcmp(name,"wl_output") && !output) output=wl_registry_bind(registry,id,&wl_output_interface,1);
    if (!strcmp(name,"weston_desktop_shell")) shell=wl_registry_bind(registry,id,&weston_desktop_shell_interface,1);
}
static void removed(void *d, struct wl_registry *r, uint32_t id) {(void)d;(void)r;(void)id;}
static const struct wl_registry_listener registry_listener={global,removed};
static int configured, framed;
static void configure(void *d, struct weston_desktop_shell *s, uint32_t edges,
                      struct wl_surface *surface, int32_t width, int32_t height)
{ (void)d;(void)s;(void)edges;(void)surface;(void)width;(void)height; configured=1; }
static void lock(void *d, struct weston_desktop_shell *s) {(void)d;(void)s;}
static void cursor(void *d, struct weston_desktop_shell *s, uint32_t c) {(void)d;(void)s;(void)c;}
static const struct weston_desktop_shell_listener shell_listener={configure,lock,cursor};
static void done(void *d, struct wl_callback *cb, uint32_t stamp)
{ (void)d;(void)stamp;framed=1;wl_callback_destroy(cb); }
static const struct wl_callback_listener frame_listener={done};
int main(void)
{
    struct wl_display *display=wl_display_connect(NULL); assert(display);
    struct wl_registry *registry=wl_display_get_registry(display);
    wl_registry_add_listener(registry,&registry_listener,NULL);
    assert(wl_display_roundtrip(display)>=0); assert(compositor&&shm&&output&&shell);
    weston_desktop_shell_add_listener(shell,&shell_listener,NULL);
    struct wl_surface *surface=wl_compositor_create_surface(compositor);
    weston_desktop_shell_set_background(shell,output,surface);
    while (!configured) assert(wl_display_dispatch(display)>=0);
    int fd=memfd_create("scene-background",0); assert(fd>=0);
    int size=400*400*4; assert(ftruncate(fd,size)==0);
    void *pixels=mmap(NULL,size,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0); assert(pixels!=MAP_FAILED);
    for (int i=0;i<size/4;i++) ((uint32_t*)pixels)[i]=0xff123456;
    struct wl_shm_pool *pool=wl_shm_create_pool(shm,fd,size);
    struct wl_buffer *buffer=wl_shm_pool_create_buffer(pool,0,400,400,1600,WL_SHM_FORMAT_ARGB8888);
    wl_surface_attach(surface,buffer,0,0);wl_surface_damage(surface,0,0,400,400);
    struct wl_callback *frame=wl_surface_frame(surface);
    wl_callback_add_listener(frame,&frame_listener,NULL);
    wl_surface_commit(surface);weston_desktop_shell_desktop_ready(shell);
    while (!framed) assert(wl_display_dispatch(display)>=0);
    fprintf(stderr,"SCENE_CLIENT: first real frame received; committing NULL background\n");
    wl_surface_attach(surface,NULL,0,0);wl_surface_commit(surface);wl_display_flush(display);
    while (wl_display_dispatch(display)>=0) {}
    return 0;
}
