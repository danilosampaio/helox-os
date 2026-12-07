/*
 * The window of the web desktop: one WebKit view that covers the whole screen.
 *
 * It stands in for WebKit's MiniBrowser, which Orbital centres on the screen: put full screen, it kept that
 * centred place and the page ended 128 px to the right and 28 px down. GTK's Orbital back end lets Orbital
 * choose the place of a new window and gives a later resize to Orbital only, not to the page, so the window
 * is created with the screen's size, moved to the origin once shown, and then put full screen, which removes
 * the title bar and gives the page the rows Orbital had kept for it.
 */
#include <arpa/inet.h>
#include <fcntl.h>
#include <gtk/gtk.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#include <webkit2/webkit2.h>

static const char *start_uri = "file:///usr/share/webdesk/index.html";

/*
 * The line between the page and the service bridge.
 *
 * The page could reach the bridge by itself, with a WebSocket, and does so in an ordinary browser. Here this
 * program keeps the line: two plain connections to the bridge, each used one way only, carrying lines of
 * JSON. What the page asks comes here through the engine's own channel to its embedder; what the bridge
 * says is read by a thread that only waits, and handed to the page from the main loop every few
 * milliseconds.
 *
 * Only the desktop's own page gets this. The channel is in a script world of its own, with a script that
 * runs in the top frame alone to pass the page's requests into it, so that an app's page, framed and of
 * another origin, has no way to it and still has to ask the desktop.
 */
static int requests = -1;
static GAsyncQueue *answers;
static WebKitWebView *page;

/* What is between "NAME=" and the next "&" in the part of the address after the "#". */
static char *given(const char *uri, const char *name) {
    const char *hash = strchr(uri, '#');
    char *key = g_strconcat(name, "=", NULL);
    const char *at = hash ? hash + 1 : NULL;
    char *found = NULL;
    while (at && !found) {
        if (g_str_has_prefix(at, key)) found = g_strndup(at + strlen(key), strcspn(at + strlen(key), "&"));
        at = strchr(at, '&');
        if (at) at++;
    }
    g_free(key);
    return found;
}

static int reach_bridge(const char *host, int port, const char *way, const char *token) {
    /* The bridge is started just before this program: it may be a moment from listening. */
    for (int tries = 0; tries < 50; tries++) {
        int line = socket(AF_INET, SOCK_STREAM, 0);
        struct sockaddr_in there = {.sin_family = AF_INET, .sin_port = htons(port)};
        inet_pton(AF_INET, host, &there.sin_addr);
        if (line >= 0 && connect(line, (struct sockaddr *)&there, sizeof there) == 0) {
            char *hello = g_strdup_printf("webdesk-lines %s %s\n", way, token);
            ssize_t sent = write(line, hello, strlen(hello));
            g_free(hello);
            if (sent > 0) return line;
        }
        if (line >= 0) close(line);
        g_usleep(100 * 1000);
    }
    return -1;
}

static gpointer read_answers(gpointer data) {
    int line = GPOINTER_TO_INT(data);
    GString *text = g_string_new(NULL);
    char buffer[16384];
    ssize_t count;
    while ((count = read(line, buffer, sizeof buffer)) > 0) {
        for (ssize_t i = 0; i < count; i++) {
            if (buffer[i] != '\n') {
                g_string_append_c(text, buffer[i]);
                continue;
            }
            g_async_queue_push(answers, g_string_free(text, FALSE));
            text = g_string_new(NULL);
        }
    }
    return NULL;
}

static gboolean hand_answers(gpointer data) {
    (void)data;
    char *answer;
    while ((answer = g_async_queue_try_pop(answers))) {
        /* A line of JSON is also an expression of JavaScript: it is handed over as the value it is. */
        char *script = g_strconcat("window.__webdesk&&window.__webdesk(", answer, ")", NULL);
        webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
        g_free(script);
        g_free(answer);
    }
    return G_SOURCE_CONTINUE;
}

static void on_asked(WebKitUserContentManager *manager, WebKitJavascriptResult *asked, gpointer data) {
    (void)manager;
    (void)data;
    char *text = jsc_value_to_string(webkit_javascript_result_get_js_value(asked));
    if (write(requests, text, strlen(text)) < 0 || write(requests, "\n", 1) < 0) g_printerr("webdesk-view: the bridge is gone\n");
    g_free(text);
}

/* A text as a string of JavaScript. */
static char *quoted(const char *text) {
    GString *out = g_string_new("\"");
    for (const unsigned char *at = (const unsigned char *)(text ? text : ""); *at; at++) {
        if (*at == '"' || *at == '\\') g_string_append_printf(out, "\\%c", *at);
        else if (*at < 0x20 || *at == '<') g_string_append_printf(out, "\\u%04x", *at);
        else g_string_append_c(out, (char)*at);
    }
    g_string_append_c(out, '"');
    return g_string_free(out, FALSE);
}

/* Draws what this window shows, the desktop's page, into a picture file. The windows over it are other
   programs' and are not in it. */
static void take_shot(const char *name) {
    char *folder = g_build_filename(g_get_home_dir(), "Pictures", NULL);
    /* The name is one step of a path, whatever the page sent. */
    char *file = g_path_get_basename(name);
    char *path = g_build_filename(folder, file, NULL);
    int width = gtk_widget_get_allocated_width(GTK_WIDGET(page)), height = gtk_widget_get_allocated_height(GTK_WIDGET(page));
    cairo_surface_t *picture = cairo_image_surface_create(CAIRO_FORMAT_RGB24, width, height);
    cairo_t *pen = cairo_create(picture);
    gtk_widget_draw(GTK_WIDGET(page), pen);
    cairo_destroy(pen);
    gboolean kept = g_mkdir_with_parents(folder, 0755) == 0 && cairo_surface_write_to_png(picture, path) == CAIRO_STATUS_SUCCESS;
    cairo_surface_destroy(picture);

    char *said = quoted(path);
    char *script = kept ? g_strdup_printf("window.__webdeskShot&&window.__webdeskShot({path:%s})", said) : g_strdup("window.__webdeskShot&&window.__webdeskShot({})");
    webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
    g_free(script);
    g_free(said);
    g_free(path);
    g_free(file);
    g_free(folder);
}

/* No hints in windows of their own: what a page says when the pointer rests on something (its `title`)
   GTK would show in a window apart, which on Orbital comes with a title bar and takes the keyboard. */
static gboolean on_hint(GtkWidget *view, int x, int y, gboolean by_keyboard, GtkTooltip *hint, gpointer data) {
    (void)x;
    (void)y;
    (void)by_keyboard;
    (void)hint;
    (void)data;
    g_signal_stop_emission_by_name(view, "query-tooltip");
    return FALSE;
}

static gboolean on_context_menu(WebKitWebView *view, WebKitContextMenu *menu, GdkEvent *event, WebKitHitTestResult *hit, gpointer data);

/*
 * Windows outside the desktop's page.
 *
 * The desktop's page is one window, kept behind all others. The apps that are programs of their own (the
 * file manager, the terminal, the text editor) open windows of theirs over it, and so do the desktop's own
 * apps (Settings, the System monitor...), whose pages this program shows each in a window of its own:
 *
 *     app ID WIDTH HEIGHT ADDRESS      title ID TEXT      say ID JSON      shut ID
 *
 * An app's page reaches the system only through the desktop, which knows what each app may ask. In a
 * window of its own it has one channel, to this program, which hands what it says to the desktop's page
 * (`__webdeskApp`) and the desktop's answer back to it (`say`, received by the page's `__webdeskSay`). It
 * has no line to the bridge. `__webdeskAppClosed` tells the desktop that a window was closed by its
 * title bar.
 *
 * Which windows there are, of any program, Orbital tells (our change to it): `/scheme/orbital/windows`
 * reads as a line for each, and takes `focus N`, `hide N` or `close N`. The desktop shows them in its
 * strip: it is told of each change (`__webdeskWindows`) and asks with `win N focus|hide|close`.
 *
 * Three more lines: `front 0 0|1` puts the desktop's own window in front of all those or back behind
 * them; `over 0 PLACES` has Orbital (our change to it, again) draw the desktop over them only at those
 * places, four numbers each, where a menu of the strip is, and none ends that; and `shot 0 NAME` asks for
 * a picture of the desktop, kept under that name in the Pictures folder of whoever is signed in
 * (`__webdeskShot` is told where it is).
 *
 * The page says each as a line of fields parted by tabs, the same way its requests to the bridge travel.
 */
static GHashTable *apps;
static char *windows_seen;

static void tell_page(const char *call, int id, const char *text) {
    char *said = text ? quoted(text) : NULL;
    char *script = said ? (id ? g_strdup_printf("window.%s&&window.%s(%d,%s)", call, call, id, said) : g_strdup_printf("window.%s&&window.%s(%s)", call, call, said))
                        : g_strdup_printf("window.%s&&window.%s(%d)", call, call, id);
    webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
    g_free(script);
    g_free(said);
}

static void on_app_asked(WebKitUserContentManager *manager, WebKitJavascriptResult *asked, gpointer id) {
    (void)manager;
    char *text = jsc_value_to_string(webkit_javascript_result_get_js_value(asked));
    tell_page("__webdeskApp", GPOINTER_TO_INT(id), text);
    g_free(text);
}

static void on_app_closed(GtkWidget *window, gpointer id) {
    (void)window;
    /* Not there any more when it was the desktop that closed it. */
    if (g_hash_table_remove(apps, id)) tell_page("__webdeskAppClosed", GPOINTER_TO_INT(id), NULL);
}

static void open_app(int id, int width, int height, const char *address) {
    WebKitUserContentManager *content = webkit_user_content_manager_new();
    g_signal_connect(content, "script-message-received::app", G_CALLBACK(on_app_asked), GINT_TO_POINTER(id));
    webkit_user_content_manager_register_script_message_handler(content, "app");
    GtkWidget *view = webkit_web_view_new_with_user_content_manager(content);
    const GdkRGBA ground = {1 / 255.0, 6 / 255.0, 11 / 255.0, 1.0};
    webkit_web_view_set_background_color(WEBKIT_WEB_VIEW(view), &ground);
    g_signal_connect(view, "context-menu", G_CALLBACK(on_context_menu), NULL);
    g_signal_connect(view, "query-tooltip", G_CALLBACK(on_hint), NULL);

    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_default_size(GTK_WINDOW(window), width, height);
    gtk_container_add(GTK_CONTAINER(window), view);
    g_signal_connect(window, "destroy", G_CALLBACK(on_app_closed), GINT_TO_POINTER(id));
    g_hash_table_insert(apps, GINT_TO_POINTER(id), window);
    webkit_web_view_load_uri(WEBKIT_WEB_VIEW(view), address);
    gtk_widget_show_all(window);
}

/* Orbital's list of windows, read now and then: the desktop is told when it is not what it was. */
static gboolean watch_windows(gpointer data) {
    (void)data;
    char list[16384];
    int file = open("/scheme/orbital/windows", O_RDONLY);
    if (file < 0) return G_SOURCE_REMOVE;
    ssize_t count = read(file, list, sizeof list - 1);
    close(file);
    if (count < 0) return G_SOURCE_CONTINUE;
    list[count] = 0;
    if (!windows_seen || strcmp(windows_seen, list)) {
        g_free(windows_seen);
        windows_seen = g_strdup(list);
        tell_page("__webdeskWindows", 0, list);
    }
    return G_SOURCE_CONTINUE;
}

static void tell_orbital(const char *line) {
    int file = open("/scheme/orbital/windows", O_WRONLY);
    if (file < 0) return;
    if (write(file, line, strlen(line)) < 0) g_printerr("webdesk-view: Orbital did not take \"%s\"\n", line);
    close(file);
}

static void ask_orbital(const char *deed, int id) {
    if (strcmp(deed, "focus") && strcmp(deed, "hide") && strcmp(deed, "close")) return;
    char *line = g_strdup_printf("%s %d", deed, id);
    tell_orbital(line);
    g_free(line);
}

static void on_page_asked(WebKitUserContentManager *manager, WebKitJavascriptResult *asked, gpointer data) {
    (void)manager;
    (void)data;
    char *text = jsc_value_to_string(webkit_javascript_result_get_js_value(asked));
    char **said = g_strsplit(text, "\t", 5);
    guint count = g_strv_length(said);
    int id = count > 1 ? atoi(said[1]) : 0;
    const char *deed = count ? said[0] : "";

    if (g_str_equal(deed, "shot") && count == 3) {
        take_shot(said[2]);
    } else if (g_str_equal(deed, "front") && count == 3) {
        /* The desktop is behind the windows of the apps that are programs of their own. What it shows over
           everything (the app list, the locked screen, a menu) would be behind them too: while there is
           such a thing, the page asks to be in front of them all. */
        gtk_window_set_keep_above(GTK_WINDOW(gtk_widget_get_toplevel(GTK_WIDGET(page))), said[2][0] == '1');
    } else if (g_str_equal(deed, "over") && count == 3) {
        char *line = g_strdup_printf("over %s", said[2]);
        tell_orbital(line);
        g_free(line);
    } else if (g_str_equal(deed, "app") && count == 5 && id && !g_hash_table_lookup(apps, GINT_TO_POINTER(id))) {
        open_app(id, atoi(said[2]), atoi(said[3]), said[4]);
    } else if (g_str_equal(deed, "win") && count == 3) {
        ask_orbital(said[2], id);
    } else if ((g_str_equal(deed, "title") || g_str_equal(deed, "say")) && count == 3 && g_hash_table_lookup(apps, GINT_TO_POINTER(id))) {
        GtkWidget *window = g_hash_table_lookup(apps, GINT_TO_POINTER(id));
        if (*deed == 't') {
            gtk_window_set_title(GTK_WINDOW(window), said[2]);
        } else {
            /* What the desktop says is JSON, which is JavaScript as it stands. */
            char *script = g_strdup_printf("window.__webdeskSay&&window.__webdeskSay(%s)", said[2]);
            webkit_web_view_evaluate_javascript(WEBKIT_WEB_VIEW(gtk_bin_get_child(GTK_BIN(window))), script, -1, NULL, NULL, NULL, NULL, NULL);
            g_free(script);
        }
    } else if (g_str_equal(deed, "shut") && g_hash_table_lookup(apps, GINT_TO_POINTER(id))) {
        GtkWidget *window = g_hash_table_lookup(apps, GINT_TO_POINTER(id));
        g_hash_table_remove(apps, GINT_TO_POINTER(id));
        gtk_widget_destroy(window);
    }
    g_strfreev(said);
    g_free(text);
}

/* Lets the desktop's page, and no other, ask for windows: the same way its requests to the bridge travel. */
static void serve_windows(WebKitUserContentManager *content) {
    apps = g_hash_table_new(g_direct_hash, g_direct_equal);
    g_timeout_add(300, watch_windows, NULL);
    g_signal_connect(content, "script-message-received::windows", G_CALLBACK(on_page_asked), NULL);
    webkit_user_content_manager_register_script_message_handler_in_world(content, "windows", "webdesk");
    WebKitUserScript *relay = webkit_user_script_new_for_world(
        "document.documentElement.dataset.webdeskWindows = 'program';"
        "addEventListener('webdesk-window-ask', () => {"
        "  const root = document.documentElement;"
        "  const asked = root.getAttribute('data-webdesk-window-ask');"
        "  root.removeAttribute('data-webdesk-window-ask');"
        "  if (asked !== null) webkit.messageHandlers.windows.postMessage(asked);"
        "});",
        WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, "webdesk", NULL, NULL);
    webkit_user_content_manager_add_script(content, relay);
    webkit_user_script_unref(relay);
}

/* Opens the line, if the address names a token to present to the bridge. Without it, or without a bridge
   answering, the page is left to reach the bridge by itself. */
static WebKitUserContentManager *line_to_bridge(const char *uri) {
    WebKitUserContentManager *content = webkit_user_content_manager_new();
    char *token = given(uri, "token");
    if (!token) return content;

    char *bridge = given(uri, "bridge"); /* ws://HOST:PORT, when it is not the usual one */
    const char *where = bridge && g_str_has_prefix(bridge, "ws://") ? bridge + 5 : "127.0.0.1:7878";
    char *host = g_strndup(where, strcspn(where, ":"));
    int port = strchr(where, ':') ? atoi(strchr(where, ':') + 1) : 7878;

    int down = reach_bridge(host, port, "down", token);
    requests = down >= 0 ? reach_bridge(host, port, "up", token) : -1;
    if (requests >= 0) {
        answers = g_async_queue_new();
        g_thread_new("bridge", read_answers, GINT_TO_POINTER(down));
        g_timeout_add(5, hand_answers, NULL);
        g_signal_connect(content, "script-message-received::bridge", G_CALLBACK(on_asked), NULL);
        webkit_user_content_manager_register_script_message_handler_in_world(content, "bridge", "webdesk");
        WebKitUserScript *relay = webkit_user_script_new_for_world(
            /* The request is left in an attribute of the document, which both worlds see: what an event
               carries with it does not cross from the page's world to this one. */
            "const root = document.documentElement;"
            "root.dataset.webdeskBridge = 'window';"
            "addEventListener('webdesk-ask', () => {"
            "  const asked = root.getAttribute('data-webdesk-ask');"
            "  root.removeAttribute('data-webdesk-ask');"
            "  if (asked !== null) webkit.messageHandlers.bridge.postMessage(asked);"
            "});",
            WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, "webdesk", NULL, NULL);
        webkit_user_content_manager_add_script(content, relay);
        webkit_user_script_unref(relay);
    } else {
        g_printerr("webdesk-view: no line to the bridge at %s; the page will try by itself\n", where);
    }
    g_free(host);
    g_free(bridge);
    g_free(token);
    return content;
}

static gboolean cover_screen(gpointer data) {
    GtkWindow *window = GTK_WINDOW(data);

    gtk_window_move(window, 0, 0);
    gtk_window_fullscreen(window);
    return G_SOURCE_REMOVE;
}

/* If the desktop's process dies, it is loaded again, and the windows of its own apps, which the new page
   knows nothing of, are closed; it is told again which windows there are. */
static void on_web_process_terminated(WebKitWebView *view, WebKitWebProcessTerminationReason reason, gpointer data) {
    (void)reason;
    (void)data;
    GList *open = g_hash_table_get_values(apps);
    g_hash_table_remove_all(apps);
    g_list_foreach(open, (GFunc)(void (*)(void))gtk_widget_destroy, NULL);
    g_list_free(open);
    g_clear_pointer(&windows_seen, g_free);
    webkit_web_view_load_uri(view, start_uri);
}

/* The page is told which windows there are when the list changes. A page that has only now finished
   loading was not there to be told: the list is forgotten, so that the next look at it tells the page. */
static void on_page_loaded(WebKitWebView *view, WebKitLoadEvent event, gpointer data) {
    (void)view;
    (void)data;
    if (event == WEBKIT_LOAD_FINISHED) g_clear_pointer(&windows_seen, g_free);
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

    /* GTK keeps what is copied in a window of its own that nobody sees, made the first time anything is
       copied or selected, and the first accent typed counts: Orbital gives the keyboard to every new
       window, so the desktop lost it there and then, until a click. Made now, before the desktop's window,
       it is the desktop's window that comes last and has the keyboard. */
    gtk_clipboard_set_text(gtk_clipboard_get(GDK_SELECTION_PRIMARY), "", 0);

    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(window), "Web desktop");
    /* The desktop is behind every other window: the apps that are not pages of it (the file manager, the
       terminal, the text editor) are windows of their own, over it. Our change to GTK's Orbital back end
       makes this hint a window that Orbital keeps at the back. */
    gtk_window_set_type_hint(GTK_WINDOW(window), GDK_WINDOW_TYPE_HINT_DESKTOP);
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

    WebKitUserContentManager *content = line_to_bridge(start_uri);
    serve_windows(content);
    GtkWidget *view = webkit_web_view_new_with_user_content_manager(content);
    page = WEBKIT_WEB_VIEW(view);
    webkit_web_view_set_background_color(WEBKIT_WEB_VIEW(view), &ground);
    /* The desktop's own pages may read what was copied when asked to paste (the Terminal's Ctrl+Shift+V):
       there is nothing here but those pages. */
    webkit_settings_set_javascript_can_access_clipboard(webkit_web_view_get_settings(WEBKIT_WEB_VIEW(view)), TRUE);
    g_signal_connect(view, "web-process-terminated", G_CALLBACK(on_web_process_terminated), NULL);
    g_signal_connect(view, "load-changed", G_CALLBACK(on_page_loaded), NULL);
    g_signal_connect(view, "context-menu", G_CALLBACK(on_context_menu), NULL);
    g_signal_connect(view, "query-tooltip", G_CALLBACK(on_hint), NULL);
    gtk_container_add(GTK_CONTAINER(window), view);
    webkit_web_view_load_uri(WEBKIT_WEB_VIEW(view), start_uri);

    gtk_widget_show_all(window);
    /* Once now and once after Orbital has had time to place and announce the window. */
    g_idle_add(cover_screen, window);
    g_timeout_add(500, cover_screen, window);
    gtk_main();
    return 0;
}
