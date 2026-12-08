/*
 * The picture behind everything: the desktop's backdrop (the night picture the sign-in screen and the
 * desktop both show, in the same place) on its dark ground.
 * It fills the screen as a window that stays at the back, so that the moments with no page on screen
 * (before the sign-in screen, between it and the desktop, at a sign-out) show what the pages show, and
 * going from one to the other is the picture standing still while what is on it changes. Without the
 * picture's file, the rings the boot shows before Orbital starts.
 */
#include <orbital.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <jpeglib.h>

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

int main(void) {
    uint32_t width = orb_display_width(), height = orb_display_height();
    void *window = orb_window_new_flags(0, 0, width, height, "", ORB_WINDOW_BACK | ORB_WINDOW_BORDERLESS | ORB_WINDOW_UNCLOSABLE);
    if (!window) return 1;

    uint32_t *pixels = orb_window_data(window);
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
    orb_window_sync(window);

    /* Nothing is done with what happens to the window: its events are only taken, so that they do not pile up. */
    for (;;) {
        void *events = orb_window_events(window);
        while (orb_events_next(events).tag != OrbEventOption_None) {}
        orb_events_destroy(events);
    }
}
