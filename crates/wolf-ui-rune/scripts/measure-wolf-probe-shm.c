// Minimal wl_shm + xdg-shell client used to isolate why Rune's submitted
// buffer does not reach the output of Wolf's software compositor.
//
// Build:
//   wayland-scanner client-header /usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml xdg-shell-client-protocol.h
//   wayland-scanner private-code  /usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml xdg-shell-protocol.c
//   gcc -O2 probe-shm.c xdg-shell-protocol.c -o probe-shm $(pkg-config --cflags --libs wayland-client)
//
// Run inside an app container with XDG_RUNTIME_DIR + WAYLAND_DISPLAY pointing
// at waylanddisplaysrc:
//   probe-shm argb damage          # wl_shm ARGB8888 + wl_surface.damage
//   probe-shm argb damage_buffer   # wl_shm ARGB8888 + wl_surface.damage_buffer
//   probe-shm xrgb damage          # wl_shm XRGB8888 + wl_surface.damage
//   probe-shm xrgb damage_buffer   # wl_shm XRGB8888 + wl_surface.damage_buffer
#include <linux/memfd.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <wayland-client.h>

#include "xdg-shell-client-protocol.h"

static struct wl_display *display;
static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct xdg_wm_base *wm_base;
static struct wl_surface *surface;
static struct xdg_surface *xdg_surface;
static struct xdg_toplevel *toplevel;

static uint32_t width = 1920, height = 1080;
static int use_argb = 1;
static int use_damage_buffer = 1;
static int configured = 0;

static void wm_ping(void *data, struct xdg_wm_base *base, uint32_t serial) {
    (void)data;
    xdg_wm_base_pong(base, serial);
}
static const struct xdg_wm_base_listener wm_listener = {wm_ping};

static void registry_global(void *data, struct wl_registry *registry, uint32_t name,
                            const char *interface, uint32_t version) {
    (void)data; (void)version;
    if (!strcmp(interface, wl_compositor_interface.name))
        compositor = wl_registry_bind(registry, name, &wl_compositor_interface, 4);
    else if (!strcmp(interface, wl_shm_interface.name))
        shm = wl_registry_bind(registry, name, &wl_shm_interface, 1);
    else if (!strcmp(interface, xdg_wm_base_interface.name)) {
        wm_base = wl_registry_bind(registry, name, &xdg_wm_base_interface, 1);
        xdg_wm_base_add_listener(wm_base, &wm_listener, NULL);
    }
}
static void registry_remove(void *data, struct wl_registry *registry, uint32_t name) {
    (void)data; (void)registry; (void)name;
}
static const struct wl_registry_listener registry_listener = {registry_global, registry_remove};

static struct wl_buffer *make_buffer(void) {
    int stride = (int)width * 4;
    size_t size = (size_t)stride * height;
    int fd = (int)syscall(SYS_memfd_create, "probe-shm", MFD_CLOEXEC);
    if (fd < 0) { perror("memfd_create"); return NULL; }
    if (ftruncate(fd, (off_t)size) < 0) { perror("ftruncate"); close(fd); return NULL; }
    uint32_t *pixels = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (pixels == MAP_FAILED) { perror("mmap"); close(fd); return NULL; }
    // ARGB8888/XRGB8888 in little-endian memory is B,G,R,A: opaque mid grey
    // with a white top-left quadrant.
    for (uint32_t y = 0; y < height; y++)
        for (uint32_t x = 0; x < width; x++)
            pixels[(size_t)y * width + x] =
                (x < width / 2 && y < height / 2) ? 0xFFFFFFFFu : 0xFF808080u;
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, (int)size);
    struct wl_buffer *buffer = wl_shm_pool_create_buffer(
        pool, 0, (int)width, (int)height, stride,
        use_argb ? WL_SHM_FORMAT_ARGB8888 : WL_SHM_FORMAT_XRGB8888);
    wl_shm_pool_destroy(pool);
    close(fd);  // the mapping and the buffer keep the memory alive
    return buffer;
}

static void xdg_surface_configure(void *data, struct xdg_surface *xs, uint32_t serial) {
    (void)data;
    xdg_surface_ack_configure(xs, serial);
    if (configured) return;
    configured = 1;

    struct wl_buffer *buffer = make_buffer();
    if (!buffer) exit(1);
    if (!getenv("PROBE_NO_OPAQUE")) {
        struct wl_region *opaque = wl_compositor_create_region(compositor);
        wl_region_add(opaque, 0, 0, (int)width, (int)height);
        wl_surface_set_opaque_region(surface, opaque);
        wl_region_destroy(opaque);
    }
    if (getenv("PROBE_MIN_SIZE")) {
        xdg_toplevel_set_min_size(toplevel, 420, 400);
        xdg_toplevel_set_max_size(toplevel, 0, 0);
    }
    wl_surface_attach(surface, buffer, 0, 0);
    if (use_damage_buffer)
        wl_surface_damage_buffer(surface, 0, 0, (int)width, (int)height);
    else
        wl_surface_damage(surface, 0, 0, (int)width, (int)height);
    wl_surface_commit(surface);
    fprintf(stderr, "probe: attached %ux%u argb=%d damage_buffer=%d\n",
            width, height, use_argb, use_damage_buffer);
}
static const struct xdg_surface_listener xdg_surface_listener = {xdg_surface_configure};

int main(int argc, char **argv) {
    use_argb = argc < 2 || strcmp(argv[1], "xrgb") != 0;
    use_damage_buffer = argc < 3 || strcmp(argv[2], "damage") != 0;
    if (argc >= 5) { width = (uint32_t)atoi(argv[3]); height = (uint32_t)atoi(argv[4]); }

    display = wl_display_connect(NULL);
    if (!display) { perror("wl_display_connect"); return 1; }
    struct wl_registry *registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &registry_listener, NULL);
    wl_display_roundtrip(display);
    if (!compositor || !shm || !wm_base) { fprintf(stderr, "missing globals\n"); return 1; }

    surface = wl_compositor_create_surface(compositor);
    xdg_surface = xdg_wm_base_get_xdg_surface(wm_base, surface);
    xdg_surface_add_listener(xdg_surface, &xdg_surface_listener, NULL);
    toplevel = xdg_surface_get_toplevel(xdg_surface);
    xdg_toplevel_set_app_id(toplevel, "probe-shm");
    xdg_toplevel_set_title(toplevel, "probe-shm");
    if (!getenv("PROBE_NO_FS")) xdg_toplevel_set_fullscreen(toplevel, NULL);
    wl_surface_commit(surface);

    while (wl_display_dispatch(display) != -1) {}
    return 0;
}
