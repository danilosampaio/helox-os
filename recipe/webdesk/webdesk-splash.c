/*
 * The picture behind everything: the rings of the desktop's backdrop on its dark ground, the same that the
 * boot shows before Orbital starts. It fills the screen as a window that stays at the back, so that the
 * moments with no page on screen (before the sign-in screen, between it and the desktop, at a sign-out)
 * show it and not a black screen.
 */
#include <orbital.h>
#include <stdint.h>

#define GROUND 0xFF01060Bu
#define LIGHT 0xFF22E3FFu
#define DIM 0xFF0C4A58u

/* Each ring: its outer radius and its thickness, in pixels, and its colour. */
static const struct { int64_t outer, thick; uint32_t colour; } rings[] = {{96, 4, LIGHT}, {78, 1, DIM}, {62, 7, DIM}, {40, 2, LIGHT}};

int main(void) {
    uint32_t width = orb_display_width(), height = orb_display_height();
    void *window = orb_window_new_flags(0, 0, width, height, "", ORB_WINDOW_BACK | ORB_WINDOW_BORDERLESS | ORB_WINDOW_UNCLOSABLE);
    if (!window) return 1;

    uint32_t *pixels = orb_window_data(window);
    for (uint32_t i = 0; i < width * height; i++) pixels[i] = GROUND;
    int64_t centre_x = width / 2, centre_y = height / 2;
    for (int64_t y = centre_y - 100; y < centre_y + 100; y++) {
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
