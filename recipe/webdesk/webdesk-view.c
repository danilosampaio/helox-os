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
#include <math.h>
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
 * them; `over 0 WIDTH PLACES` has Orbital (our change to it, again) draw the desktop over them only at
 * those places, four numbers each, where a menu of the strip is, and nothing after the 0 ends that (the
 * numbers are in the page's measure, in which the page is WIDTH wide); and `capture 0 shot|record`
 * asks for a screenshot, or for a recording of the screen to start or to end (Orbital counts the request
 * and helox-logs does it; the page is told whether a recording runs, in the document's
 * `data-helox-capture`, and of each one kept, `__heloxCaptured`), with `note 0 EVENT FILE WORDS` for what
 * a person writes about one.
 *
 * The page says each as a line of fields parted by tabs, the same way its requests to the bridge travel.
 */
static GHashTable *apps;
static char *windows_seen;
/* What the page was last told of helox-logs, which takes the screenshots and the recordings and says in
   a file how it stands ("idle", "recording"): the strip's buttons for them go by it. */
static char *capture_told;
/* Whether the page is there: loaded to its end. */
static gboolean page_loaded;
/* The last picture or recording that helox-logs kept for a person, as it names it in a file ("E012
   screenshot"). The page is told of a new one, and offers to take down a few words about it. */
static char *event_seen;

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

/* `helox-window:N` is a small picture of the window Orbital numbers N, for the page that shows the open
   windows to choose among (Alt+Tab). Orbital gives it as its width and height and then its points
   (`/scheme/orbital/picture/N`); the page gets it as a BMP file, which is those same points under a
   heading, so nothing has to be packed or unpacked. */
static void on_window_picture(WebKitURISchemeRequest *request, gpointer data) {
    (void)data;
    char *name = g_strdup_printf("/scheme/orbital/picture/%d", atoi(webkit_uri_scheme_request_get_path(request)));
    int file = open(name, O_RDONLY);
    g_free(name);
    /* In one read, into room for the largest picture Orbital gives (720 by 450 points): asked for in
       pieces, it gave the first piece again each time, whatever place the read named. */
    GByteArray *read_in = g_byte_array_sized_new(8 + 720 * 450 * 4);
    g_byte_array_set_size(read_in, 8 + 720 * 450 * 4);
    ssize_t got = file >= 0 ? read(file, read_in->data, read_in->len) : 0;
    g_byte_array_set_size(read_in, got > 0 ? (guint)got : 0);
    if (file >= 0) close(file);
    guint32 wide = 0, high = 0;
    if (read_in->len >= 8) {
        wide = read_in->data[0] | read_in->data[1] << 8 | read_in->data[2] << 16 | (guint32)read_in->data[3] << 24;
        high = read_in->data[4] | read_in->data[5] << 8 | read_in->data[6] << 16 | (guint32)read_in->data[7] << 24;
    }
    if (!wide || !high || wide > 4096 || high > 4096 || read_in->len < 8 + (gsize)wide * high * 4) {
        GError *none = g_error_new_literal(G_IO_ERROR, G_IO_ERROR_NOT_FOUND, "no picture of that window");
        webkit_uri_scheme_request_finish_error(request, none);
        g_error_free(none);
        g_byte_array_free(read_in, TRUE);
        return;
    }
    gsize points = (gsize)wide * high * 4, size = 54 + points;
    guint8 *bmp = g_malloc0(size);
    const guint32 heading[] = {(guint32)size, 0, 54, 40, wide, (guint32)-(gint32)high /* top row first */, 1 | 32 << 16, 0, (guint32)points, 2835, 2835, 0, 0};
    bmp[0] = 'B';
    bmp[1] = 'M';
    for (guint i = 0; i < G_N_ELEMENTS(heading); i++)
        for (int byte = 0; byte < 4; byte++) bmp[2 + i * 4 + byte] = (guint8)(heading[i] >> (8 * byte));
    memcpy(bmp + 54, read_in->data + 8, points);
    g_byte_array_free(read_in, TRUE);
    GInputStream *stream = g_memory_input_stream_new_from_data(bmp, (gssize)size, g_free);
    webkit_uri_scheme_request_finish(request, stream, (gint64)size, "image/bmp");
    g_object_unref(stream);
}

/* An app's window comes to the screen when its page has been read, and not when it is asked for: shown
   at once, it stood there as a title bar over an empty body for as long as the engine took to start and
   read the page. A page that never arrives does not keep the window away for ever. */
static void on_app_loaded(WebKitWebView *view, WebKitLoadEvent event, gpointer window) {
    (void)view;
    if (event == WEBKIT_LOAD_FINISHED) gtk_widget_show_all(GTK_WIDGET(window));
}

static gboolean show_app_at_last(gpointer id) {
    GtkWidget *window = g_hash_table_lookup(apps, id);
    if (window && !gtk_widget_get_visible(window)) gtk_widget_show_all(window);
    return G_SOURCE_REMOVE;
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
    g_signal_connect(view, "load-changed", G_CALLBACK(on_app_loaded), window);
    g_timeout_add_seconds(4, show_app_at_last, GINT_TO_POINTER(id));
    webkit_web_view_load_uri(WEBKIT_WEB_VIEW(view), address);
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
    char event[512] = "";
    int named = open("/tmp/helox-logs.event", O_RDONLY);
    if (named >= 0) {
        ssize_t length = read(named, event, sizeof event - 1);
        close(named);
        event[length > 0 ? length : 0] = 0;
        g_strchomp(event);
    }
    if (!event_seen) {
        /* What was kept before this program started is not asked about. */
        event_seen = g_strdup(event);
    } else if (strcmp(event_seen, event)) {
        g_free(event_seen);
        event_seen = g_strdup(event);
        if (page_loaded && event[0]) tell_page("__heloxCaptured", 0, event);
    }
    char state[32] = "";
    int stands = open("/tmp/helox-logs.status", O_RDONLY);
    if (stands >= 0) {
        ssize_t length = read(stands, state, sizeof state - 1);
        close(stands);
        state[length > 0 ? length : 0] = 0;
        g_strchomp(state);
    }
    if (page_loaded && (g_str_equal(state, "idle") || g_str_equal(state, "recording")) && g_strcmp0(capture_told, state)) {
        g_free(capture_told);
        capture_told = g_strdup(state);
        char *script = g_strdup_printf("document.documentElement.dataset.heloxCapture='%s';dispatchEvent(new Event('helox-capture'))", state);
        webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
        g_free(script);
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
    if (strcmp(deed, "focus") && strcmp(deed, "hide") && strcmp(deed, "close") && strcmp(deed, "max")) return;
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

    if (g_str_equal(deed, "note") && count == 5 && strlen(said[2]) == 4 && (said[2][0] == 'E' || said[2][0] == 'A')
               && g_ascii_isdigit(said[2][1]) && g_ascii_isdigit(said[2][2]) && g_ascii_isdigit(said[2][3])) {
        /* A person's words about a picture or a recording. Under its number, in a log file of this
           desktop: helox-logs follows those files, so the words reach the log on the stick, where one is
           kept. And in a text file beside the picture or the recording itself, when it is a file of this
           person's: the same name, ending in ".txt". */
        char *folder = g_strdup_printf("/tmp/webdesk-%s", g_get_user_name());
        g_mkdir_with_parents(folder, 0700); /* the sign-in screen's user has none until now */
        g_free(folder);
        char *path = g_strdup_printf("/tmp/webdesk-%s/notes.log", g_get_user_name());
        char *line = g_strdup_printf("%s description: %s\n", said[2], said[4]);
        int file = open(path, O_WRONLY | O_APPEND | O_CREAT, 0600);
        if (file < 0 || write(file, line, strlen(line)) < 0) g_printerr("webdesk-view: the description of %s could not be kept\n", said[2]);
        if (file >= 0) close(file);
        g_free(line);
        g_free(path);
        const char *ending = strrchr(said[3], '.');
        if (g_str_has_prefix(said[3], g_get_home_dir()) && !strstr(said[3], "/../") && ending && (g_str_equal(ending, ".png") || g_str_equal(ending, ".avi"))
            && g_file_test(said[3], G_FILE_TEST_IS_REGULAR)) {
            char *beside = g_strdup_printf("%.*s.txt", (int)(ending - said[3]), said[3]);
            line = g_strdup_printf("%s\n", said[4]);
            file = open(beside, O_WRONLY | O_APPEND | O_CREAT, 0644);
            if (file < 0 || write(file, line, strlen(line)) < 0) g_printerr("webdesk-view: no text file beside %s\n", said[3]);
            if (file >= 0) close(file);
            g_free(line);
            g_free(beside);
        }
    } else if (g_str_equal(deed, "drop") && count == 4 && strlen(said[2]) == 4 && (said[2][0] == 'E' || said[2][0] == 'A')
               && g_ascii_isdigit(said[2][1]) && g_ascii_isdigit(said[2][2]) && g_ascii_isdigit(said[2][3])) {
        /* A picture or a recording taken by mistake: the person's file is removed, with the text file
           beside it if there is one, and the log is told under the event's number, in the place of a
           description (what was already written to the stick stays there, marked by this line). */
        char *folder = g_strdup_printf("/tmp/webdesk-%s", g_get_user_name());
        g_mkdir_with_parents(folder, 0700); /* the sign-in screen's user has none until now */
        g_free(folder);
        char *path = g_strdup_printf("/tmp/webdesk-%s/notes.log", g_get_user_name());
        char *line = g_strdup_printf("%s description: (cancelled by the person: taken by mistake, file removed)\n", said[2]);
        int file = open(path, O_WRONLY | O_APPEND | O_CREAT, 0600);
        if (file < 0 || write(file, line, strlen(line)) < 0) g_printerr("webdesk-view: the cancelling of %s could not be kept\n", said[2]);
        if (file >= 0) close(file);
        g_free(line);
        g_free(path);
        const char *ending = strrchr(said[3], '.');
        if (g_str_has_prefix(said[3], g_get_home_dir()) && !strstr(said[3], "/../") && ending && (g_str_equal(ending, ".png") || g_str_equal(ending, ".avi"))
            && g_file_test(said[3], G_FILE_TEST_IS_REGULAR)) {
            char *beside = g_strdup_printf("%.*s.txt", (int)(ending - said[3]), said[3]);
            if (unlink(said[3]) < 0) g_printerr("webdesk-view: %s could not be removed\n", said[3]);
            unlink(beside);
            g_free(beside);
        }
    } else if (g_str_equal(deed, "capture") && count == 3 && (g_str_equal(said[2], "shot") || g_str_equal(said[2], "record"))) {
        /* Orbital counts the request, helox-logs takes the picture or starts and ends the recording. */
        char *line = g_strdup_printf("capture %s", said[2]);
        tell_orbital(line);
        g_free(line);
    } else if (g_str_equal(deed, "front") && count == 3) {
        /* The desktop is behind the windows of the apps that are programs of their own. What it shows over
           everything (the app list, the locked screen, a menu) would be behind them too: while there is
           such a thing, the page asks to be in front of them all. */
        gtk_window_set_keep_above(GTK_WINDOW(gtk_widget_get_toplevel(GTK_WIDGET(page))), said[2][0] == '1');
    } else if (g_str_equal(deed, "over") && count == 3) {
        /* Orbital counts the screen's dots. The page counts its own units, and GTK's Orbital back end
           makes a unit more than a dot on a screen it takes to be dense (1920 by 1080 is 1634 units
           wide), without saying by how much: the page covers the screen, so its width in units and the
           screen's in dots tell. A little is added around each place for the corners the menu draws
           just outside itself. */
        char **numbers = g_strsplit(said[2], " ", -1);
        guint given = g_strv_length(numbers);
        double page_width = given ? g_ascii_strtod(numbers[0], NULL) : 0;
        G_GNUC_BEGIN_IGNORE_DEPRECATIONS
        double dots = page_width > 0 ? gdk_screen_get_width(gdk_screen_get_default()) / page_width : 1;
        G_GNUC_END_IGNORE_DEPRECATIONS
        GString *line = g_string_new("over");
        for (guint at = 1; at + 3 < given; at += 4) {
            double left = g_ascii_strtod(numbers[at], NULL) * dots, top = g_ascii_strtod(numbers[at + 1], NULL) * dots;
            double right = left + g_ascii_strtod(numbers[at + 2], NULL) * dots, bottom = top + g_ascii_strtod(numbers[at + 3], NULL) * dots;
            int x = (int)floor(left) - 2, y = (int)floor(top) - 2;
            g_string_append_printf(line, " %d %d %d %d", x, y, (int)ceil(right) + 2 - x, (int)ceil(bottom) + 2 - y);
        }
        tell_orbital(line->str);
        g_string_free(line, TRUE);
        g_strfreev(numbers);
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
    (void)data;
    g_printerr("webdesk-view: the page's process ended (%s); loading the page again\n",
               reason == WEBKIT_WEB_PROCESS_CRASHED ? "it crashed" : reason == WEBKIT_WEB_PROCESS_EXCEEDED_MEMORY_LIMIT ? "too much memory" : "it was ended");
    GList *open = g_hash_table_get_values(apps);
    g_hash_table_remove_all(apps);
    g_list_foreach(open, (GFunc)(void (*)(void))gtk_widget_destroy, NULL);
    g_list_free(open);
    g_clear_pointer(&windows_seen, g_free);
    g_clear_pointer(&capture_told, g_free);
    webkit_web_view_load_uri(view, start_uri);
}

static gboolean on_load_failed(WebKitWebView *view, WebKitLoadEvent event, const char *address, GError *error, gpointer data) {
    (void)view;
    (void)event;
    (void)address;
    (void)data;
    g_printerr("webdesk-view: the page did not load: %s\n", error ? error->message : "no reason given");
    return FALSE;
}

/* The page is told which windows there are when the list changes. A page that has only now finished
   loading was not there to be told: the list is forgotten, so that the next look at it tells the page. */

/* When the page was read (by the clock that only goes forward; 0 before that): see `end_without_page`. */
static gint64 page_read_at;

static void on_page_loaded(WebKitWebView *view, WebKitLoadEvent event, gpointer data) {
    (void)data;
    /* Said in the session's log, without what follows the "#" of the address: the token is there. */
    char *address = g_strdup(webkit_web_view_get_uri(view) ? webkit_web_view_get_uri(view) : "");
    char *secret = strchr(address, '#');
    if (secret) *secret = 0;
    g_printerr("webdesk-view: %s %s\n", address,
               event == WEBKIT_LOAD_STARTED ? "is being fetched" : event == WEBKIT_LOAD_COMMITTED ? "is being read" : event == WEBKIT_LOAD_FINISHED ? "is loaded" : "was sent elsewhere");
    g_free(address);
    if (event == WEBKIT_LOAD_COMMITTED) page_read_at = g_get_monotonic_time();
    if (event != WEBKIT_LOAD_FINISHED) return;
    page_loaded = TRUE;
    g_clear_pointer(&windows_seen, g_free);
    g_clear_pointer(&capture_told, g_free);
}

/* Now and then, more often on a machine with many processors, the engine's helper for the page starts
   and then stops for good before the page is there: the window stays see-through, and what is on screen
   is the picture behind it, for ever. Whoever keeps this window (websession-window) starts this program
   again when it ends: so it ends, when the page has not loaded after a while.

   What stopped it was a deadlock in C++'s std::call_once, mended since in the C library
   (recipe/relibc/9f-call-once-lock.patch). This stays for whatever else may stop a page.

   How long a while. Looked at four times a second. A page that loads is there within a second of being read;
   one that stops does so after it was read, with this program and the engine's two processes all
   waiting, every thread of them, for something that does not come (seen so on a real machine, twice
   running at the first start of a system installed on its disk; saying something new to them did not
   wake them: tried, in a VM). So the first try waits two seconds from the moment the page was read, the
   second six, and both twenty from the program's start for a page that is not even read. From the third
   try on (the number comes from websession-window, in HELOX_VIEW_TRY) only the twenty seconds hold: a
   machine so slow that a sound page needs more than six is not kept starting over for ever. */
static gboolean end_without_page(gpointer data) {
    static gint64 began;
    (void)data;
    if (page_loaded) return G_SOURCE_REMOVE;
    const char *said = g_getenv("HELOX_VIEW_TRY");
    int try = said ? atoi(said) : 3;
    int patience = try == 1 ? 2 : 6;
    gint64 now = g_get_monotonic_time();
    if (!began) began = now;
    gboolean read_long_ago = page_read_at && try <= 2 && now - page_read_at > patience * G_USEC_PER_SEC;
    if (now - began < 20 * G_USEC_PER_SEC && !read_long_ago) return G_SOURCE_CONTINUE;
    g_printerr("webdesk-view: the page did not load (%s %d seconds ago, try %d); ending, to be started again\n", read_long_ago ? "read" : "this began", read_long_ago ? patience : 20, try);
    _exit(1);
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
    /* And it says itself that it wants no title bar: GTK tells the window system what decorations a
       window wants right after making it, "all of them" unless told otherwise, and Orbital then drew a
       bar named "Web desktop" across the top for the half second until the window covered the screen. */
    gtk_window_set_decorated(GTK_WINDOW(window), FALSE);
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
    webkit_web_context_register_uri_scheme(webkit_web_context_get_default(), "helox-window", on_window_picture, NULL, NULL);
    GtkWidget *view = webkit_web_view_new_with_user_content_manager(content);
    page = WEBKIT_WEB_VIEW(view);
    webkit_web_view_set_background_color(WEBKIT_WEB_VIEW(view), &ground);
    /* The desktop's own pages may read what was copied when asked to paste (the Terminal's Ctrl+Shift+V):
       there is nothing here but those pages. */
    webkit_settings_set_javascript_can_access_clipboard(webkit_web_view_get_settings(WEBKIT_WEB_VIEW(view)), TRUE);
    /* What the desktop's page says on its console (its own errors above all) goes to this program's
       output, which the session keeps in its log. */
    webkit_settings_set_enable_write_console_messages_to_stdout(webkit_web_view_get_settings(WEBKIT_WEB_VIEW(view)), TRUE);
    g_signal_connect(view, "load-failed", G_CALLBACK(on_load_failed), NULL);
    g_signal_connect(view, "web-process-terminated", G_CALLBACK(on_web_process_terminated), NULL);
    g_signal_connect(view, "load-changed", G_CALLBACK(on_page_loaded), NULL);
    g_timeout_add(250, end_without_page, NULL);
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
