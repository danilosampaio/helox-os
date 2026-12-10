/*
 * The picture behind everything: the desktop's backdrop (the night picture the sign-in screen and the
 * desktop both show, in the same place) on its dark ground.
 * It fills the screen as a window that stays at the back, so that the moments with no page on screen
 * (before the sign-in screen, between it and the desktop, at a sign-out) show what the pages show, and
 * going from one to the other is the picture standing still while what is on it changes. Without the
 * picture's file, the rings the boot shows before Orbital starts.
 * It comes in gradually: the boot screen before it is the dark ground with the backdrop's moon, in the
 * moon's own place, so the moon is there from the first moment and the rest of the picture grows out of
 * the dark around it in about a second.
 */
#include <orbital.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <jpeglib.h>
#include <math.h>
#include <time.h>

#define GROUND 0xFF01060Bu
#define LIGHT 0xFF22E3FFu
#define DIM 0xFF0C4A58u
#define PICTURE "/usr/share/webdesk/wall.jpg"
/* Each ring: its outer radius and its thickness, in pixels, and its colour. */
static const struct { int64_t outer, thick; uint32_t colour; } rings[] = {{96, 4, LIGHT}, {78, 1, DIM}, {62, 7, DIM}, {40, 2, LIGHT}};

/*
 * The picture drawn as the pages draw it (`hud-wall` in the shell's shell.css): as wide as the screen, its
 * top 2.6 hundredths of the screen's height down. Answers whether there was a picture to draw.
 */
static int picture(uint32_t *pixels, uint32_t width, uint32_t height) {
    FILE *file = fopen(PICTURE, "rb");
    if (!file) return 0;
    struct jpeg_decompress_struct jpeg;
    struct jpeg_error_mgr errors;
    jpeg.err = jpeg_std_error(&errors);
    jpeg_create_decompress(&jpeg);
    jpeg_stdio_src(&jpeg, file);
    jpeg_read_header(&jpeg, TRUE);
    jpeg.out_color_space = JCS_EXT_BGRX;
    jpeg_start_decompress(&jpeg);
    uint32_t wide = jpeg.output_width, high = jpeg.output_height;
    uint32_t *whole = malloc((size_t)wide * high * 4);
    if (!whole) return 0;
    while (jpeg.output_scanline < high) {
        JSAMPROW row = (JSAMPROW)(whole + (size_t)jpeg.output_scanline * wide);
        jpeg_read_scanlines(&jpeg, &row, 1);
    }
    jpeg_finish_decompress(&jpeg);
    jpeg_destroy_decompress(&jpeg);
    fclose(file);

    double scale = (double)width / wide, left = 0;
    uint32_t top = (uint32_t)(height * 0.026 + 0.5), bottom = top + (uint32_t)(high * scale);
    if (bottom > height) bottom = height;
    for (uint32_t y = top; y < bottom; y++) {
        double from_y = (y + 0.5 - top) / scale - 0.5;
        if (from_y < 0) from_y = 0;
        if (from_y > high - 1) from_y = high - 1;
        uint32_t y0 = (uint32_t)from_y, y1 = y0 + 1 < high ? y0 + 1 : y0;
        uint32_t part_y = (uint32_t)((from_y - y0) * 256);
        for (uint32_t x = 0; x < width; x++) {
            double from_x = (x + 0.5 - left) / scale - 0.5;
            if (from_x < 0) from_x = 0;
            if (from_x > wide - 1) from_x = wide - 1;
            uint32_t x0 = (uint32_t)from_x, x1 = x0 + 1 < wide ? x0 + 1 : x0;
            uint32_t part_x = (uint32_t)((from_x - x0) * 256);
            uint32_t a = whole[(size_t)y0 * wide + x0], b = whole[(size_t)y0 * wide + x1], c = whole[(size_t)y1 * wide + x0], d = whole[(size_t)y1 * wide + x1];
            uint32_t mixed = 0xFF000000u;
            for (int shift = 0; shift < 24; shift += 8) {
                uint32_t over = ((a >> shift & 0xFF) * (256 - part_x) + (b >> shift & 0xFF) * part_x) >> 8;
                uint32_t under = ((c >> shift & 0xFF) * (256 - part_x) + (d >> shift & 0xFF) * part_x) >> 8;
                /* The pages lay the ground's colour over the picture, three parts in ten: so here. */
                uint32_t shown = (((over * (256 - part_y) + under * part_y) >> 8) * 179 + (GROUND >> shift & 0xFF) * 77) >> 8;
                mixed |= shown << shift;
            }
            pixels[(size_t)y * width + x] = mixed;
        }
    }
    free(whole);
    return 1;
}

/* The picture's moon as the boot screen draws it (fbbootlogd and the boot loader have the same numbers):
   its centre and radius in parts of a picture 1920 wide, laid as `picture` lays it. */
#define MOON_X 1210.0
#define MOON_Y 250.0
#define MOON_RADIUS 78.0
#define STEPS 30

static uint32_t between(uint32_t from, uint32_t to, uint32_t part) {
    uint32_t mixed = 0xFF000000u;
    for (int shift = 0; shift < 24; shift += 8) mixed |= (((from >> shift & 0xFF) * (256 - part) + (to >> shift & 0xFF) * part) >> 8) << shift;
    return mixed;
}

/* From the dark ground to the picture: every point by the same part at each step, except around the
   moon, which is whole from the start (and its glow nearly so, less the farther out). */
static void arrive(void *window, uint32_t *pixels, const uint32_t *whole, uint32_t width, uint32_t height) {
    double scale = width / 1920.0, moon_x = MOON_X * scale, moon_y = height * 0.026 + MOON_Y * scale, radius = MOON_RADIUS * scale;
    uint16_t *first = malloc((size_t)width * height * sizeof *first);
    if (!first) {
        for (size_t i = 0; i < (size_t)width * height; i++) pixels[i] = whole[i];
        orb_window_sync(window);
        return;
    }
    for (uint32_t y = 0; y < height; y++) {
        for (uint32_t x = 0; x < width; x++) {
            double far = hypot(x + 0.5 - moon_x, y + 0.5 - moon_y) / radius;
            first[(size_t)y * width + x] = far <= 1.1 ? 256 : far >= 3.0 ? 0 : (uint16_t)(256 * (3.0 - far) / 1.9);
        }
    }
    for (int step = 0; step <= STEPS; step++) {
        double along = (double)step / STEPS;
        uint32_t part = (uint32_t)(256 * along * along * (3 - 2 * along));
        for (size_t i = 0; i < (size_t)width * height; i++) pixels[i] = between(GROUND, whole[i], first[i] > part ? first[i] : part);
        orb_window_sync(window);
        nanosleep(&(struct timespec){0, 33000000}, NULL);
    }
    free(first);
}

int main(void) {
    uint32_t width = orb_display_width(), height = orb_display_height();
    void *window = orb_window_new_flags(0, 0, width, height, "", ORB_WINDOW_BACK | ORB_WINDOW_BORDERLESS | ORB_WINDOW_UNCLOSABLE);
    if (!window) return 1;

    uint32_t *shown = orb_window_data(window);
    uint32_t *pixels = malloc((size_t)width * height * 4);
    if (!pixels) pixels = shown;
    for (uint32_t i = 0; i < width * height; i++) pixels[i] = GROUND;
    int64_t centre_x = width / 2, centre_y = height / 2;
    int drawn = picture(pixels, width, height);
    for (int64_t y = centre_y - 100; !drawn && y < centre_y + 100; y++) {
        for (int64_t x = centre_x - 100; x < centre_x + 100; x++) {
            if (x < 0 || y < 0 || x >= width || y >= height) continue;
            int64_t far = (x - centre_x) * (x - centre_x) + (y - centre_y) * (y - centre_y);
            if (far <= 36) pixels[y * width + x] = LIGHT;
            for (unsigned r = 0; r < sizeof rings / sizeof *rings; r++) {
                int64_t inner = rings[r].outer - rings[r].thick;
                if (far <= rings[r].outer * rings[r].outer && far >= inner * inner) {
                    pixels[y * width + x] = rings[r].colour;
                    break;
                }
            }
        }
    }
    if (pixels != shown && drawn) {
        arrive(window, shown, pixels, width, height);
    } else {
        for (size_t i = 0; pixels != shown && i < (size_t)width * height; i++) shown[i] = pixels[i];
        orb_window_sync(window);
    }
    if (pixels != shown) free(pixels);

    /* Nothing is done with what happens to the window: its events are only taken, so that they do not pile up. */
    for (;;) {
        void *events = orb_window_events(window);
        while (orb_events_next(events).tag != OrbEventOption_None) {}
        orb_events_destroy(events);
    }
}
