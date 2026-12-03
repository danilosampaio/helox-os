/*
 * The window of the web desktop: one WebKit view that covers the whole screen.
 *
 * It stands in for WebKit's MiniBrowser, which Orbital centres on the screen: put full screen, it kept that
 * centred place and the page ended 128 px to the right and 28 px down. GTK's Orbital back end lets Orbital
 * choose the place of a new window and gives a later resize to Orbital only, not to the page, so the window
 * is created with the screen's size, moved to the origin once shown, and then put full screen, which removes
 * the title bar and gives the page the rows Orbital had kept for it.
 */
#include <gtk/gtk.h>
#include <webkit2/webkit2.h>

static const char *start_uri = "file:///usr/share/webdesk/index.html";

static gboolean cover_screen(gpointer data) {
    GtkWindow *window = GTK_WINDOW(data);

    gtk_window_move(window, 0, 0);
    gtk_window_fullscreen(window);
    return G_SOURCE_REMOVE;
}

/* The desktop is the only thing on screen: if its process dies, it is loaded again. */
static void on_web_process_terminated(WebKitWebView *view, WebKitWebProcessTerminationReason reason, gpointer data) {
    (void)reason;
    (void)data;
    webkit_web_view_load_uri(view, start_uri);
}

/* No browser menu (back, reload, inspect) over the desktop. */
static gboolean on_context_menu(WebKitWebView *view, WebKitContextMenu *menu, GdkEvent *event, WebKitHitTestResult *hit, gpointer data) {
    (void)view;
    (void)menu;
    (void)event;
    (void)hit;
    (void)data;
    return TRUE;
}

int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    if (argc > 1) start_uri = argv[1];

    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(window), "Web desktop");
    GdkMonitor *monitor = gdk_display_get_monitor(gdk_display_get_default(), 0);
    GdkRectangle screen;
    gdk_monitor_get_geometry(monitor, &screen);
    gtk_window_set_default_size(GTK_WINDOW(window), screen.width, screen.height);
    g_signal_connect(window, "destroy", G_CALLBACK(gtk_main_quit), NULL);

    /* Until the page has painted, the window shows what is behind it (the picture webdesk-splash keeps at
       the back) where the screen allows see-through windows, and the page's dark ground where it does
       not: left to itself it is white for a second or more. */
    GdkVisual *see_through = gdk_screen_get_rgba_visual(gdk_screen_get_default());
    if (see_through) gtk_widget_set_visual(window, see_through);
    GtkCssProvider *ground_style = gtk_css_provider_new();
    gtk_css_provider_load_from_data(ground_style, see_through ? "window { background-color: transparent; }" : "window { background-color: #01060b; }", -1, NULL);
    gtk_style_context_add_provider_for_screen(gdk_screen_get_default(), GTK_STYLE_PROVIDER(ground_style), GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    const GdkRGBA ground = {1 / 255.0, 6 / 255.0, 11 / 255.0, see_through ? 0.0 : 1.0};

    GtkWidget *view = webkit_web_view_new();
    webkit_web_view_set_background_color(WEBKIT_WEB_VIEW(view), &ground);
    g_signal_connect(view, "web-process-terminated", G_CALLBACK(on_web_process_terminated), NULL);
    g_signal_connect(view, "context-menu", G_CALLBACK(on_context_menu), NULL);
    gtk_container_add(GTK_CONTAINER(window), view);
    webkit_web_view_load_uri(WEBKIT_WEB_VIEW(view), start_uri);

    gtk_widget_show_all(window);
    /* Once now and once after Orbital has had time to place and announce the window. */
    g_idle_add(cover_screen, window);
    g_timeout_add(500, cover_screen, window);
    gtk_main();
    return 0;
}
